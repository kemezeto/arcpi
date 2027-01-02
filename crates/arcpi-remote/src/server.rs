//! 直连 TCP 远程服务：Noise 握手、配对确认、设备白名单与宿主 RPC 分发。

use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use arcpi_contract::AppResult;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde_json::{json, Value};

use crate::events::EventHub;
use crate::fill_random;
use crate::noise::{
    build_paired_responder, build_pairing_responder, handshake_hash, handshake_read,
    handshake_write, Channel, ChannelKeyPair,
};
use crate::pairing::{derive_verification_code, PairingOffer, PairingRegistry};
use crate::protocol::{
    negotiate_features, negotiate_version, ClientFrame, Closing, EventFrame, HostInfo,
    PairingWelcome, RpcRequest, RpcResponse, ServerFrame, Welcome, CONNECTION_IDLE_TIMEOUT_MS,
    MAX_NAME_CHARS, MIN_PROTOCOL_VERSION, PROTOCOL_VERSION, SUPPORTED_FEATURES,
};
use crate::protocol_error;
use crate::relay::{
    connect_relay_host_ws, decode_mux_frame, send_host_mux_frame, RelayStatus, FRAME_CLIENT_CLOSE,
    FRAME_CLIENT_OPEN, FRAME_DATA, FRAME_HEARTBEAT,
};
use crate::ws::{
    accept_websocket, is_http_prefix, read_http_request, read_transport_frame, serve_http_error,
    serve_http_web_client, write_transport_frame, write_ws_pong, TransportMode, TransportRead,
};

/// 默认最大并发连接数（含握手阶段）。
pub const DEFAULT_MAX_CONNECTIONS: usize = 32;

/// 已建立通道的单次写入超时。
const CONNECTION_WRITE_TIMEOUT_MS: u64 = 30_000;

/// 宿主 RPC 处理器；由 UI 无关的宿主层实现，远程服务不直接接触 `AppCore`。
pub trait HostHandler: Send + Sync + 'static {
    /// 处理一个宿主 RPC 请求；`host.ping` / `host.info` 由服务自身处理，不会到达这里。
    fn handle_request(&self, method: &str, params: Value) -> AppResult<Value>;
}

/// 配对人工确认策略。
///
/// 生产环境应由桌面 UI 展示 6 位校验码并等待用户确认；阻塞的确认过程留待 P1 改为异步请求。
pub trait PairingPolicy: Send + Sync + 'static {
    fn confirm_pairing(&self, device_name: &str, verification_code: &str) -> bool;
}

/// 自动接受所有配对请求。**仅用于测试与离线演示**，生产宿主不得使用。
#[derive(Debug, Default, Clone, Copy)]
pub struct AcceptAllPairing;

impl PairingPolicy for AcceptAllPairing {
    fn confirm_pairing(&self, _device_name: &str, _verification_code: &str) -> bool {
        true
    }
}

/// 拒绝所有配对请求。
#[derive(Debug, Default, Clone, Copy)]
pub struct RejectAllPairing;

impl PairingPolicy for RejectAllPairing {
    fn confirm_pairing(&self, _device_name: &str, _verification_code: &str) -> bool {
        false
    }
}

/// 已配对设备的公开视图（可安全序列化给设置页展示）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairedDevice {
    pub id: String,
    pub name: String,
    /// 设备静态公钥（32 字节，Base64URL 无填充）。
    pub public_key: String,
    pub added_at_ms: i64,
}

#[derive(Debug, Clone)]
struct DeviceEntry {
    id: String,
    name: String,
    public_key: Vec<u8>,
    added_at_ms: i64,
}

impl DeviceEntry {
    fn view(&self) -> PairedDevice {
        PairedDevice {
            id: self.id.clone(),
            name: self.name.clone(),
            public_key: URL_SAFE_NO_PAD.encode(&self.public_key),
            added_at_ms: self.added_at_ms,
        }
    }
}

/// 已配对设备白名单（P0 为内存表，P1 持久化到 SQLite）。
#[derive(Debug, Default)]
pub struct DeviceRegistry {
    devices: Vec<DeviceEntry>,
}

impl DeviceRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// 从持久化记录恢复设备白名单（校验公钥格式并拒绝重复 ID/公钥）。
    pub fn from_paired_devices(devices: Vec<PairedDevice>) -> AppResult<Self> {
        let mut registry = Self::new();
        for device in devices {
            let id = device.id.trim();
            let name = device.name.trim();
            if id.is_empty() || name.is_empty() {
                return Err(protocol_error("已配对设备字段不能为空"));
            }
            let public_key = URL_SAFE_NO_PAD
                .decode(device.public_key.trim())
                .map_err(|err| protocol_error(format!("设备公钥不是合法 Base64URL：{err}")))?;
            if public_key.len() != 32 {
                return Err(protocol_error("设备公钥长度必须为 32 字节"));
            }
            if registry
                .devices
                .iter()
                .any(|existing| existing.id == id || existing.public_key == public_key)
            {
                return Err(protocol_error("已配对设备 ID 或公钥重复"));
            }
            registry.devices.push(DeviceEntry {
                id: id.to_owned(),
                name: name.to_owned(),
                public_key,
                added_at_ms: device.added_at_ms,
            });
        }
        Ok(registry)
    }

    /// 某静态公钥是否已配对。
    pub fn is_paired(&self, public_key: &[u8]) -> bool {
        self.devices
            .iter()
            .any(|device| device.public_key == public_key)
    }

    /// 登记或更新设备名称；公钥必须为 32 字节。
    pub fn register(
        &mut self,
        public_key: &[u8],
        name: &str,
        now_ms: i64,
    ) -> AppResult<PairedDevice> {
        if public_key.len() != 32 {
            return Err(protocol_error("设备公钥长度必须为 32 字节"));
        }
        let trimmed = name.trim();
        let resolved_name = if trimmed.is_empty() {
            "未命名设备"
        } else {
            trimmed
        };
        if resolved_name.chars().count() > MAX_NAME_CHARS {
            return Err(protocol_error("设备名称过长"));
        }
        if let Some(existing) = self
            .devices
            .iter_mut()
            .find(|device| device.public_key == public_key)
        {
            existing.name = resolved_name.to_owned();
            existing.added_at_ms = now_ms;
            return Ok(existing.view());
        }
        let mut id_bytes = [0u8; 12];
        fill_random(&mut id_bytes)?;
        let entry = DeviceEntry {
            id: format!("dev-{}", URL_SAFE_NO_PAD.encode(id_bytes)),
            name: resolved_name.to_owned(),
            public_key: public_key.to_vec(),
            added_at_ms: now_ms,
        };
        let view = entry.view();
        self.devices.push(entry);
        Ok(view)
    }

    /// 列出全部已配对设备。
    pub fn list(&self) -> Vec<PairedDevice> {
        self.devices.iter().map(DeviceEntry::view).collect()
    }

    fn public_key_for_id(&self, id: &str) -> Option<Vec<u8>> {
        self.devices
            .iter()
            .find(|device| device.id == id)
            .map(|device| device.public_key.clone())
    }

    /// 按设备 ID 撤销配对。
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.devices.len();
        self.devices.retain(|device| device.id != id);
        self.devices.len() != before
    }

    pub fn len(&self) -> usize {
        self.devices.len()
    }

    pub fn is_empty(&self) -> bool {
        self.devices.is_empty()
    }
}

