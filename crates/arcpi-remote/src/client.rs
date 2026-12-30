//! 桌面端多主机互连客户端（ADR-028 Phase 1）：
//! Noise `IK` / `IKpsk1` 握手、候选地址选路、防环路校验、Control Lane 异步收发、心跳与 `since_seq` 订阅。

use std::collections::{HashMap, VecDeque};
use std::io::{self, Read};
use std::net::{Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use arcpi_contract::{AppError, AppErrorCode, AppResult, SessionId};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde_json::Value;

use crate::frame::{read_frame, write_frame, LENGTH_PREFIX_BYTES};
use crate::noise::{
    build_paired_initiator, build_pairing_initiator, handshake_hash, handshake_read,
    handshake_write, Channel, ChannelKeyPair,
};
use crate::pairing::{decode_pairing_link, derive_verification_code, PairingPayload};
use crate::protocol::{
    ClientFrame, ClientInfo, EventFrame, Hello, RpcRequest, RpcResponse, ServerFrame, Subscribe,
    Welcome, KEEPALIVE_INTERVAL_MS, MIN_PROTOCOL_VERSION, PROTOCOL_VERSION,
};
use crate::protocol_error;

/// 单次 TCP 建连默认超时。
pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// 单次 RPC / Ping 请求默认超时。
pub const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// 客户端默认缓冲的事件上限；超出时丢弃最旧事件以防内存无限增长。
pub const DEFAULT_MAX_BUFFERED_EVENTS: usize = 1024;

/// 后台读线程单次轮询超时（用于及时响应 `close()` 停止信号）。
const READER_POLL_TIMEOUT: Duration = Duration::from_millis(200);

/// 客户端连接状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeerConnectionState {
    Connected,
    Closed,
}

/// 远程客户端配置。
#[derive(Clone)]
pub struct RemoteClientConfig {
    /// 本机静态 Noise 密钥对（用于对端 `Noise_IK` 双向鉴权与防环路校验）。
    pub device_keys: ChannelKeyPair,
    pub client_info: ClientInfo,
    pub device_name: String,
    pub features: Vec<String>,
    pub connect_timeout: Duration,
    pub request_timeout: Duration,
    pub keepalive_interval: Duration,
    pub max_buffered_events: usize,
}

impl RemoteClientConfig {
    /// 使用默认超时与心跳间隔构造客户端配置。
    pub fn new(device_keys: ChannelKeyPair, device_name: impl Into<String>) -> Self {
        Self {
            device_keys,
            client_info: ClientInfo {
                name: "ArcPi Desktop".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                platform: std::env::consts::OS.to_owned(),
            },
            device_name: device_name.into(),
            features: Vec::new(),
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            keepalive_interval: Duration::from_millis(KEEPALIVE_INTERVAL_MS),
            max_buffered_events: DEFAULT_MAX_BUFFERED_EVENTS,
        }
    }
}

/// 已配对远端主机的连接目标。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerTarget {
    /// 对端静态 Noise 公钥（32 字节）。
    pub host_public_key: [u8; 32],
    /// 候选直连地址（按优先级顺序尝试，如 `192.168.1.10:4567`、`100.64.0.2:4567`）。
    pub addresses: Vec<String>,
}

/// 首次配对成功后的返回结果。
pub struct PairingOutcome {
    pub client: RemotePeerClient,
    pub welcome: Welcome,
    pub verification_code: String,
    pub connected_addr: String,
    pub host_public_key: [u8; 32],
    pub host_id: String,
}

struct PendingWaiters {
    rpcs: HashMap<u64, SyncSender<AppResult<RpcResponse>>>,
    pings: HashMap<u64, SyncSender<AppResult<u64>>>,
}

impl PendingWaiters {
    fn new() -> Self {
        Self {
            rpcs: HashMap::new(),
            pings: HashMap::new(),
        }
    }

