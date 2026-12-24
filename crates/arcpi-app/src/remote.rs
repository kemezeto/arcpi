//! 桌面入口的远程访问装配（ADR-019 P1b）：
//! 主机身份/设备持久化、远程服务启停、配对人工确认、事件总线与请求队列桥接。

use std::net::UdpSocket;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use arcpi_contract::{AgentEventEnvelope, AppError, AppErrorCode, AppResult};
use arcpi_core::AppCore;
use arcpi_host::{
    HostEventSink, RemoteAccessController, RemoteAccessSnapshot, RemoteDeviceView,
    RemotePairingOfferView, RemotePairingRequestView, RemoteRequestSender,
};
use arcpi_remote::{
    ChannelKeyPair, DeviceChangeHook, DeviceRegistry, EventHub, HostHandler, PairedDevice,
    PairingPayload, PairingPolicy, PairingRegistry, RemoteServer, RemoteServerConfig,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};

/// 默认远程服务端口。
pub const DEFAULT_REMOTE_PORT: u16 = 4567;

/// 等待桌面端人工确认配对的最长时间。
const PAIRING_CONFIRM_TIMEOUT: Duration = Duration::from_secs(120);

/// 同时挂起的配对请求上限，防止未认证连接耗尽资源。
const MAX_PENDING_PAIRINGS: usize = 8;

/// 握手/首帧超时。
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// 桌面启动时加载的远程访问持久状态。
pub struct RemoteIdentityInit {
    pub host_keys: ChannelKeyPair,
    pub devices: Vec<PairedDevice>,
}

/// 读取或初始化主机远程访问身份与已配对设备（使用 `AppCore` 单写入口）。
pub fn load_remote_state(core: &mut AppCore) -> AppResult<RemoteIdentityInit> {
    let host_keys = match core.load_remote_identity()? {
        Some(record) => decode_identity(&record.public_key, &record.private_key)?,
        None => {
            let keys = ChannelKeyPair::generate()?;
            let public_key = URL_SAFE_NO_PAD.encode(keys.public_key());
            let private_key = URL_SAFE_NO_PAD.encode(keys.private_key());
            core.save_remote_identity(&public_key, &private_key)?;
            keys
        }
    };
    let devices = core
        .list_paired_devices()?
        .into_iter()
        .map(|record| PairedDevice {
            id: record.id,
            name: record.name,
            public_key: record.public_key,
            added_at_ms: record.added_at,
        })
        .collect();
    Ok(RemoteIdentityInit { host_keys, devices })
}

fn decode_identity(public_key: &str, private_key: &str) -> AppResult<ChannelKeyPair> {
    let public = URL_SAFE_NO_PAD
        .decode(public_key.trim())
        .map_err(|err| remote_error(format!("主机公钥不是合法 Base64URL：{err}")))?;
    let private = URL_SAFE_NO_PAD
        .decode(private_key.trim())
        .map_err(|err| remote_error(format!("主机私钥不是合法 Base64URL：{err}")))?;
    ChannelKeyPair::from_parts(&private, &public)
}

/// 事件总线出口：把 UI 线程落库后的事件转发给已订阅的远程客户端。
pub struct EventHubSink {
    hub: Arc<EventHub>,
}

impl EventHubSink {
    pub fn new(hub: Arc<EventHub>) -> Self {
        Self { hub }
    }
}

impl HostEventSink for EventHubSink {
    fn publish(&self, envelope: AgentEventEnvelope) {
        self.hub.publish(envelope);
    }
}

struct QueuedHostHandler {
    sender: RemoteRequestSender,
}

impl HostHandler for QueuedHostHandler {
    fn handle_request(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> AppResult<serde_json::Value> {
        self.sender.submit(method, params)
    }
}

struct PendingPairing {
    id: String,
    device_name: String,
    verification_code: String,
    reply: SyncSender<bool>,
}

#[derive(Default)]
struct PairingShared {
    pending: Mutex<Vec<PendingPairing>>,
    next_id: AtomicU64,
}

impl PairingShared {
    fn reject_all(&self) {
        let Ok(mut pending) = self.pending.lock() else {
            return;
        };
        for item in pending.drain(..) {
            let _ = item.reply.send(false);
        }
    }