/// 设备白名单变更回调（参数为变更后的完整设备列表，供桌面端持久化）。
pub type DeviceChangeHook = Arc<dyn Fn(Vec<PairedDevice>) + Send + Sync>;

/// 远程服务配置。
pub struct RemoteServerConfig {
    /// 监听地址；测试可用 `127.0.0.1:0`。
    pub bind_addr: SocketAddr,
    pub host_keys: ChannelKeyPair,
    pub host_name: String,
    pub host_version: String,
    /// `welcome` 中返回的直连地址；为空时使用实际监听地址。
    pub direct_addresses: Vec<String>,
    pub devices: DeviceRegistry,
    pub pairing: PairingRegistry,
    pub pairing_policy: Arc<dyn PairingPolicy>,
    pub host_handler: Arc<dyn HostHandler>,
    pub event_hub: Arc<EventHub>,
    pub device_change_hook: Option<DeviceChangeHook>,
    pub max_connections: usize,
    pub handshake_timeout: Duration,
    /// 可选的自托管中继地址（`http://host:4568` 或 `ws://host:4568`）。
    pub relay_url: Option<String>,
    /// 可选的中继访问密钥。
    pub relay_access_key: Option<String>,
}

/// 活跃会话底层句柄（支持关闭本地 TCP 或中继虚拟连接）。
enum ActiveHandle {
    Tcp(TcpStream),
    Relay(Arc<Mutex<TcpStream>>, u32),
}

impl ActiveHandle {
    fn shutdown(&self) {
        match self {
            Self::Tcp(stream) => {
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
            Self::Relay(writer, conn_id) => {
                if let Ok(mut w) = writer.lock() {
                    let _ = send_host_mux_frame(&mut w, FRAME_CLIENT_CLOSE, *conn_id, &[]);
                }
            }
        }
    }
}

/// 传输方式标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConnKind {
    RawTcp,
    WebSocket,
    Relay,
}

impl ConnKind {
    fn label(self) -> &'static str {
        match self {
            Self::RawTcp => "TCP",
            Self::WebSocket => "Web",
            Self::Relay => "Relay",
        }
    }
}

/// 已连接或曾连接过的设备活动状态（供桌面设置页展示在线态与连接方式）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceActivity {
    /// 设备静态公钥（Base64URL 无填充）。
    pub public_key: String,
    pub online: bool,
    /// 当前活跃传输方式：`Some("Web")` 或 `Some("TCP")`。
    pub transport: Option<String>,
    /// 最近一次收到消息或连接的时间戳（Unix 毫秒）。
    pub last_seen_ms: Option<i64>,
}

struct ActiveConnection {
    id: u64,
    remote_static: Vec<u8>,
    kind: ConnKind,
    handle: ActiveHandle,
}

#[derive(Default)]
struct ConnectionTracker {
    next_id: u64,
    active: Vec<ActiveConnection>,
    last_seen_by_key: std::collections::HashMap<Vec<u8>, i64>,
}

impl ConnectionTracker {
    fn register_tcp(
        &mut self,
        remote_static: &[u8],
        mode: TransportMode,
        stream: &TcpStream,
        now_ms: i64,
    ) -> AppResult<u64> {
        let control = stream
            .try_clone()
            .map_err(|err| protocol_error(format!("克隆连接控制句柄失败：{err}")))?;
        let kind = match mode {
            TransportMode::RawTcp => ConnKind::RawTcp,
            TransportMode::WebSocket => ConnKind::WebSocket,
        };
        Ok(self.push(remote_static, kind, ActiveHandle::Tcp(control), now_ms))
    }

    fn register_relay(
        &mut self,
        remote_static: &[u8],
        writer: Arc<Mutex<TcpStream>>,
        conn_id: u32,
        now_ms: i64,
    ) -> u64 {
        self.push(
            remote_static,
            ConnKind::Relay,
            ActiveHandle::Relay(writer, conn_id),
            now_ms,
        )
    }

    fn push(
        &mut self,
        remote_static: &[u8],
        kind: ConnKind,
        handle: ActiveHandle,
        now_ms: i64,
    ) -> u64 {
        self.next_id = self.next_id.wrapping_add(1);
        if self.next_id == 0 {
            self.next_id = 1;
        }
        let id = self.next_id;
        self.active.push(ActiveConnection {
            id,
            remote_static: remote_static.to_vec(),
            kind,
            handle,
        });
        self.last_seen_by_key.insert(remote_static.to_vec(), now_ms);
        id
    }

    fn touch(&mut self, remote_static: &[u8], now_ms: i64) {
        self.last_seen_by_key.insert(remote_static.to_vec(), now_ms);
    }

    fn unregister(&mut self, id: u64, now_ms: i64) {
        if let Some(pos) = self.active.iter().position(|entry| entry.id == id) {
            let removed = self.active.remove(pos);
            self.last_seen_by_key.insert(removed.remote_static, now_ms);
        }
    }

    fn shutdown_key(&mut self, public_key: &[u8]) {
        for entry in &self.active {
            if entry.remote_static == public_key {
                entry.handle.shutdown();
            }
        }
    }