    fn fail_all(&mut self, message: &str) {
        for (_, tx) in self.rpcs.drain() {
            let _ = tx.send(Err(protocol_error(message)));
        }
        for (_, tx) in self.pings.drain() {
            let _ = tx.send(Err(protocol_error(message)));
        }
    }
}

struct ClientShared {
    closed: AtomicBool,
    last_seen_seq: AtomicU64,
    last_error: Mutex<Option<String>>,
    waiters: Mutex<PendingWaiters>,
    events: Mutex<VecDeque<EventFrame>>,
    max_buffered_events: usize,
    writer: Mutex<(Channel, TcpStream)>,
    shutdown_stream: TcpStream,
}

impl ClientShared {
    fn send_frame(&self, frame: &ClientFrame) -> AppResult<()> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(protocol_error("远程主机连接已关闭"));
        }
        let plaintext = serde_json::to_vec(frame)
            .map_err(|err| protocol_error(format!("序列化客户端帧失败：{err}")))?;
        let mut guard = self
            .writer
            .lock()
            .map_err(|_| protocol_error("远程通道写锁损坏"))?;
        if self.closed.load(Ordering::SeqCst) {
            return Err(protocol_error("远程主机连接已关闭"));
        }
        let ciphertext = guard.0.encrypt(&plaintext)?;
        write_frame(&mut guard.1, &ciphertext)
    }

    fn mark_closed(&self, reason: Option<String>) {
        let was_closed = self.closed.swap(true, Ordering::SeqCst);
        if let Some(msg) = reason.as_ref() {
            if let Ok(mut err) = self.last_error.lock() {
                if err.is_none() {
                    *err = Some(msg.clone());
                }
            }
        }
        if !was_closed {
            let _ = self.shutdown_stream.shutdown(Shutdown::Both);
        }
        let notify = reason.unwrap_or_else(|| "远程主机连接已关闭".to_owned());
        if let Ok(mut waiters) = self.waiters.lock() {
            waiters.fail_all(&notify);
        }
    }

    fn push_event(&self, event: EventFrame) {
        self.last_seen_seq.fetch_max(event.seq, Ordering::SeqCst);
        if let Ok(mut queue) = self.events.lock() {
            if queue.len() >= self.max_buffered_events {
                queue.pop_front();
            }
            queue.push_back(event);
        }
    }
}

/// 面向对端 ArcPi 宿主的加密 Control Lane 客户端。
pub struct RemotePeerClient {
    host_public_key: [u8; 32],
    host_id: String,
    connected_addr: String,
    request_timeout: Duration,
    next_id: AtomicU64,
    shared: Arc<ClientShared>,
    reader_thread: Option<JoinHandle<()>>,
    keepalive_thread: Option<JoinHandle<()>>,
}

impl RemotePeerClient {
    /// 通过 `arcpi://pair#...` 配对链接向对端发起配对并建立 Control Lane。
    pub fn pair_with_link(link: &str, config: RemoteClientConfig) -> AppResult<PairingOutcome> {
        let payload = decode_pairing_link(link)?;
        Self::pair_with_payload(&payload, config)
    }