    fn confirm(&self, request_id: &str, accept: bool) -> AppResult<()> {
        let item = {
            let mut pending = self
                .pending
                .lock()
                .map_err(|_| remote_error("配对请求表锁损坏"))?;
            let Some(index) = pending.iter().position(|item| item.id == request_id) else {
                return Err(remote_error("配对请求不存在或已过期"));
            };
            pending.remove(index)
        };
        item.reply
            .send(accept)
            .map_err(|_| remote_error("配对请求已超时或被取消"))
    }

    fn views(&self) -> Vec<RemotePairingRequestView> {
        self.pending
            .lock()
            .map(|pending| {
                pending
                    .iter()
                    .map(|item| RemotePairingRequestView {
                        id: item.id.clone(),
                        device_name: item.device_name.clone(),
                        verification_code: item.verification_code.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

struct UiPairingPolicy {
    shared: Arc<PairingShared>,
}

impl PairingPolicy for UiPairingPolicy {
    fn confirm_pairing(&self, device_name: &str, verification_code: &str) -> bool {
        let id = format!(
            "pair-{}",
            self.shared.next_id.fetch_add(1, Ordering::SeqCst)
        );
        let (sender, receiver) = mpsc::sync_channel(1);
        {
            let Ok(mut pending) = self.shared.pending.lock() else {
                return false;
            };
            if pending.len() >= MAX_PENDING_PAIRINGS {
                return false;
            }
            pending.push(PendingPairing {
                id: id.clone(),
                device_name: device_name.to_owned(),
                verification_code: verification_code.to_owned(),
                reply: sender,
            });
        }
        match receiver.recv_timeout(PAIRING_CONFIRM_TIMEOUT) {
            Ok(accept) => accept,
            Err(_) => {
                if let Ok(mut pending) = self.shared.pending.lock() {
                    pending.retain(|item| item.id != id);
                }
                false
            }
        }
    }
}

struct DeviceSync {
    latest: Vec<PairedDevice>,
    dirty: bool,
}

/// 桌面端远程访问控制器实现（由 `ArcPiShell` 在 UI 线程持有）。
pub struct RemoteAccessRuntime {
    host_keys: ChannelKeyPair,
    host_name: String,
    port: u16,
    allow_lan: bool,
    server: Option<RemoteServer>,
    direct_addresses: Vec<String>,
    listen_addr: Option<String>,
    error: Option<String>,
    offer: Option<RemotePairingOfferView>,
    request_sender: RemoteRequestSender,
    event_hub: Arc<EventHub>,
    pairing_shared: Arc<PairingShared>,
    device_sync: Arc<Mutex<DeviceSync>>,
}

impl RemoteAccessRuntime {
    pub fn new(
        init: RemoteIdentityInit,
        request_sender: RemoteRequestSender,
        event_hub: Arc<EventHub>,
        port: u16,
    ) -> Self {
        let device_sync = Arc::new(Mutex::new(DeviceSync {
            latest: init.devices,
            dirty: false,
        }));
        Self {
            host_keys: init.host_keys,
            host_name: default_host_name(),
            port,
            allow_lan: false,
            server: None,
            direct_addresses: Vec::new(),
            listen_addr: None,
            error: None,
            offer: None,
            request_sender,
            event_hub,
            pairing_shared: Arc::new(PairingShared::default()),
            device_sync,
        }
    }

    fn device_hook(&self) -> DeviceChangeHook {
        let sync = Arc::clone(&self.device_sync);
        Arc::new(move |devices: Vec<PairedDevice>| {
            if let Ok(mut guard) = sync.lock() {
                guard.latest = devices;
                guard.dirty = true;
            }
        })
    }

    fn start_server(&mut self, allow_lan: bool) -> AppResult<()> {
        self.stop_server_internal();
        self.event_hub.clear();
        let bind_ip = if allow_lan { "0.0.0.0" } else { "127.0.0.1" };
        let bind_addr = format!("{bind_ip}:{}", self.port)
            .parse()
            .map_err(|err| remote_error(format!("远程监听地址非法：{err}")))?;
        let devices = {
            let latest = self
                .device_sync
                .lock()
                .map(|guard| guard.latest.clone())
                .unwrap_or_default();
            DeviceRegistry::from_paired_devices(latest)?
        };
        let direct_addresses = if allow_lan && self.port != 0 {
            lan_addresses(self.port)
        } else {
            Vec::new()
        };
        let config = RemoteServerConfig {
            bind_addr,
            host_keys: self.host_keys.clone(),
            host_name: self.host_name.clone(),
            host_version: env!("CARGO_PKG_VERSION").to_owned(),
            direct_addresses,
            devices,
            pairing: PairingRegistry::new(),
            pairing_policy: Arc::new(UiPairingPolicy {
                shared: Arc::clone(&self.pairing_shared),
            }),
            host_handler: Arc::new(QueuedHostHandler {
                sender: self.request_sender.clone(),
            }),
            event_hub: Arc::clone(&self.event_hub),
            device_change_hook: Some(self.device_hook()),
            max_connections: arcpi_remote::DEFAULT_MAX_CONNECTIONS,
            handshake_timeout: HANDSHAKE_TIMEOUT,
        };
        match RemoteServer::start(config) {
            Ok(server) => {
                let actual_port = server.local_addr().port();
                let addresses = if allow_lan {
                    lan_addresses(actual_port)
                } else {
                    vec![format!("127.0.0.1:{actual_port}")]
                };
                self.listen_addr = Some(if allow_lan {
                    format!("0.0.0.0:{actual_port}")
                } else {
                    format!("127.0.0.1:{actual_port}")
                });
                self.direct_addresses = addresses;
                self.server = Some(server);
                self.allow_lan = allow_lan;
                self.error = None;
                self.offer = None;
                Ok(())
            }
            Err(err) => {
                self.server = None;
                self.listen_addr = None;
                self.offer = None;
                self.error = Some(err.message.clone());
                Err(err)
            }
        }
    }

    fn stop_server_internal(&mut self) {
        self.pairing_shared.reject_all();
        self.server = None;
        self.listen_addr = None;
        self.offer = None;
        self.direct_addresses.clear();
        self.event_hub.clear();
    }
}

impl RemoteAccessController for RemoteAccessRuntime {
    fn set_enabled(&mut self, enabled: bool, allow_lan: bool) -> AppResult<()> {
        if enabled {
            if self.server.is_some() && self.allow_lan == allow_lan {
                return Ok(());
            }
            self.start_server(allow_lan)
        } else {
            self.stop_server_internal();
            self.error = None;
            Ok(())
        }
    }

    fn issue_pairing(&mut self) -> AppResult<()> {
        let offer_view = {
            let Some(server) = self.server.as_ref() else {
                return Err(remote_error("远程访问未启用，无法生成配对链接"));
            };
            let offer = server.issue_pairing_offer(now_unix_ms())?;
            let addresses = if self.direct_addresses.is_empty() {
                vec![format!("127.0.0.1:{}", server.local_addr().port())]
            } else {
                self.direct_addresses.clone()
            };
            let payload = PairingPayload::new(
                server.host_public_key(),
                self.host_name.clone(),
                addresses,
                &offer.secret,
                offer.expires_at_ms,
            )?;
            RemotePairingOfferView {
                link: payload.to_link()?,
                short_code: offer.code,
                expires_at_ms: offer.expires_at_ms,
            }
        };
        self.offer = Some(offer_view);
        Ok(())
    }

    fn confirm_pairing(&mut self, request_id: &str, accept: bool) -> AppResult<()> {
        self.pairing_shared.confirm(request_id, accept)
    }

    fn revoke_device(&mut self, device_id: &str) -> AppResult<()> {
        if let Some(server) = self.server.as_ref() {
            if !server.revoke_device(device_id) {
                return Err(remote_error("设备不存在或已被撤销"));
            }
            return Ok(());
        }
        let mut guard = self
            .device_sync
            .lock()
            .map_err(|_| remote_error("设备表锁损坏"))?;
        let before = guard.latest.len();
        guard.latest.retain(|device| device.id != device_id);
        if guard.latest.len() == before {
            return Err(remote_error("设备不存在或已被撤销"));
        }
        guard.dirty = true;
        Ok(())
    }

    fn snapshot(&self) -> RemoteAccessSnapshot {
        let now = now_unix_ms();
        let pairing = self
            .offer
            .as_ref()
            .filter(|offer| offer.expires_at_ms > now)
            .cloned();
        let devices = self
            .device_sync
            .lock()
            .map(|guard| guard.latest.iter().map(device_view).collect())
            .unwrap_or_default();
        RemoteAccessSnapshot {
            running: self.server.is_some(),
            listen_addr: self.listen_addr.clone(),
            error: self.error.clone(),
            pairing,
            pending_pairings: self.pairing_shared.views(),
            devices,
        }
    }

    fn take_dirty_devices(&mut self) -> Option<Vec<RemoteDeviceView>> {
        let Ok(mut guard) = self.device_sync.lock() else {
            return None;
        };
        if !guard.dirty {
            return None;
        }
        guard.dirty = false;
        Some(guard.latest.iter().map(device_view).collect())
    }
}

fn device_view(device: &PairedDevice) -> RemoteDeviceView {
    RemoteDeviceView {
        id: device.id.clone(),
        name: device.name.clone(),
        public_key: device.public_key.clone(),
        added_at_ms: device.added_at_ms,
    }
}

fn default_host_name() -> String {
    std::env::var("COMPUTERNAME")
        .ok()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "ArcPi Desktop".to_owned())
}

/// 探测本机可用的局域网 IPv4 地址（UDP connect 不会实际发包）。
fn local_ipv4() -> Option<std::net::Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:80").ok()?;
    match socket.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(ip) => Some(ip),
        std::net::IpAddr::V6(_) => None,
    }
}

fn lan_addresses(port: u16) -> Vec<String> {
    let mut addresses = Vec::new();
    if let Some(ip) = local_ipv4() {
        addresses.push(format!("{ip}:{port}"));
    }
    let loopback = format!("127.0.0.1:{port}");
    if !addresses.contains(&loopback) {
        addresses.push(loopback);
    }
    addresses
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn remote_error(message: impl Into<String>) -> AppError {
    AppError::new(AppErrorCode::AdapterProtocolError, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcpi_core::PairedDeviceRecord;

    fn test_runtime(init: RemoteIdentityInit, port: u16) -> (RemoteAccessRuntime, Arc<EventHub>) {
        let queue = arcpi_host::RemoteRequestQueue::new();
        let sender = queue.sender();
        let event_hub = Arc::new(EventHub::new());
        let runtime = RemoteAccessRuntime::new(init, sender, Arc::clone(&event_hub), port);
        // 保持队列存活直到 controller 释放；测试中无真实 RPC 请求。
        std::mem::forget(queue);
        (runtime, event_hub)
    }

    #[test]
    fn ac_remote_state_persists_identity_and_devices() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let first = load_remote_state(&mut core).expect("init remote state");
        assert!(first.devices.is_empty());
        let public_key = first.host_keys.public_key().to_vec();
        assert_eq!(public_key.len(), 32);
        let second = load_remote_state(&mut core).expect("reload remote state");
        assert_eq!(second.host_keys.public_key(), public_key.as_slice());
        assert!(second.devices.is_empty());

        core.replace_paired_devices(&[PairedDeviceRecord {
            id: "dev-1".to_owned(),
            name: "Pixel 9".to_owned(),
            public_key: URL_SAFE_NO_PAD.encode([0x33u8; 32]),
            added_at: 42,
        }])
        .expect("save paired device");
        let third = load_remote_state(&mut core).expect("reload with devices");
        assert_eq!(third.devices.len(), 1);
        assert_eq!(third.devices[0].name, "Pixel 9");
        assert_eq!(third.devices[0].added_at_ms, 42);
    }

    #[test]
    fn ac_controller_enable_issue_pairing_and_disable() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let init = load_remote_state(&mut core).expect("init remote state");
        let (mut runtime, _hub) = test_runtime(init, 0);
        assert!(!runtime.snapshot().running);
        assert!(runtime.issue_pairing().is_err());
        assert!(runtime.set_enabled(false, false).is_ok());

        runtime.set_enabled(true, false).expect("enable remote");
        let snapshot = runtime.snapshot();
        assert!(snapshot.running);
        assert!(snapshot
            .listen_addr
            .as_deref()
            .is_some_and(|addr| addr.starts_with("127.0.0.1:")));
        assert!(snapshot.pairing.is_none());
        assert!(snapshot.pending_pairings.is_empty());

        // 重复启用同一配置应为幂等操作。
        runtime.set_enabled(true, false).expect("enable idempotent");

        runtime.issue_pairing().expect("issue pairing");
        let snapshot = runtime.snapshot();
        let pairing = snapshot.pairing.expect("pairing offer");
        assert!(pairing.link.starts_with("arcpi://pair#"));
        assert_eq!(pairing.short_code.len(), 9);
        assert!(pairing.expires_at_ms > now_unix_ms());

        assert!(runtime.revoke_device("missing-device").is_err());
        runtime.set_enabled(false, false).expect("disable remote");
        let snapshot = runtime.snapshot();
        assert!(!snapshot.running);
        assert!(snapshot.listen_addr.is_none());
        assert!(snapshot.pairing.is_none());
        assert!(runtime.revoke_device("missing-device").is_err());
    }

    #[test]
    fn ac_pairing_policy_waits_for_ui_confirmation() {
        let shared = Arc::new(PairingShared::default());
        let policy = UiPairingPolicy {
            shared: Arc::clone(&shared),
        };
        let worker = std::thread::spawn(move || policy.confirm_pairing("Pixel 9", "123456"));
        let request_id = loop {
            let views = shared.views();
            if let Some(view) = views.first() {
                assert_eq!(view.device_name, "Pixel 9");
                assert_eq!(view.verification_code, "123456");
                break view.id.clone();
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        shared.confirm(&request_id, true).expect("confirm pairing");
        assert!(worker.join().expect("pairing worker"));
        assert!(shared.views().is_empty());
        assert!(shared.confirm(&request_id, true).is_err());

        let shared = Arc::new(PairingShared::default());
        let policy = UiPairingPolicy {
            shared: Arc::clone(&shared),
        };
        let worker = std::thread::spawn(move || policy.confirm_pairing("Tablet", "654321"));
        loop {
            if let Some(view) = shared.views().first() {
                let id = view.id.clone();
                shared.confirm(&id, false).expect("reject pairing");
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!worker.join().expect("pairing worker"));
    }

    #[test]
    fn ac_controller_pairing_flow_waits_for_confirmation_and_tracks_devices() {
        use std::net::TcpStream;

        use arcpi_remote::protocol::{
            ClientFrame, ClientInfo, Hello, ServerFrame, MIN_PROTOCOL_VERSION, PROTOCOL_VERSION,
        };
        use arcpi_remote::{
            build_pairing_initiator, decode_pairing_link, derive_verification_code, handshake_hash,
            handshake_read, handshake_write, read_frame, write_frame, Channel, ChannelKeyPair,
        };

        let mut core = AppCore::open_in_memory().expect("open core");
        let init = load_remote_state(&mut core).expect("init remote state");
        let (mut runtime, _hub) = test_runtime(init, 0);
        runtime.set_enabled(true, false).expect("enable remote");
        runtime.issue_pairing().expect("issue pairing");
        let snapshot = runtime.snapshot();
        let listen_addr = snapshot.listen_addr.clone().expect("listen addr");
        let link = snapshot
            .pairing
            .as_ref()
            .expect("pairing offer")
            .link
            .clone();

        let payload = decode_pairing_link(&link).expect("decode pairing link");
        let host_public_key = payload.host_public_key_bytes().expect("host key");
        let secret = payload.secret_bytes().expect("secret");
        let device_keys = ChannelKeyPair::generate().expect("device keys");
        let mut handshake =
            build_pairing_initiator(&device_keys, &host_public_key, &secret).expect("handshake");
        let msg1 = handshake_write(&mut handshake, b"").expect("msg1");
        let mut stream = TcpStream::connect(&listen_addr).expect("connect remote server");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("read timeout");
        write_frame(&mut stream, &msg1).expect("write msg1");
        let msg2 = read_frame(&mut stream)
            .expect("read msg2")
            .expect("msg2 present");
        handshake_read(&mut handshake, &msg2).expect("read msg2");
        let handshake_hash = handshake_hash(&handshake).expect("handshake hash");
        let expected_code = derive_verification_code(&handshake_hash).expect("verification code");
        let mut channel = Channel::from_handshake(handshake).expect("channel");
        let hello = ClientFrame::Hello(Hello {
            protocol_min: MIN_PROTOCOL_VERSION,
            protocol_max: PROTOCOL_VERSION,
            client: ClientInfo {
                name: "ArcPi Test Client".to_owned(),
                version: "0.1.0".to_owned(),
                platform: "android".to_owned(),
            },
            device_name: "Pixel Test".to_owned(),
            features: Vec::new(),
        });
        let plaintext = serde_json::to_vec(&hello).expect("hello json");
        let ciphertext = channel.encrypt(&plaintext).expect("encrypt hello");
        write_frame(&mut stream, &ciphertext).expect("write hello");

        let pending_id = loop {
            let snapshot = runtime.snapshot();
            if let Some(request) = snapshot.pending_pairings.first() {
                assert_eq!(request.device_name, "Pixel Test");
                assert_eq!(request.verification_code, expected_code);
                break request.id.clone();
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        runtime
            .confirm_pairing(&pending_id, true)
            .expect("confirm pairing");

        let ciphertext = read_frame(&mut stream)
            .expect("read welcome")
            .expect("welcome frame");
        let plaintext = channel.decrypt(&ciphertext).expect("decrypt welcome");
        let frame: ServerFrame = serde_json::from_slice(&plaintext).expect("welcome json");
        match frame {
            ServerFrame::Welcome(welcome) => {
                assert_eq!(
                    welcome
                        .pairing
                        .as_ref()
                        .map(|pairing| pairing.verification_code.as_str()),
                    Some(expected_code.as_str())
                );
            }
            other => panic!("期望 welcome，收到 {other:?}"),
        }

        let devices = loop {
            if let Some(devices) = runtime.take_dirty_devices() {
                break devices;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].name, "Pixel Test");
        assert_eq!(runtime.snapshot().devices.len(), 1);

        let device_id = devices[0].id.clone();
        runtime
            .revoke_device(&device_id)
            .expect("revoke paired device");
        let after_revoke = runtime
            .take_dirty_devices()
            .expect("dirty devices after revoke");
        assert!(after_revoke.is_empty());
        assert!(runtime.snapshot().devices.is_empty());
        drop(stream);
        runtime.set_enabled(false, false).expect("disable remote");
    }
}