    fn shutdown_all(&mut self) {
        for entry in &self.active {
            entry.handle.shutdown();
        }
    }

    fn snapshot(&self) -> Vec<DeviceActivity> {
        let mut by_key: std::collections::BTreeMap<Vec<u8>, DeviceActivity> =
            std::collections::BTreeMap::new();
        for (key, seen) in &self.last_seen_by_key {
            by_key.insert(
                key.clone(),
                DeviceActivity {
                    public_key: URL_SAFE_NO_PAD.encode(key),
                    online: false,
                    transport: None,
                    last_seen_ms: Some(*seen),
                },
            );
        }
        for entry in &self.active {
            let transport_label = entry.kind.label();
            let item = by_key
                .entry(entry.remote_static.clone())
                .or_insert_with(|| DeviceActivity {
                    public_key: URL_SAFE_NO_PAD.encode(&entry.remote_static),
                    online: true,
                    transport: Some(transport_label.to_owned()),
                    last_seen_ms: self.last_seen_by_key.get(&entry.remote_static).copied(),
                });
            item.online = true;
            item.transport = Some(transport_label.to_owned());
        }
        by_key.into_values().collect()
    }
}

struct SharedState {
    host_keys: ChannelKeyPair,
    host_name: String,
    host_version: String,
    direct_addresses: Vec<String>,
    devices: Mutex<DeviceRegistry>,
    pairing: Mutex<PairingRegistry>,
    pairing_policy: Arc<dyn PairingPolicy>,
    host_handler: Arc<dyn HostHandler>,
    event_hub: Arc<EventHub>,
    device_change_hook: Option<DeviceChangeHook>,
    connections: Mutex<ConnectionTracker>,
    active_connections: AtomicUsize,
    max_connections: usize,
    handshake_timeout: Duration,
    relay_status: Mutex<RelayStatus>,
}

/// 直连 TCP + 可选加密中继远程服务句柄；`Drop` 时停止接受新连接与中继隧道。
pub struct RemoteServer {
    local_addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
    accept_thread: Option<JoinHandle<()>>,
    relay_thread: Option<JoinHandle<()>>,
    state: Arc<SharedState>,
}

impl RemoteServer {
    /// 绑定端口并启动接受连接的后台线程（若配置了 `relay_url` 同时启动出站中继隧道）。
    pub fn start(config: RemoteServerConfig) -> AppResult<Self> {
        if config.handshake_timeout.is_zero() {
            return Err(protocol_error("握手超时必须大于 0"));
        }
        if config.max_connections == 0 {
            return Err(protocol_error("最大并发连接数必须大于 0"));
        }
        if config.host_name.trim().is_empty() {
            return Err(protocol_error("主机名不能为空"));
        }
        let listener = TcpListener::bind(config.bind_addr)
            .map_err(|err| protocol_error(format!("远程服务监听失败：{err}")))?;
        let local_addr = listener
            .local_addr()
            .map_err(|err| protocol_error(format!("读取远程服务地址失败：{err}")))?;
        let direct_addresses = if config.direct_addresses.is_empty() {
            vec![local_addr.to_string()]
        } else {
            config.direct_addresses
        };
        let state = Arc::new(SharedState {
            host_keys: config.host_keys,
            host_name: config.host_name,
            host_version: config.host_version,
            direct_addresses,
            devices: Mutex::new(config.devices),
            pairing: Mutex::new(config.pairing),
            pairing_policy: config.pairing_policy,
            host_handler: config.host_handler,
            event_hub: config.event_hub,
            device_change_hook: config.device_change_hook,
            connections: Mutex::new(ConnectionTracker::default()),
            active_connections: AtomicUsize::new(0),
            max_connections: config.max_connections,
            handshake_timeout: config.handshake_timeout,
            relay_status: Mutex::new(RelayStatus::default()),
        });
        let shutdown = Arc::new(AtomicBool::new(false));
        let accept_shutdown = Arc::clone(&shutdown);
        let accept_state = Arc::clone(&state);
        let accept_thread = thread::Builder::new()
            .name("arcpi-remote-accept".to_owned())
            .spawn(move || accept_loop(listener, accept_state, accept_shutdown))
            .map_err(|err| protocol_error(format!("启动远程服务线程失败：{err}")))?;

        let relay_thread = config
            .relay_url
            .map(|url| url.trim().to_owned())
            .filter(|url| !url.is_empty())
            .and_then(|relay_url| {
                let relay_key = config.relay_access_key;
                let r_state = Arc::clone(&state);
                let r_stop = Arc::clone(&shutdown);
                thread::Builder::new()
                    .name("arcpi-remote-relay".to_owned())
                    .spawn(move || relay_host_loop(relay_url, relay_key, r_state, r_stop))
                    .ok()
            });

        Ok(Self {
            local_addr,
            shutdown,
            accept_thread: Some(accept_thread),
            relay_thread,
            state,
        })
    }

    /// 获取当前中继隧道连接状态。
    pub fn relay_status(&self) -> RelayStatus {
        self.state
            .relay_status
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    /// 实际监听地址（端口为 0 时可用于发现随机端口）。
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// 主机 Noise 静态公钥。
    pub fn host_public_key(&self) -> &[u8] {
        self.state.host_keys.public_key()
    }

    /// 事件总线句柄（宿主线程发布 Agent 事件，服务端向订阅设备推送）。
    pub fn event_hub(&self) -> Arc<EventHub> {
        Arc::clone(&self.state.event_hub)
    }

    /// 主机名。
    pub fn host_name(&self) -> &str {
        &self.state.host_name
    }

    /// 生成新的待配对会话（供设置页展示二维码/短码）。
    pub fn issue_pairing_offer(&self, now_ms: i64) -> AppResult<PairingOffer> {
        let mut pairing = self
            .pairing_lock()
            .map_err(|_| protocol_error("配对表锁损坏"))?;
        pairing.issue(now_ms)
    }

    /// 当前有效的配对会话（只读副本）。
    pub fn active_pairing_offer(&self, now_ms: i64) -> Option<PairingOffer> {
        let pairing = self.pairing_lock().ok()?;
        pairing.active_offer(now_ms).cloned()
    }

    /// 列出已配对设备。
    pub fn paired_devices(&self) -> Vec<PairedDevice> {
        self.state
            .devices
            .lock()
            .map(|devices| devices.list())
            .unwrap_or_default()
    }

    /// 获取已连接或近期活跃设备的状态快照（不含密钥材料）。
    pub fn device_activity(&self) -> Vec<DeviceActivity> {
        self.state
            .connections
            .lock()
            .map(|tracker| tracker.snapshot())
            .unwrap_or_default()
    }

    /// 撤销设备配对；设备已不存在时返回 `false`。
    pub fn revoke_device(&self, id: &str) -> bool {
        let (public_key, devices) = {
            let Ok(mut devices) = self.state.devices.lock() else {
                return false;
            };
            let Some(public_key) = devices.public_key_for_id(id) else {
                return false;
            };
            if !devices.remove(id) {
                return false;
            }
            (public_key, devices.list())
        };
        if let Some(hook) = &self.state.device_change_hook {
            hook(devices);
        }
        if let Ok(mut connections) = self.state.connections.lock() {
            connections.shutdown_key(&public_key);
        }
        true
    }

    fn pairing_lock(&self) -> Result<std::sync::MutexGuard<'_, PairingRegistry>, ()> {
        self.state.pairing.lock().map_err(|_| ())
    }
}