    /// 通过已解码的 `PairingPayload` 向对端发起配对并建立 Control Lane。
    pub fn pair_with_payload(
        payload: &PairingPayload,
        config: RemoteClientConfig,
    ) -> AppResult<PairingOutcome> {
        payload.validate()?;
        let host_public_key = payload.host_public_key_bytes()?;
        ensure_not_self(&config.device_keys, &host_public_key)?;
        let psk = payload.secret_bytes()?;

        let (mut stream, connected_addr) = dial_first(&payload.addresses, config.connect_timeout)?;
        stream
            .set_read_timeout(Some(config.connect_timeout))
            .map_err(|err| protocol_error(format!("设置握手读超时失败：{err}")))?;
        stream
            .set_write_timeout(Some(config.connect_timeout))
            .map_err(|err| protocol_error(format!("设置握手写超时失败：{err}")))?;

        let mut handshake = build_pairing_initiator(&config.device_keys, &host_public_key, &psk)?;
        let msg1 = handshake_write(&mut handshake, &[])?;
        write_frame(&mut stream, &msg1)?;
        let Some(msg2) = read_frame(&mut stream)? else {
            return Err(protocol_error("对端在配对握手期间关闭了连接"));
        };
        let _ = handshake_read(&mut handshake, &msg2)?;
        let hash = handshake_hash(&handshake)?;
        let verification_code = derive_verification_code(&hash)?;
        let mut channel = Channel::from_handshake(handshake)?;

        let welcome = exchange_hello(&mut stream, &mut channel, &config)?;
        if let Some(ref pairing) = welcome.pairing {
            if pairing.verification_code != verification_code {
                return Err(protocol_error("配对校验码不一致，已中止连接"));
            }
        }
        let host_id = URL_SAFE_NO_PAD.encode(host_public_key);
        let client = Self::spawn(
            stream,
            channel,
            host_public_key,
            connected_addr.clone(),
            &config,
        )?;
        Ok(PairingOutcome {
            client,
            welcome,
            verification_code,
            connected_addr,
            host_public_key,
            host_id,
        })
    }

    /// 连接已配对的远端主机（`Noise_IK` 双向静态公钥鉴权）。
    pub fn connect_paired(
        target: &PeerTarget,
        config: RemoteClientConfig,
    ) -> AppResult<(Self, Welcome, String)> {
        ensure_not_self(&config.device_keys, &target.host_public_key)?;
        let (mut stream, connected_addr) = dial_first(&target.addresses, config.connect_timeout)?;
        stream
            .set_read_timeout(Some(config.connect_timeout))
            .map_err(|err| protocol_error(format!("设置握手读超时失败：{err}")))?;
        stream
            .set_write_timeout(Some(config.connect_timeout))
            .map_err(|err| protocol_error(format!("设置握手写超时失败：{err}")))?;

        let mut handshake = build_paired_initiator(&config.device_keys, &target.host_public_key)?;
        let msg1 = handshake_write(&mut handshake, &[])?;
        write_frame(&mut stream, &msg1)?;
        let Some(msg2) = read_frame(&mut stream)? else {
            return Err(protocol_error("对端拒绝了连接或尚未配对"));
        };
        let _ = handshake_read(&mut handshake, &msg2)?;
        let mut channel = Channel::from_handshake(handshake)?;

        let welcome = exchange_hello(&mut stream, &mut channel, &config)?;
        let client = Self::spawn(
            stream,
            channel,
            target.host_public_key,
            connected_addr.clone(),
            &config,
        )?;
        Ok((client, welcome, connected_addr))
    }

    fn spawn(
        stream: TcpStream,
        channel: Channel,
        host_public_key: [u8; 32],
        connected_addr: String,
        config: &RemoteClientConfig,
    ) -> AppResult<Self> {
        let _ = stream.set_nodelay(true);
        let _ = stream.set_write_timeout(Some(config.request_timeout));
        let _ = stream.set_read_timeout(Some(READER_POLL_TIMEOUT));
        let mut reader_stream = stream
            .try_clone()
            .map_err(|err| protocol_error(format!("克隆读取句柄失败：{err}")))?;
        let shutdown_stream = stream
            .try_clone()
            .map_err(|err| protocol_error(format!("克隆关闭句柄失败：{err}")))?;

        let host_id = URL_SAFE_NO_PAD.encode(host_public_key);
        let shared = Arc::new(ClientShared {
            closed: AtomicBool::new(false),
            last_seen_seq: AtomicU64::new(0),
            last_error: Mutex::new(None),
            waiters: Mutex::new(PendingWaiters::new()),
            events: Mutex::new(VecDeque::new()),
            max_buffered_events: config.max_buffered_events.max(1),
            writer: Mutex::new((channel, stream)),
            shutdown_stream,
        });

        let reader_shared = Arc::clone(&shared);
        let reader_thread = thread::Builder::new()
            .name("arcpi-remote-client-rx".to_owned())
            .spawn(move || reader_loop(&mut reader_stream, reader_shared))
            .map_err(|err| protocol_error(format!("启动远程读线程失败：{err}")))?;

        let keepalive_thread = if config.keepalive_interval.is_zero() {
            None
        } else {
            let ka_shared = Arc::clone(&shared);
            let interval = config.keepalive_interval;
            thread::Builder::new()
                .name("arcpi-remote-client-ka".to_owned())
                .spawn(move || keepalive_loop(ka_shared, interval))
                .ok()
        };

        Ok(Self {
            host_public_key,
            host_id,
            connected_addr,
            request_timeout: config.request_timeout,
            next_id: AtomicU64::new(1),
            shared,
            reader_thread: Some(reader_thread),
            keepalive_thread,
        })
    }