impl Drop for RemoteServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Ok(mut connections) = self.state.connections.lock() {
            connections.shutdown_all();
        }
        let _ =
            TcpStream::connect_timeout(&wake_address(self.local_addr), Duration::from_millis(200));
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.relay_thread.take() {
            let _ = handle.join();
        }
    }
}

fn wake_address(addr: SocketAddr) -> SocketAddr {
    match addr {
        SocketAddr::V4(v4) if v4.ip().is_unspecified() => {
            SocketAddr::from(([127, 0, 0, 1], v4.port()))
        }
        SocketAddr::V6(v6) if v6.ip().is_unspecified() => SocketAddr::new(
            std::net::IpAddr::V6(std::net::Ipv6Addr::LOCALHOST),
            v6.port(),
        ),
        other => other,
    }
}

fn accept_loop(listener: TcpListener, state: Arc<SharedState>, shutdown: Arc<AtomicBool>) {
    for incoming in listener.incoming() {
        if shutdown.load(Ordering::SeqCst) {
            break;
        }
        match incoming {
            Ok(stream) => {
                let connection_state = Arc::clone(&state);
                let spawn_result = thread::Builder::new()
                    .name("arcpi-remote-conn".to_owned())
                    .spawn(move || {
                        if let Err(err) = handle_connection(stream, connection_state) {
                            tracing::debug!(error = %err.message, "remote connection ended");
                        }
                    });
                if let Err(err) = spawn_result {
                    tracing::warn!(error = %err, "spawn remote connection thread failed");
                }
            }
            Err(err) => tracing::debug!(error = %err, "remote accept failed"),
        }
    }
}

struct EstablishedChannel {
    channel: Channel,
    remote_static: Vec<u8>,
    verification_code: Option<String>,
}

struct ActiveConnectionGuard(Arc<SharedState>);

impl Drop for ActiveConnectionGuard {
    fn drop(&mut self) {
        self.0.active_connections.fetch_sub(1, Ordering::SeqCst);
    }
}

fn handle_connection(mut stream: TcpStream, state: Arc<SharedState>) -> AppResult<()> {
    if state.active_connections.fetch_add(1, Ordering::SeqCst) >= state.max_connections {
        state.active_connections.fetch_sub(1, Ordering::SeqCst);
        return Err(protocol_error("远程连接数已达上限"));
    }
    let _connection_guard = ActiveConnectionGuard(Arc::clone(&state));
    let _ = stream.set_nodelay(true);
    stream
        .set_read_timeout(Some(state.handshake_timeout))
        .map_err(|err| protocol_error(format!("设置握手读超时失败：{err}")))?;
    stream
        .set_write_timeout(Some(state.handshake_timeout))
        .map_err(|err| protocol_error(format!("设置握手写超时失败：{err}")))?;
    let mut prefix = [0u8; 4];
    let peeked = stream
        .peek(&mut prefix)
        .map_err(|err| protocol_error(format!("探测连接协议失败：{err}")))?;
    if peeked == 0 {
        return Ok(());
    }
    let mode = if is_http_prefix(&prefix[..peeked]) {
        let Some(req) = read_http_request(&mut stream)? else {
            return Ok(());
        };
        if req.path == "/ws" {
            let Some(ws_key) = req.ws_key.as_deref() else {
                let _ = serve_http_error(&mut stream, 400, "Bad Request");
                return Ok(());
            };
            if !req.is_websocket_upgrade || req.method != "GET" {
                let _ = serve_http_error(&mut stream, 400, "Bad Request");
                return Ok(());
            }
            accept_websocket(&mut stream, ws_key)?;
            TransportMode::WebSocket
        } else if (req.path == "/" || req.path == "/index.html")
            && (req.method == "GET" || req.method == "HEAD")
        {
            let _ = serve_http_web_client(&mut stream, req.method == "HEAD");
            return Ok(());
        } else {
            let _ = serve_http_error(&mut stream, 404, "Not Found");
            return Ok(());
        }
    } else {
        TransportMode::RawTcp
    };

    let first_message = match read_transport_frame(&mut stream, mode)? {
        TransportRead::Data(message) => message,
        TransportRead::Ping(payload) => {
            let _ = write_ws_pong(&mut stream, &payload);
            return Ok(());
        }
        TransportRead::Closed => return Ok(()),
    };
    let Some(established) = complete_handshake(&mut stream, mode, &state, &first_message)? else {
        return Ok(());
    };
    let connection_id = {
        let mut connections = state
            .connections
            .lock()
            .map_err(|_| protocol_error("连接表锁损坏"))?;
        connections.register_tcp(&established.remote_static, mode, &stream, now_unix_ms())?
    };
    let result = serve_session(stream, mode, Arc::clone(&state), established);
    if let Ok(mut connections) = state.connections.lock() {
        connections.unregister(connection_id, now_unix_ms());
    }
    result
}

fn set_relay_status(state: &SharedState, connected: bool, error: Option<String>) {
    if let Ok(mut s) = state.relay_status.lock() {
        s.connected = connected;
        s.error = error;
    }
}