    /// 发送一条 RPC 请求并等待匹配响应。
    pub fn request(&self, method: impl Into<String>, params: Value) -> AppResult<Value> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let method = method.into();
        let (tx, rx) = mpsc::sync_channel(1);
        {
            let mut waiters = self
                .shared
                .waiters
                .lock()
                .map_err(|_| protocol_error("请求等待表锁损坏"))?;
            if self.shared.closed.load(Ordering::SeqCst) {
                return Err(protocol_error("远程主机连接已关闭"));
            }
            waiters.rpcs.insert(id, tx);
        }
        let req = ClientFrame::Request(RpcRequest { id, method, params });
        if let Err(err) = self.shared.send_frame(&req) {
            if let Ok(mut waiters) = self.shared.waiters.lock() {
                waiters.rpcs.remove(&id);
            }
            return Err(err);
        }
        match rx.recv_timeout(self.request_timeout) {
            Ok(Ok(resp)) => {
                if resp.ok {
                    Ok(resp.result.unwrap_or(Value::Null))
                } else {
                    let msg = resp
                        .error
                        .map(|e| format!("{}: {}", e.code, e.message))
                        .unwrap_or_else(|| "未知远端 RPC 错误".to_owned());
                    Err(AppError::new(AppErrorCode::AdapterProtocolError, msg))
                }
            }
            Ok(Err(err)) => Err(err),
            Err(RecvTimeoutError::Timeout) => {
                if let Ok(mut waiters) = self.shared.waiters.lock() {
                    waiters.rpcs.remove(&id);
                }
                Err(protocol_error("远程 RPC 请求超时"))
            }
            Err(RecvTimeoutError::Disconnected) => Err(protocol_error("远程 RPC 等待通道已断开")),
        }
    }

    /// 查询对端主机元信息（`host_id`、`name`、`version`、`os`、`arch`、`protocol_version`）。
    pub fn host_info(&self) -> AppResult<Value> {
        self.request("host.info", Value::Object(Default::default()))
    }

    /// 发送应用层 `Ping` 并等待 `Pong` 返回。
    pub fn ping(&self) -> AppResult<u64> {
        let seq = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::sync_channel(1);
        {
            let mut waiters = self
                .shared
                .waiters
                .lock()
                .map_err(|_| protocol_error("Ping 等待表锁损坏"))?;
            if self.shared.closed.load(Ordering::SeqCst) {
                return Err(protocol_error("远程主机连接已关闭"));
            }
            waiters.pings.insert(seq, tx);
        }
        if let Err(err) = self.shared.send_frame(&ClientFrame::Ping { seq }) {
            if let Ok(mut waiters) = self.shared.waiters.lock() {
                waiters.pings.remove(&seq);
            }
            return Err(err);
        }
        match rx.recv_timeout(self.request_timeout) {
            Ok(Ok(echo)) => Ok(echo),
            Ok(Err(err)) => Err(err),
            Err(RecvTimeoutError::Timeout) => {
                if let Ok(mut waiters) = self.shared.waiters.lock() {
                    waiters.pings.remove(&seq);
                }
                Err(protocol_error("远程 Ping 超时"))
            }
            Err(RecvTimeoutError::Disconnected) => Err(protocol_error("远程 Ping 等待通道已断开")),
        }
    }

    /// 订阅实时事件流；传入 `since_seq` 可在重连后增量补发漏帧。
    pub fn subscribe(
        &self,
        since_seq: Option<u64>,
        session_ids: Option<Vec<SessionId>>,
    ) -> AppResult<()> {
        let sub = Subscribe {
            since_seq,
            session_ids,
        };
        sub.validate()?;
        self.shared.send_frame(&ClientFrame::Subscribe(sub))
    }

    /// 非阻塞取出当前已缓冲的全部远端事件帧（按接收顺序）。
    pub fn drain_events(&self) -> Vec<EventFrame> {
        match self.shared.events.lock() {
            Ok(mut queue) => queue.drain(..).collect(),
            Err(_) => Vec::new(),
        }
    }

    /// 已收到的最大事件序号（用于断线重连 `since_seq` 断点续传）。
    pub fn last_seen_seq(&self) -> u64 {
        self.shared.last_seen_seq.load(Ordering::SeqCst)
    }

    pub fn state(&self) -> PeerConnectionState {
        if self.shared.closed.load(Ordering::SeqCst) {
            PeerConnectionState::Closed
        } else {
            PeerConnectionState::Connected
        }
    }

    pub fn last_error(&self) -> Option<String> {
        self.shared.last_error.lock().ok().and_then(|g| g.clone())
    }

    pub fn connected_addr(&self) -> &str {
        &self.connected_addr
    }

    pub fn host_id(&self) -> &str {
        &self.host_id
    }

    pub fn host_public_key(&self) -> &[u8; 32] {
        &self.host_public_key
    }

    /// 主动关闭连接并唤醒所有等待中的请求。
    pub fn close(&self) {
        self.shared.mark_closed(None);
    }
}