fn relay_host_loop(
    relay_url: String,
    relay_key: Option<String>,
    state: Arc<SharedState>,
    shutdown: Arc<AtomicBool>,
) {
    let host_id = URL_SAFE_NO_PAD.encode(state.host_keys.public_key());
    while !shutdown.load(Ordering::SeqCst) {
        let mut stream = match connect_relay_host_ws(
            &relay_url,
            &host_id,
            relay_key.as_deref(),
            state.handshake_timeout,
        ) {
            Ok(s) => s,
            Err(err) => {
                set_relay_status(&state, false, Some(err.message));
                for _ in 0..20 {
                    if shutdown.load(Ordering::SeqCst) {
                        return;
                    }
                    thread::sleep(Duration::from_millis(150));
                }
                continue;
            }
        };
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
        let Ok(writer_clone) = stream.try_clone() else {
            set_relay_status(&state, false, Some("克隆中继写句柄失败".to_owned()));
            continue;
        };
        let writer = Arc::new(Mutex::new(writer_clone));
        set_relay_status(&state, true, None);

        let clients: Arc<Mutex<std::collections::HashMap<u32, std::sync::mpsc::Sender<Vec<u8>>>>> =
            Arc::new(Mutex::new(std::collections::HashMap::new()));
        let mut last_hb = std::time::Instant::now();

        while !shutdown.load(Ordering::SeqCst) {
            if last_hb.elapsed() >= Duration::from_secs(20) {
                last_hb = std::time::Instant::now();
                if let Ok(mut w) = writer.lock() {
                    if send_host_mux_frame(&mut w, FRAME_HEARTBEAT, 0, &[]).is_err() {
                        break;
                    }
                }
            }
            match read_transport_frame(&mut stream, TransportMode::WebSocket) {
                Ok(TransportRead::Data(raw)) => {
                    let Some((kind, conn_id, payload)) = decode_mux_frame(&raw) else {
                        continue;
                    };
                    match kind {
                        FRAME_CLIENT_OPEN => {
                            let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
                            if let Ok(mut map) = clients.lock() {
                                map.insert(conn_id, tx);
                            }
                            let c_state = Arc::clone(&state);
                            let c_writer = Arc::clone(&writer);
                            let c_clients = Arc::clone(&clients);
                            let _ = thread::Builder::new()
                                .name("arcpi-relay-session".to_owned())
                                .spawn(move || {
                                    let _ =
                                        serve_relay_virtual_conn(conn_id, rx, c_writer, c_state);
                                    if let Ok(mut map) = c_clients.lock() {
                                        map.remove(&conn_id);
                                    }
                                });
                        }
                        FRAME_DATA => {
                            let sender = clients
                                .lock()
                                .ok()
                                .and_then(|map| map.get(&conn_id).cloned());
                            if let Some(tx) = sender {
                                let _ = tx.send(payload.to_vec());
                            }
                        }
                        FRAME_CLIENT_CLOSE => {
                            if let Ok(mut map) = clients.lock() {
                                map.remove(&conn_id);
                            }
                        }
                        _ => {}
                    }
                }
                Ok(TransportRead::Ping(payload)) => {
                    if let Ok(mut w) = writer.lock() {
                        let _ = write_ws_pong(&mut *w, &payload);
                    }
                }
                Ok(TransportRead::Closed) => break,
                Err(err) => {
                    let lower = err.message.to_ascii_lowercase();
                    if lower.contains("timed out")
                        || lower.contains("would block")
                        || err.message.contains("10060")
                        || err.message.contains("10035")
                    {
                        continue;
                    }
                    set_relay_status(&state, false, Some(err.message));
                    break;
                }
            }
        }
        if let Ok(mut map) = clients.lock() {
            map.clear();
        }
        let _ = stream.shutdown(std::net::Shutdown::Both);
        if !shutdown.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_secs(2));
        }
    }
}

fn serve_relay_virtual_conn(
    conn_id: u32,
    rx: std::sync::mpsc::Receiver<Vec<u8>>,
    writer: Arc<Mutex<TcpStream>>,
    state: Arc<SharedState>,
) -> AppResult<()> {
    if state.active_connections.fetch_add(1, Ordering::SeqCst) >= state.max_connections {
        state.active_connections.fetch_sub(1, Ordering::SeqCst);
        return Err(protocol_error("远程连接数已达上限"));
    }
    let _guard = ActiveConnectionGuard(Arc::clone(&state));
    let Ok(first_message) = rx.recv_timeout(state.handshake_timeout) else {
        return Ok(());
    };
    let send_raw = |bytes: &[u8]| -> AppResult<()> {
        let mut w = writer.lock().map_err(|_| protocol_error("中继写锁损坏"))?;
        send_host_mux_frame(&mut w, FRAME_DATA, conn_id, bytes)
    };
    let established = {
        let mut found = None;
        if let Ok(mut handshake) = build_paired_responder(&state.host_keys) {
            if handshake_read(&mut handshake, &first_message).is_ok() {
                if let Some(remote_static) = handshake.get_remote_static().map(|k| k.to_vec()) {
                    let known = state
                        .devices
                        .lock()
                        .map(|d| d.is_paired(&remote_static))
                        .unwrap_or(false);
                    if known {
                        let resp = handshake_write(&mut handshake, &[])?;
                        send_raw(&resp)?;
                        let channel = Channel::from_handshake(handshake)?;
                        found = Some(EstablishedChannel {
                            channel,
                            remote_static,
                            verification_code: None,
                        });
                    }
                }
            }
        }
        if found.is_none() {
            let active_secret = state
                .pairing
                .lock()
                .ok()
                .and_then(|p| p.active_secret(now_unix_ms()));
            if let Some(psk) = active_secret {
                let mut handshake = build_pairing_responder(&state.host_keys, &psk)?;
                if handshake_read(&mut handshake, &first_message).is_ok() {
                    if let Some(remote_static) = handshake.get_remote_static().map(|k| k.to_vec()) {
                        let resp = handshake_write(&mut handshake, &[])?;
                        let hash = handshake_hash(&handshake)?;
                        let code = derive_verification_code(&hash)?;
                        send_raw(&resp)?;
                        let channel = Channel::from_handshake(handshake)?;
                        found = Some(EstablishedChannel {
                            channel,
                            remote_static,
                            verification_code: Some(code),
                        });
                    }
                }
            }
        }
        found
    };
    let Some(established) = established else {
        return Ok(());
    };
    let remote_static = established.remote_static.clone();
    let active_id = state.connections.lock().ok().map(|mut tracker| {
        tracker.register_relay(&remote_static, Arc::clone(&writer), conn_id, now_unix_ms())
    });

    let channel = Arc::new(Mutex::new(established.channel));
    let send_frame = {
        let ch = Arc::clone(&channel);
        let w = Arc::clone(&writer);
        Arc::new(move |frame: &ServerFrame| -> AppResult<()> {
            let plaintext = serde_json::to_vec(frame)
                .map_err(|err| protocol_error(format!("序列化服务端帧失败：{err}")))?;
            let mut ch_g = ch.lock().map_err(|_| protocol_error("通道锁损坏"))?;
            let ct = ch_g.encrypt(&plaintext)?;
            let mut w_g = w.lock().map_err(|_| protocol_error("中继写锁损坏"))?;
            send_host_mux_frame(&mut w_g, FRAME_DATA, conn_id, &ct)
        })
    };

    let read_plain = || -> AppResult<Option<Vec<u8>>> {
        match rx.recv_timeout(Duration::from_millis(CONNECTION_IDLE_TIMEOUT_MS)) {
            Ok(ct) => {
                let pt = channel
                    .lock()
                    .map_err(|_| protocol_error("通道锁损坏"))?
                    .decrypt(&ct)?;
                Ok(Some(pt))
            }
            Err(_) => Ok(None),
        }
    };

    let result = serve_session_core(
        &state,
        &remote_static,
        established.verification_code,
        read_plain,
        send_frame,
    );
    if let (Some(id), Ok(mut tracker)) = (active_id, state.connections.lock()) {
        tracker.unregister(id, now_unix_ms());
    }
    if let Ok(mut w) = writer.lock() {
        let _ = send_host_mux_frame(&mut w, FRAME_CLIENT_CLOSE, conn_id, &[]);
    }
    result
}