impl Drop for RemotePeerClient {
    fn drop(&mut self) {
        self.close();
        if let Some(handle) = self.reader_thread.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.keepalive_thread.take() {
            let _ = handle.join();
        }
    }
}

fn ensure_not_self(device_keys: &ChannelKeyPair, host_public_key: &[u8; 32]) -> AppResult<()> {
    if device_keys.public_key() == host_public_key {
        return Err(protocol_error("拒绝连接到本机自身（检测到主机公钥环路）"));
    }
    Ok(())
}

fn dial_first(addresses: &[String], timeout: Duration) -> AppResult<(TcpStream, String)> {
    if addresses.is_empty() {
        return Err(protocol_error("候选连接地址为空"));
    }
    let mut last_err = String::new();
    for raw in addresses {
        let addr = raw.trim();
        if addr.is_empty() {
            continue;
        }
        let resolved: Vec<SocketAddr> = match addr.to_socket_addrs() {
            Ok(iter) => iter.collect(),
            Err(err) => {
                last_err = format!("{addr}: {err}");
                continue;
            }
        };
        for socket_addr in resolved {
            match TcpStream::connect_timeout(&socket_addr, timeout) {
                Ok(stream) => return Ok((stream, addr.to_owned())),
                Err(err) => last_err = format!("{addr}: {err}"),
            }
        }
    }
    Err(protocol_error(format!(
        "无法连接任何候选地址（最后错误：{last_err}）"
    )))
}