fn complete_handshake(
    stream: &mut TcpStream,
    mode: TransportMode,
    state: &SharedState,
    first_message: &[u8],
) -> AppResult<Option<EstablishedChannel>> {
    // 先按已配对设备（Noise_IK）尝试；密钥不在白名单时再尝试配对（Noise_IKpsk1）。
    if let Ok(mut handshake) = build_paired_responder(&state.host_keys) {
        if handshake_read(&mut handshake, first_message).is_ok() {
            let remote_static = handshake.get_remote_static().map(|key| key.to_vec());
            if let Some(remote_static) = remote_static {
                let known = state
                    .devices
                    .lock()
                    .map(|devices| devices.is_paired(&remote_static))
                    .unwrap_or(false);
                if known {
                    let response = handshake_write(&mut handshake, &[])?;
                    write_transport_frame(stream, mode, &response)?;
                    let channel = Channel::from_handshake(handshake)?;
                    return Ok(Some(EstablishedChannel {
                        channel,
                        remote_static,
                        verification_code: None,
                    }));
                }
            }
        }
    }

    let now = now_unix_ms();
    let active_secret = state
        .pairing
        .lock()
        .ok()
        .and_then(|pairing| pairing.active_secret(now));
    let Some(psk) = active_secret else {
        return Ok(None);
    };
    let mut handshake = build_pairing_responder(&state.host_keys, &psk)?;
    if handshake_read(&mut handshake, first_message).is_err() {
        return Ok(None);
    }
    let Some(remote_static) = handshake.get_remote_static().map(|key| key.to_vec()) else {
        return Ok(None);
    };
    let response = handshake_write(&mut handshake, &[])?;
    let hash = handshake_hash(&handshake)?;
    let verification_code = derive_verification_code(&hash)?;
    write_transport_frame(stream, mode, &response)?;
    let channel = Channel::from_handshake(handshake)?;
    Ok(Some(EstablishedChannel {
        channel,
        remote_static,
        verification_code: Some(verification_code),
    }))
}

struct ConnectionIo {
    mode: TransportMode,
    channel: Mutex<Channel>,
    writer: Mutex<TcpStream>,
}

impl ConnectionIo {
    fn new(stream: &TcpStream, mode: TransportMode, channel: Channel) -> AppResult<Self> {
        let writer = stream
            .try_clone()
            .map_err(|err| protocol_error(format!("克隆远程连接写入端失败：{err}")))?;
        Ok(Self {
            mode,
            channel: Mutex::new(channel),
            writer: Mutex::new(writer),
        })
    }

    fn read_frame(&self, reader: &mut TcpStream) -> AppResult<Option<Vec<u8>>> {
        let ciphertext = loop {
            match read_transport_frame(reader, self.mode)? {
                TransportRead::Data(bytes) => break bytes,
                TransportRead::Ping(payload) => {
                    let mut writer = self
                        .writer
                        .lock()
                        .map_err(|_| protocol_error("连接写锁损坏"))?;
                    write_ws_pong(&mut *writer, &payload)?;
                }
                TransportRead::Closed => return Ok(None),
            }
        };
        let plaintext = self
            .channel
            .lock()
            .map_err(|_| protocol_error("通道锁损坏"))?
            .decrypt(&ciphertext)?;
        Ok(Some(plaintext))
    }

    fn send(&self, frame: &ServerFrame) -> AppResult<()> {
        let plaintext = serde_json::to_vec(frame)
            .map_err(|err| protocol_error(format!("序列化服务端帧失败：{err}")))?;
        // 持有通道锁直到写入完成，保证 Noise nonce 顺序与线上帧顺序一致。
        let mut channel = self
            .channel
            .lock()
            .map_err(|_| protocol_error("通道锁损坏"))?;
        let ciphertext = channel.encrypt(&plaintext)?;
        let mut writer = self
            .writer
            .lock()
            .map_err(|_| protocol_error("连接写锁损坏"))?;
        write_transport_frame(&mut *writer, self.mode, &ciphertext)
    }
}

type FrameSender = Arc<dyn Fn(&ServerFrame) -> AppResult<()> + Send + Sync>;

struct StopSignal(Arc<AtomicBool>);

impl Drop for StopSignal {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

fn serve_session(
    stream: TcpStream,
    mode: TransportMode,
    state: Arc<SharedState>,
    established: EstablishedChannel,
) -> AppResult<()> {
    let EstablishedChannel {
        channel,
        remote_static,
        verification_code,
    } = established;
    let io = Arc::new(ConnectionIo::new(&stream, mode, channel)?);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(CONNECTION_IDLE_TIMEOUT_MS)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(CONNECTION_WRITE_TIMEOUT_MS)));
    let send_io = Arc::clone(&io);
    let send_frame = Arc::new(move |frame: &ServerFrame| send_io.send(frame));
    let mut reader = stream;
    let read_plain = || io.read_frame(&mut reader);
    serve_session_core(
        &state,
        &remote_static,
        verification_code,
        read_plain,
        send_frame,
    )
}

fn serve_session_core(
    state: &Arc<SharedState>,
    remote_static: &[u8],
    verification_code: Option<String>,
    mut read_plain: impl FnMut() -> AppResult<Option<Vec<u8>>>,
    send_frame: FrameSender,
) -> AppResult<()> {
    let Some(first_plain) = read_plain()? else {
        return Ok(());
    };
    let first_frame: ClientFrame = match serde_json::from_slice(&first_plain) {
        Ok(frame) => frame,
        Err(err) => {
            tracing::debug!(error = %err, "remote malformed hello frame");
            let _ = send_frame(&ServerFrame::Closing(Closing {
                reason: "invalid_frame".to_owned(),
            }));
            return Ok(());
        }
    };
    let ClientFrame::Hello(hello) = first_frame else {
        let _ = send_frame(&ServerFrame::Closing(Closing {
            reason: "expected_hello".to_owned(),
        }));
        return Ok(());
    };
    if hello.validate().is_err() {
        let _ = send_frame(&ServerFrame::Closing(Closing {
            reason: "invalid_hello".to_owned(),
        }));
        return Ok(());
    }
    let Some(protocol_version) = negotiate_version(
        hello.protocol_min,
        hello.protocol_max,
        MIN_PROTOCOL_VERSION,
        PROTOCOL_VERSION,
    ) else {
        let _ = send_frame(&ServerFrame::Closing(Closing {
            reason: "unsupported_protocol".to_owned(),
        }));
        return Ok(());
    };

    let trimmed_name = hello.device_name.trim();
    let device_name = if trimmed_name.is_empty() {
        "未命名设备"
    } else {
        trimmed_name
    };
    let mut pairing_info = None;
    match verification_code {
        Some(code) => {
            if !state.pairing_policy.confirm_pairing(device_name, &code) {
                let _ = send_frame(&ServerFrame::Closing(Closing {
                    reason: "pairing_rejected".to_owned(),
                }));
                return Ok(());
            }
            let now = now_unix_ms();
            let updated_devices = {
                let mut devices = state
                    .devices
                    .lock()
                    .map_err(|_| protocol_error("设备表锁损坏"))?;
                devices.register(remote_static, device_name, now)?;
                devices.list()
            };
            if let Some(hook) = &state.device_change_hook {
                hook(updated_devices);
            }
            if let Ok(mut pairing) = state.pairing.lock() {
                pairing.consume();
            }
            pairing_info = Some(PairingWelcome {
                verification_code: code,
            });
        }
        None => {
            let known = state
                .devices
                .lock()
                .map(|devices| devices.is_paired(remote_static))
                .unwrap_or(false);
            if !known {
                let _ = send_frame(&ServerFrame::Closing(Closing {
                    reason: "device_revoked".to_owned(),
                }));
                return Ok(());
            }
        }
    }

    let server_features: Vec<String> = SUPPORTED_FEATURES
        .iter()
        .map(|feature| (*feature).to_owned())
        .collect();
    let welcome = Welcome {
        protocol_version,
        host: HostInfo {
            name: state.host_name.clone(),
            version: state.host_version.clone(),
        },
        features: negotiate_features(&hello.features, &server_features),
        direct_addresses: state.direct_addresses.clone(),
        pairing: pairing_info,
    };
    send_frame(&ServerFrame::Welcome(welcome))?;

    let stop = Arc::new(AtomicBool::new(false));
    let _stop_guard = StopSignal(Arc::clone(&stop));
    let mut subscribed = false;

    loop {
        let Some(plain) = read_plain()? else {
            return Ok(());
        };
        if let Ok(mut connections) = state.connections.lock() {
            connections.touch(remote_static, now_unix_ms());
        }
        let frame: ClientFrame = match serde_json::from_slice(&plain) {
            Ok(frame) => frame,
            Err(err) => {
                tracing::debug!(error = %err, "remote malformed rpc frame");
                let _ = send_frame(&ServerFrame::Closing(Closing {
                    reason: "invalid_frame".to_owned(),
                }));
                return Ok(());
            }
        };
        match frame {
            ClientFrame::Hello(_) => {
                let _ = send_frame(&ServerFrame::Closing(Closing {
                    reason: "unexpected_hello".to_owned(),
                }));
                return Ok(());
            }
            ClientFrame::Subscribe(subscribe) => {
                if subscribed {
                    let _ = send_frame(&ServerFrame::Closing(Closing {
                        reason: "already_subscribed".to_owned(),
                    }));
                    return Ok(());
                }
                if subscribe.validate().is_err() {
                    let _ = send_frame(&ServerFrame::Closing(Closing {
                        reason: "invalid_frame".to_owned(),
                    }));
                    return Ok(());
                }
                let (backlog, receiver) = state.event_hub.subscribe(subscribe.since_seq);
                let filter = subscribe.session_ids;
                let writer_send = Arc::clone(&send_frame);
                let writer_stop = Arc::clone(&stop);
                let spawn_result = thread::Builder::new()
                    .name("arcpi-remote-events".to_owned())
                    .spawn(move || {
                        let emit = |frame: EventFrame| -> bool {
                            if let Some(filter) = filter.as_ref() {
                                if !filter.contains(&frame.envelope.session_id) {
                                    return true;
                                }
                            }
                            writer_send(&ServerFrame::Event(frame)).is_ok()
                        };
                        for frame in backlog {
                            if !emit(frame) {
                                return;
                            }
                        }
                        loop {
                            if writer_stop.load(Ordering::SeqCst) {
                                return;
                            }
                            match receiver.recv_timeout(Duration::from_millis(100)) {
                                Ok(frame) => {
                                    if !emit(frame) {
                                        return;
                                    }
                                }
                                Err(RecvTimeoutError::Timeout) => {}
                                Err(RecvTimeoutError::Disconnected) => return,
                            }
                        }
                    });
                if let Err(err) = spawn_result {
                    tracing::warn!(error = %err, "spawn remote event writer failed");
                    let _ = send_frame(&ServerFrame::Closing(Closing {
                        reason: "event_writer_failed".to_owned(),
                    }));
                    return Ok(());
                }
                subscribed = true;
            }
            ClientFrame::Ping { seq } => {
                send_frame(&ServerFrame::Pong { seq })?;
            }
            ClientFrame::Request(request) => {
                let response = if let Err(err) = request.validate() {
                    RpcResponse::failure(request.id, "INVALID_REQUEST", err.message)
                } else {
                    handle_request(state, &request, protocol_version)
                };
                send_frame(&ServerFrame::Response(response))?;
            }
        }
    }
}