fn exchange_hello(
    stream: &mut TcpStream,
    channel: &mut Channel,
    config: &RemoteClientConfig,
) -> AppResult<Welcome> {
    let hello = Hello {
        protocol_min: MIN_PROTOCOL_VERSION,
        protocol_max: PROTOCOL_VERSION,
        client: config.client_info.clone(),
        device_name: config.device_name.clone(),
        features: config.features.clone(),
    };
    hello.validate()?;
    let plain = serde_json::to_vec(&ClientFrame::Hello(hello))
        .map_err(|err| protocol_error(format!("序列化 Hello 失败：{err}")))?;
    let ct = channel.encrypt(&plain)?;
    write_frame(stream, &ct)?;

    let Some(resp_ct) = read_frame(stream)? else {
        return Err(protocol_error("对端未返回 Welcome 即关闭连接"));
    };
    let resp_plain = channel.decrypt(&resp_ct)?;
    let frame: ServerFrame = serde_json::from_slice(&resp_plain)
        .map_err(|err| protocol_error(format!("解析 Welcome 帧失败：{err}")))?;
    match frame {
        ServerFrame::Welcome(welcome) => Ok(welcome),
        ServerFrame::Closing(closing) => {
            Err(protocol_error(format!("对端拒绝连接：{}", closing.reason)))
        }
        _ => Err(protocol_error("期望收到 Welcome 帧")),
    }
}

enum FramePoll {
    Frame(Vec<u8>),
    Timeout,
    Closed,
}

fn read_frame_poll(stream: &mut TcpStream) -> AppResult<FramePoll> {
    let mut header = [0u8; LENGTH_PREFIX_BYTES];
    match stream.read(&mut header[..1]) {
        Ok(0) => return Ok(FramePoll::Closed),
        Ok(_) => {}
        Err(err)
            if matches!(
                err.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
            ) =>
        {
            return Ok(FramePoll::Timeout);
        }
        Err(err) => return Err(protocol_error(format!("读取帧头失败：{err}"))),
    }
    stream
        .read_exact(&mut header[1..])
        .map_err(|err| protocol_error(format!("读取帧头失败：{err}")))?;
    let len = u16::from_be_bytes(header) as usize;
    if len == 0 {
        return Err(protocol_error("收到空帧"));
    }
    let mut payload = vec![0u8; len];
    stream
        .read_exact(&mut payload)
        .map_err(|err| protocol_error(format!("读取帧体失败：{err}")))?;
    Ok(FramePoll::Frame(payload))
}

fn reader_loop(stream: &mut TcpStream, shared: Arc<ClientShared>) {
    while !shared.closed.load(Ordering::SeqCst) {
        let ciphertext = match read_frame_poll(stream) {
            Ok(FramePoll::Frame(data)) => data,
            Ok(FramePoll::Timeout) => continue,
            Ok(FramePoll::Closed) => {
                shared.mark_closed(None);
                return;
            }
            Err(err) => {
                shared.mark_closed(Some(err.message));
                return;
            }
        };
        let plaintext = match shared
            .writer
            .lock()
            .map_err(|_| protocol_error("远程通道锁损坏"))
            .and_then(|mut guard| guard.0.decrypt(&ciphertext))
        {
            Ok(pt) => pt,
            Err(err) => {
                shared.mark_closed(Some(err.message));
                return;
            }
        };
        let frame: ServerFrame = match serde_json::from_slice(&plaintext) {
            Ok(f) => f,
            Err(err) => {
                shared.mark_closed(Some(format!("解析服务端帧失败：{err}")));
                return;
            }
        };
        match frame {
            ServerFrame::Response(resp) => {
                if let Ok(mut waiters) = shared.waiters.lock() {
                    if let Some(tx) = waiters.rpcs.remove(&resp.id) {
                        let _ = tx.send(Ok(resp));
                    }
                }
            }
            ServerFrame::Event(event) => {
                shared.push_event(event);
            }
            ServerFrame::Pong { seq } => {
                if let Ok(mut waiters) = shared.waiters.lock() {
                    if let Some(tx) = waiters.pings.remove(&seq) {
                        let _ = tx.send(Ok(seq));
                    }
                }
            }
            ServerFrame::Closing(closing) => {
                shared.mark_closed(Some(format!("对端关闭连接：{}", closing.reason)));
                return;
            }
            ServerFrame::Welcome(_) => {
                shared.mark_closed(Some("收到重复的 Welcome 帧".to_owned()));
                return;
            }
        }
    }
}