fn handle_request(state: &SharedState, request: &RpcRequest, protocol_version: u16) -> RpcResponse {
    let outcome = match request.method.as_str() {
        "host.ping" => Ok(json!({ "pong": true })),
        "host.info" => Ok(json!({
            "name": state.host_name,
            "hostname": state.host_name,
            "version": state.host_version,
            "app_version": state.host_version,
            "protocol_version": protocol_version,
            "host_id": URL_SAFE_NO_PAD.encode(state.host_keys.public_key()),
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "features": SUPPORTED_FEATURES,
            "capabilities": {
                "since_seq": true,
                "files_ro": true,
                "profiles_list": true,
                "data_lane": false,
            },
        })),
        method => state
            .host_handler
            .handle_request(method, request.params.clone()),
    };
    match outcome {
        Ok(result) => RpcResponse::success(request.id, result),
        Err(err) => RpcResponse::failure(request.id, format!("{:?}", err.code), err.message),
    }
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ac_device_registry_register_list_and_revoke() {
        let mut registry = DeviceRegistry::new();
        assert!(registry.is_empty());
        let key = [0x11u8; 32];
        let device = registry
            .register(&key, "  Pixel 9 ", 1_000)
            .expect("register");
        assert_eq!(device.name, "Pixel 9");
        assert!(device.id.starts_with("dev-"));
        assert!(registry.is_paired(&key));
        assert_eq!(registry.len(), 1);

        let renamed = registry
            .register(&key, "Pixel 9 Pro", 2_000)
            .expect("re-register");
        assert_eq!(renamed.id, device.id);
        assert_eq!(registry.len(), 1);
        assert_eq!(registry.list()[0].name, "Pixel 9 Pro");

        assert!(registry.register(&[0u8; 31], "bad", 3_000).is_err());
        assert!(registry.remove(&device.id));
        assert!(!registry.is_paired(&key));
        assert!(!registry.remove(&device.id));
    }

    #[test]
    fn ac_device_registry_restores_from_paired_devices() {
        let public_key = URL_SAFE_NO_PAD.encode([0x22u8; 32]);
        let restored = DeviceRegistry::from_paired_devices(vec![PairedDevice {
            id: "dev-1".to_owned(),
            name: "Pixel 9".to_owned(),
            public_key: public_key.clone(),
            added_at_ms: 123,
        }])
        .expect("restore devices");
        assert!(restored.is_paired(&[0x22u8; 32]));
        assert_eq!(restored.list()[0].public_key, public_key);
        assert_eq!(restored.list()[0].added_at_ms, 123);

        assert!(DeviceRegistry::from_paired_devices(vec![PairedDevice {
            id: "dev-2".to_owned(),
            name: "Bad".to_owned(),
            public_key: URL_SAFE_NO_PAD.encode([0x33u8; 31]),
            added_at_ms: 1,
        }])
        .is_err());
        assert!(DeviceRegistry::from_paired_devices(vec![
            PairedDevice {
                id: "dev-1".to_owned(),
                name: "A".to_owned(),
                public_key: URL_SAFE_NO_PAD.encode([0x44u8; 32]),
                added_at_ms: 1,
            },
            PairedDevice {
                id: "dev-1".to_owned(),
                name: "B".to_owned(),
                public_key: URL_SAFE_NO_PAD.encode([0x45u8; 32]),
                added_at_ms: 2,
            },
        ])
        .is_err());
    }

    #[test]
    fn ac_wake_address_maps_unspecified_binds_to_loopback() {
        assert_eq!(
            wake_address("0.0.0.0:4567".parse().expect("v4 addr")),
            "127.0.0.1:4567".parse().expect("loopback v4")
        );
        assert_eq!(
            wake_address("[::]:4567".parse().expect("v6 addr")),
            "[::1]:4567".parse().expect("loopback v6")
        );
        assert_eq!(
            wake_address("127.0.0.1:4567".parse().expect("addr")),
            "127.0.0.1:4567".parse().expect("loopback")
        );
    }

    #[test]
    fn ac_connection_tracker_reports_online_transport_and_last_seen() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let client = TcpStream::connect(addr).expect("connect");
        let (server, _) = listener.accept().expect("accept");
        let key = [0x55u8; 32];
        let mut tracker = ConnectionTracker::default();
        let id = tracker
            .register_tcp(&key, TransportMode::WebSocket, &server, 1_000)
            .expect("register");
        let snap = tracker.snapshot();
        assert_eq!(snap.len(), 1);
        assert!(snap[0].online);
        assert_eq!(snap[0].transport.as_deref(), Some("Web"));
        assert_eq!(snap[0].last_seen_ms, Some(1_000));

        tracker.touch(&key, 2_500);
        tracker.unregister(id, 3_000);
        let offline = tracker.snapshot();
        assert_eq!(offline.len(), 1);
        assert!(!offline[0].online);
        assert_eq!(offline[0].transport, None);
        assert_eq!(offline[0].last_seen_ms, Some(3_000));
        drop(client);
    }
}