fn keepalive_loop(shared: Arc<ClientShared>, interval: Duration) {
    let step = Duration::from_millis(100);
    let mut waited = Duration::ZERO;
    let mut seq = 900_000_000u64;
    while !shared.closed.load(Ordering::SeqCst) {
        thread::sleep(step);
        waited += step;
        if waited >= interval {
            waited = Duration::ZERO;
            seq = seq.saturating_add(1);
            if shared.send_frame(&ClientFrame::Ping { seq }).is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::EventHub;
    use crate::pairing::{encode_pairing_link, PairingRegistry};
    use crate::server::{
        AcceptAllPairing, DeviceRegistry, HostHandler, RemoteServer, RemoteServerConfig,
        DEFAULT_MAX_CONNECTIONS,
    };
    use arcpi_contract::{AgentEvent, AgentEventEnvelope};
    use serde_json::json;

    struct EchoHandler;

    impl HostHandler for EchoHandler {
        fn handle_request(&self, method: &str, params: Value) -> AppResult<Value> {
            Ok(json!({ "method": method, "params": params }))
        }
    }

    fn start_test_server() -> (RemoteServer, ChannelKeyPair, Arc<EventHub>, String) {
        let host_keys = ChannelKeyPair::generate().expect("host keys");
        let mut pairing = PairingRegistry::new();
        let offer = pairing.issue(now_ms()).expect("issue pairing");
        let event_hub = Arc::new(EventHub::new());
        let server = RemoteServer::start(RemoteServerConfig {
            bind_addr: "127.0.0.1:0".parse().expect("bind addr"),
            host_keys: host_keys.clone(),
            host_name: "Test-Mac".to_owned(),
            host_version: "0.1.0".to_owned(),
            direct_addresses: Vec::new(),
            devices: DeviceRegistry::new(),
            pairing,
            pairing_policy: Arc::new(AcceptAllPairing),
            host_handler: Arc::new(EchoHandler),
            event_hub: Arc::clone(&event_hub),
            device_change_hook: None,
            max_connections: DEFAULT_MAX_CONNECTIONS,
            handshake_timeout: Duration::from_secs(5),
            relay_url: None,
            relay_access_key: None,
        })
        .expect("start server");
        let payload = PairingPayload::new(
            host_keys.public_key(),
            "Test-Mac",
            vec![server.local_addr().to_string()],
            &offer.secret,
            offer.expires_at_ms,
        )
        .expect("pairing payload");
        let link = encode_pairing_link(&payload).expect("encode link");
        (server, host_keys, event_hub, link)
    }

    fn now_ms() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }

    fn sample_event(sid: &str, text: &str) -> AgentEventEnvelope {
        AgentEventEnvelope {
            session_id: SessionId::from_raw(sid),
            received_at_ms: now_ms(),
            event: AgentEvent::MessageDelta {
                text: text.to_owned(),
            },
        }
    }

    fn wait_for_events(client: &RemotePeerClient, expected: usize) -> Vec<EventFrame> {
        let mut collected = Vec::new();
        for _ in 0..50 {
            collected.extend(client.drain_events());
            if collected.len() >= expected {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        collected
    }

    #[test]
    fn ac_client_pair_rpc_events_and_reconnect_with_since_seq() {
        let (server, host_keys, event_hub, link) = start_test_server();
        let client_keys = ChannelKeyPair::generate().expect("client keys");
        let cfg = RemoteClientConfig::new(client_keys.clone(), "Desktop-Win");

        let outcome = RemotePeerClient::pair_with_link(&link, cfg.clone()).expect("pair");
        assert_eq!(outcome.welcome.host.name, "Test-Mac");
        assert_eq!(outcome.verification_code.len(), 6);
        assert_eq!(outcome.client.state(), PeerConnectionState::Connected);

        let info = outcome.client.host_info().expect("host.info");
        assert_eq!(info["name"], "Test-Mac");
        assert_eq!(info["os"], std::env::consts::OS);
        assert_eq!(info["arch"], std::env::consts::ARCH);
        assert_eq!(
            info["host_id"],
            URL_SAFE_NO_PAD.encode(host_keys.public_key())
        );

        let echo = outcome
            .client
            .request("spaces.list", json!({ "limit": 5 }))
            .expect("echo rpc");
        assert_eq!(echo["method"], "spaces.list");
        assert_eq!(echo["params"]["limit"], 5);

        assert!(outcome.client.ping().is_ok());

        outcome.client.subscribe(None, None).expect("subscribe");
        thread::sleep(Duration::from_millis(50));
        event_hub.publish(sample_event("s1", "hello"));
        let received = wait_for_events(&outcome.client, 1);
        assert_eq!(received.len(), 1);
        let first_seq = received[0].seq;
        assert_eq!(outcome.client.last_seen_seq(), first_seq);

        outcome.client.close();
        assert_eq!(outcome.client.state(), PeerConnectionState::Closed);
        drop(outcome);

        // 离线期间发布新事件，重连后按 since_seq 增量补发
        event_hub.publish(sample_event("s1", "missed-while-offline"));

        let mut host_pk = [0u8; 32];
        host_pk.copy_from_slice(host_keys.public_key());
        let target = PeerTarget {
            host_public_key: host_pk,
            addresses: vec![server.local_addr().to_string()],
        };
        let (reconnected, welcome, _) =
            RemotePeerClient::connect_paired(&target, cfg).expect("reconnect");
        assert_eq!(welcome.host.name, "Test-Mac");
        reconnected
            .subscribe(Some(first_seq), None)
            .expect("resubscribe");
        let replayed = wait_for_events(&reconnected, 1);
        assert_eq!(replayed.len(), 1);
        assert_eq!(replayed[0].seq, first_seq + 1);
        match &replayed[0].envelope.event {
            AgentEvent::MessageDelta { text } => assert_eq!(text, "missed-while-offline"),
            other => panic!("unexpected event: {other:?}"),
        }

        drop(reconnected);
        drop(server);
    }

    #[test]
    fn ac_client_rejects_self_loop_and_unpaired_reconnect() {
        let (server, host_keys, _, _) = start_test_server();
        let mut host_pk = [0u8; 32];
        host_pk.copy_from_slice(host_keys.public_key());
        let target = PeerTarget {
            host_public_key: host_pk,
            addresses: vec![server.local_addr().to_string()],
        };

        // 同公钥环路连接必须被拒绝
        let self_cfg = RemoteClientConfig::new(host_keys.clone(), "Self");
        let err = RemotePeerClient::connect_paired(&target, self_cfg)
            .err()
            .expect("self loop must fail");
        assert!(err.message.contains("环路"));

        // 未配对客户端使用 Noise_IK 重连必须失败
        let stranger_keys = ChannelKeyPair::generate().expect("stranger keys");
        let stranger_cfg = RemoteClientConfig::new(stranger_keys, "Stranger");
        assert!(RemotePeerClient::connect_paired(&target, stranger_cfg).is_err());

        drop(server);
    }

    #[test]
    fn ac_client_try_addresses_falls_back_to_reachable_endpoint() {
        let (server, _, _, link) = start_test_server();
        let mut payload = decode_pairing_link(&link).expect("decode link");
        // 先放一个不可达地址，再放真实可达地址
        payload.addresses = vec!["127.0.0.1:1".to_owned(), server.local_addr().to_string()];
        let client_keys = ChannelKeyPair::generate().expect("client keys");
        let mut cfg = RemoteClientConfig::new(client_keys, "Fallback-Win");
        cfg.connect_timeout = Duration::from_millis(500);

        let outcome = RemotePeerClient::pair_with_payload(&payload, cfg).expect("fallback pair");
        assert_eq!(outcome.connected_addr, server.local_addr().to_string());
        drop(outcome);
        drop(server);
    }
}
