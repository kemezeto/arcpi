//! 远程服务端到端测试：配对、已配对重连、RPC 往返与各类拒绝路径。

use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use arcpi_contract::{
    AgentEvent, AgentEventEnvelope, AppError, AppErrorCode, AppResult, SessionId,
};
use arcpi_remote::protocol::{
    ClientFrame, ClientInfo, Hello, RpcRequest, RpcResponse, ServerFrame, PROTOCOL_VERSION,
};
use arcpi_remote::{
    build_paired_initiator, build_pairing_initiator, decode_pairing_link, derive_verification_code,
    handshake_hash, handshake_read, handshake_write, read_frame, write_frame, AcceptAllPairing,
    Channel, ChannelKeyPair, DeviceChangeHook, DeviceRegistry, EventHub, HostHandler, PairedDevice,
    PairingPayload, PairingPolicy, PairingRegistry, RejectAllPairing, RemoteServer,
    RemoteServerConfig, Subscribe, DEFAULT_MAX_CONNECTIONS, MAX_FRAME_LEN,
};
use serde_json::{json, Value};
use snow::HandshakeState;

struct TestHost {
    calls: Arc<Mutex<Vec<String>>>,
}

impl HostHandler for TestHost {
    fn handle_request(&self, method: &str, params: Value) -> AppResult<Value> {
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(method.to_owned());
        }
        match method {
            "test.echo" => Ok(json!({ "echo": params })),
            other => Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                format!("未知方法：{other}"),
            )),
        }
    }
}

struct TestClient {
    stream: TcpStream,
    channel: Channel,
    next_id: u64,
}

impl TestClient {
    fn send_frame(&mut self, frame: &ClientFrame) -> AppResult<()> {
        let plaintext = serde_json::to_vec(frame)
            .map_err(|err| AppError::new(AppErrorCode::AdapterProtocolError, err.to_string()))?;
        let ciphertext = self.channel.encrypt(&plaintext)?;
        write_frame(&mut self.stream, &ciphertext)
    }

    fn read_frame(&mut self) -> AppResult<Option<ServerFrame>> {
        let Some(ciphertext) = read_frame(&mut self.stream)? else {
            return Ok(None);
        };
        let plaintext = self.channel.decrypt(&ciphertext)?;
        let frame = serde_json::from_slice::<ServerFrame>(&plaintext)
            .map_err(|err| AppError::new(AppErrorCode::AdapterProtocolError, err.to_string()))?;
        Ok(Some(frame))
    }

    fn request(&mut self, method: &str, params: Value) -> AppResult<RpcResponse> {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.send_frame(&ClientFrame::Request(RpcRequest {
            id,
            method: method.to_owned(),
            params,
        }))?;
        match self.read_frame()? {
            Some(ServerFrame::Response(response)) => {
                if response.id != id {
                    return Err(AppError::new(
                        AppErrorCode::AdapterProtocolError,
                        format!("响应 id 不匹配：{} != {id}", response.id),
                    ));
                }
                Ok(response)
            }
            Some(other) => Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                format!("期望响应帧，收到 {other:?}"),
            )),
            None => Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                "连接在响应前关闭",
            )),
        }
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time")
        .as_millis() as i64
}

fn hello(device_name: &str) -> Hello {
    Hello {
        protocol_min: 1,
        protocol_max: PROTOCOL_VERSION,
        client: ClientInfo {
            name: "ArcPi Android".to_owned(),
            version: "0.1.0".to_owned(),
            platform: "android".to_owned(),
        },
        device_name: device_name.to_owned(),
        features: Vec::new(),
    }
}

fn start_test_server(
    devices: DeviceRegistry,
    policy: Arc<dyn PairingPolicy>,
    calls: Arc<Mutex<Vec<String>>>,
) -> RemoteServer {
    start_test_server_with_hook(devices, policy, calls, None)
}

fn start_test_server_with_hook(
    devices: DeviceRegistry,
    policy: Arc<dyn PairingPolicy>,
    calls: Arc<Mutex<Vec<String>>>,
    device_change_hook: Option<DeviceChangeHook>,
) -> RemoteServer {
    start_test_server_custom(
        devices,
        policy,
        calls,
        device_change_hook,
        DEFAULT_MAX_CONNECTIONS,
    )
}

fn start_test_server_custom(
    devices: DeviceRegistry,
    policy: Arc<dyn PairingPolicy>,
    calls: Arc<Mutex<Vec<String>>>,
    device_change_hook: Option<DeviceChangeHook>,
    max_connections: usize,
) -> RemoteServer {
    RemoteServer::start(RemoteServerConfig {
        bind_addr: "127.0.0.1:0".parse().expect("bind addr"),
        host_keys: ChannelKeyPair::generate().expect("host keys"),
        host_name: "Test Host".to_owned(),
        host_version: "0.1.0".to_owned(),
        direct_addresses: Vec::new(),
        devices,
        pairing: PairingRegistry::new(),
        pairing_policy: policy,
        host_handler: Arc::new(TestHost { calls }),
        event_hub: Arc::new(EventHub::new()),
        device_change_hook,
        max_connections,
        handshake_timeout: Duration::from_secs(5),
        relay_url: None,
        relay_access_key: None,
    })
    .expect("start remote server")
}

fn connect_and_handshake(
    addr: SocketAddr,
    mut handshake: HandshakeState,
) -> AppResult<(TestClient, [u8; 32])> {
    let mut stream = TcpStream::connect(addr)
        .map_err(|err| AppError::new(AppErrorCode::AdapterProtocolError, err.to_string()))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|err| AppError::new(AppErrorCode::AdapterProtocolError, err.to_string()))?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|err| AppError::new(AppErrorCode::AdapterProtocolError, err.to_string()))?;

    let message = handshake_write(&mut handshake, &[])?;
    if message.len() > MAX_FRAME_LEN {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            "握手消息超过帧上限",
        ));
    }
    write_frame(&mut stream, &message)?;
    let response = read_frame(&mut stream)?.ok_or_else(|| {
        AppError::new(
            AppErrorCode::AdapterProtocolError,
            "服务端在握手阶段关闭连接",
        )
    })?;
    handshake_read(&mut handshake, &response)?;
    let hash = handshake_hash(&handshake)?;
    let channel = Channel::from_handshake(handshake)?;
    Ok((
        TestClient {
            stream,
            channel,
            next_id: 1,
        },
        hash,
    ))
}

fn start_pairing(
    addr: SocketAddr,
    payload: &PairingPayload,
    device_keys: &ChannelKeyPair,
    device_name: &str,
) -> AppResult<(TestClient, String, ServerFrame)> {
    let decoded = decode_pairing_link(&payload.to_link()?)?;
    let host_public_key = decoded.host_public_key_bytes()?;
    let secret = decoded.secret_bytes()?;
    let handshake = build_pairing_initiator(device_keys, &host_public_key, &secret)?;
    let (mut client, handshake_hash) = connect_and_handshake(addr, handshake)?;
    let verification_code = derive_verification_code(&handshake_hash)?;
    client.send_frame(&ClientFrame::Hello(hello(device_name)))?;
    let frame = client.read_frame()?.ok_or_else(|| {
        AppError::new(
            AppErrorCode::AdapterProtocolError,
            "配对连接在 welcome 前关闭",
        )
    })?;
    Ok((client, verification_code, frame))
}

fn connect_paired(
    addr: SocketAddr,
    payload: &PairingPayload,
    device_keys: &ChannelKeyPair,
    device_name: &str,
) -> AppResult<(TestClient, ServerFrame)> {
    let host_public_key = payload.host_public_key_bytes()?;
    let handshake = build_paired_initiator(device_keys, &host_public_key)?;
    let (mut client, _) = connect_and_handshake(addr, handshake)?;
    client.send_frame(&ClientFrame::Hello(hello(device_name)))?;
    let frame = client.read_frame()?.ok_or_else(|| {
        AppError::new(
            AppErrorCode::AdapterProtocolError,
            "已配对连接在 welcome 前关闭",
        )
    })?;
    Ok((client, frame))
}

fn pairing_payload(server: &RemoteServer, now_ms: i64) -> PairingPayload {
    let offer = server.issue_pairing_offer(now_ms).expect("pairing offer");
    PairingPayload::new(
        server.host_public_key(),
        server.host_name(),
        vec![server.local_addr().to_string()],
        &offer.secret,
        offer.expires_at_ms,
    )
    .expect("pairing payload")
}

#[test]
fn pairing_then_paired_reconnect_and_rpc_roundtrip() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let server = start_test_server(
        DeviceRegistry::new(),
        Arc::new(AcceptAllPairing),
        Arc::clone(&calls),
    );
    let addr = server.local_addr();
    let device_keys = ChannelKeyPair::generate().expect("device keys");
    let now = now_ms();
    let payload = pairing_payload(&server, now);

    let (mut pairing_client, verification_code, frame) =
        start_pairing(addr, &payload, &device_keys, "Pixel 9").expect("pairing succeeds");
    assert_eq!(verification_code.len(), 6);
    match frame {
        ServerFrame::Welcome(welcome) => {
            assert_eq!(welcome.protocol_version, PROTOCOL_VERSION);
            assert_eq!(welcome.host.name, "Test Host");
            assert_eq!(
                welcome
                    .pairing
                    .as_ref()
                    .map(|pairing| pairing.verification_code.as_str()),
                Some(verification_code.as_str())
            );
            assert_eq!(welcome.direct_addresses, vec![addr.to_string()]);
        }
        other => panic!("期望 welcome，收到 {other:?}"),
    }
    let ping = pairing_client
        .request("host.ping", Value::Null)
        .expect("ping");
    assert!(ping.ok);
    assert_eq!(ping.result, Some(json!({ "pong": true })));
    drop(pairing_client);

    let devices = server.paired_devices();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].name, "Pixel 9");
    assert!(server.active_pairing_offer(now).is_none());

    let (mut client, frame) =
        connect_paired(addr, &payload, &device_keys, "Pixel 9").expect("paired reconnect");
    match frame {
        ServerFrame::Welcome(welcome) => {
            assert_eq!(welcome.protocol_version, PROTOCOL_VERSION);
            assert!(welcome.pairing.is_none());
        }
        other => panic!("期望 welcome，收到 {other:?}"),
    }

    client
        .send_frame(&ClientFrame::Ping { seq: 9 })
        .expect("send ping");
    match client.read_frame().expect("pong frame") {
        Some(ServerFrame::Pong { seq }) => assert_eq!(seq, 9),
        other => panic!("期望 pong，收到 {other:?}"),
    }

    let echo = client
        .request("test.echo", json!({ "hello": "world" }))
        .expect("echo");
    assert!(echo.ok);
    assert_eq!(echo.result, Some(json!({ "echo": { "hello": "world" } })));

    let info = client.request("host.info", Value::Null).expect("info");
    assert!(info.ok);
    assert_eq!(
        info.result
            .as_ref()
            .and_then(|value| value["name"].as_str()),
        Some("Test Host")
    );
    assert_eq!(
        info.result
            .as_ref()
            .and_then(|value| value["protocol_version"].as_u64()),
        Some(u64::from(PROTOCOL_VERSION))
    );

    let unknown = client
        .request("no.such.method", Value::Null)
        .expect("unknown method response");
    assert!(!unknown.ok);
    assert_eq!(
        unknown.error.as_ref().map(|error| error.code.as_str()),
        Some("AdapterProtocolError")
    );
    assert_eq!(
        *calls.lock().expect("calls lock"),
        vec!["test.echo".to_owned(), "no.such.method".to_owned()]
    );
}

#[test]
fn unknown_device_without_active_pairing_is_closed() {
    let server = start_test_server(
        DeviceRegistry::new(),
        Arc::new(AcceptAllPairing),
        Arc::new(Mutex::new(Vec::new())),
    );
    let device_keys = ChannelKeyPair::generate().expect("device keys");
    let handshake =
        build_paired_initiator(&device_keys, server.host_public_key()).expect("paired initiator");
    let result = connect_and_handshake(server.local_addr(), handshake);
    assert!(result.is_err(), "未配对设备不得完成握手");
    assert!(server.paired_devices().is_empty());
}

#[test]
fn pairing_rejected_by_owner_closes_without_registering_device() {
    let server = start_test_server(
        DeviceRegistry::new(),
        Arc::new(RejectAllPairing),
        Arc::new(Mutex::new(Vec::new())),
    );
    let addr = server.local_addr();
    let device_keys = ChannelKeyPair::generate().expect("device keys");
    let now = now_ms();
    let payload = pairing_payload(&server, now);
    let host_public_key = payload.host_public_key_bytes().expect("host key");
    let secret = payload.secret_bytes().expect("secret");
    let handshake =
        build_pairing_initiator(&device_keys, &host_public_key, &secret).expect("pairing init");

    let (mut client, _) =
        connect_and_handshake(addr, handshake).expect("handshake completes before owner decision");
    client
        .send_frame(&ClientFrame::Hello(hello("Pixel 9")))
        .expect("send hello");
    match client.read_frame().expect("read closing") {
        Some(ServerFrame::Closing(closing)) => assert_eq!(closing.reason, "pairing_rejected"),
        other => panic!("期望 closing，收到 {other:?}"),
    }
    assert!(server.paired_devices().is_empty());
    assert!(server.active_pairing_offer(now).is_some());
}

#[test]
fn unsupported_protocol_version_closes_with_reason() {
    let device_keys = ChannelKeyPair::generate().expect("device keys");
    let mut devices = DeviceRegistry::new();
    devices
        .register(device_keys.public_key(), "Known Device", now_ms())
        .expect("register known device");
    let server = start_test_server(
        devices,
        Arc::new(RejectAllPairing),
        Arc::new(Mutex::new(Vec::new())),
    );
    let host_public_key = server.host_public_key().to_vec();
    let handshake = build_paired_initiator(&device_keys, &host_public_key).expect("paired init");
    let (mut client, _) = connect_and_handshake(server.local_addr(), handshake).expect("handshake");
    let mut future_hello = hello("Known Device");
    future_hello.protocol_min = 2;
    future_hello.protocol_max = 3;
    client
        .send_frame(&ClientFrame::Hello(future_hello))
        .expect("send future hello");
    match client.read_frame().expect("read closing") {
        Some(ServerFrame::Closing(closing)) => {
            assert_eq!(closing.reason, "unsupported_protocol");
        }
        other => panic!("期望 closing，收到 {other:?}"),
    }
}

fn event_envelope(session_id: &SessionId, text: &str) -> AgentEventEnvelope {
    AgentEventEnvelope {
        session_id: session_id.clone(),
        received_at_ms: 1,
        event: AgentEvent::MessageDelta {
            text: text.to_owned(),
        },
    }
}

fn connect_event_device(
    server: &RemoteServer,
    device_keys: &ChannelKeyPair,
    host_public_key: &[u8],
) -> TestClient {
    let handshake = build_paired_initiator(device_keys, host_public_key).expect("paired init");
    let (mut client, _) =
        connect_and_handshake(server.local_addr(), handshake).expect("event handshake");
    client
        .send_frame(&ClientFrame::Hello(hello("Event Device")))
        .expect("send hello");
    match client.read_frame().expect("read welcome") {
        Some(ServerFrame::Welcome(_)) => client,
        other => panic!("期望 welcome，收到 {other:?}"),
    }
}

#[test]
fn subscribed_client_receives_replayed_live_and_filtered_events() {
    let device_keys = ChannelKeyPair::generate().expect("device keys");
    let mut devices = DeviceRegistry::new();
    devices
        .register(device_keys.public_key(), "Event Device", now_ms())
        .expect("register device");
    let server = start_test_server(
        devices,
        Arc::new(RejectAllPairing),
        Arc::new(Mutex::new(Vec::new())),
    );
    let host_public_key = server.host_public_key().to_vec();
    let mut client = connect_event_device(&server, &device_keys, &host_public_key);

    let session_a = SessionId::new_v7();
    let session_b = SessionId::new_v7();
    server
        .event_hub()
        .publish(event_envelope(&session_a, "before subscribe"));
    client
        .send_frame(&ClientFrame::Subscribe(Subscribe {
            since_seq: None,
            session_ids: None,
        }))
        .expect("subscribe");
    match client.read_frame().expect("replayed event") {
        Some(ServerFrame::Event(frame)) => {
            assert_eq!(frame.seq, 1);
            assert_eq!(frame.envelope.session_id, session_a);
            assert!(matches!(
                frame.envelope.event,
                AgentEvent::MessageDelta { ref text } if text == "before subscribe"
            ));
        }
        other => panic!("期望重放 event，收到 {other:?}"),
    }
    server
        .event_hub()
        .publish(event_envelope(&session_a, "live"));
    match client.read_frame().expect("live event") {
        Some(ServerFrame::Event(frame)) => {
            assert_eq!(frame.seq, 2);
            assert_eq!(frame.envelope.session_id, session_a);
        }
        other => panic!("期望实时 event，收到 {other:?}"),
    }

    let mut filtered_client = connect_event_device(&server, &device_keys, &host_public_key);
    filtered_client
        .send_frame(&ClientFrame::Subscribe(Subscribe {
            since_seq: Some(1),
            session_ids: Some(vec![session_b.clone()]),
        }))
        .expect("filtered subscribe");
    server
        .event_hub()
        .publish(event_envelope(&session_a, "filtered out"));
    server
        .event_hub()
        .publish(event_envelope(&session_b, "wanted"));
    match filtered_client.read_frame().expect("filtered event") {
        Some(ServerFrame::Event(frame)) => {
            assert_eq!(frame.seq, 4);
            assert_eq!(frame.envelope.session_id, session_b);
        }
        other => panic!("期望过滤后的 event，收到 {other:?}"),
    }
}

#[test]
fn pairing_and_revoke_notify_device_change_hook() {
    let snapshots: Arc<Mutex<Vec<Vec<PairedDevice>>>> = Arc::new(Mutex::new(Vec::new()));
    let captured = Arc::clone(&snapshots);
    let hook: DeviceChangeHook = Arc::new(move |devices: Vec<PairedDevice>| {
        if let Ok(mut guard) = captured.lock() {
            guard.push(devices);
        }
    });
    let server = start_test_server_with_hook(
        DeviceRegistry::new(),
        Arc::new(AcceptAllPairing),
        Arc::new(Mutex::new(Vec::new())),
        Some(hook),
    );
    let device_keys = ChannelKeyPair::generate().expect("device keys");
    let payload = pairing_payload(&server, now_ms());
    let (pairing_client, _code, frame) =
        start_pairing(server.local_addr(), &payload, &device_keys, "Pixel 9").expect("pairing");
    assert!(matches!(frame, ServerFrame::Welcome(_)));
    drop(pairing_client);

    let devices = server.paired_devices();
    assert_eq!(devices.len(), 1);
    let first_snapshot = snapshots.lock().expect("snapshots").last().cloned();
    assert_eq!(first_snapshot.as_ref().map(Vec::len), Some(1));
    assert_eq!(
        first_snapshot.as_ref().map(|list| list[0].name.as_str()),
        Some("Pixel 9")
    );
    assert!(server.revoke_device(&devices[0].id));
    let second_snapshot = snapshots.lock().expect("snapshots").last().cloned();
    assert_eq!(second_snapshot.as_ref().map(Vec::len), Some(0));
}

#[test]
fn revoking_device_closes_existing_connection() {
    let device_keys = ChannelKeyPair::generate().expect("device keys");
    let mut devices = DeviceRegistry::new();
    let device = devices
        .register(device_keys.public_key(), "Known Device", now_ms())
        .expect("register device");
    let server = start_test_server(
        devices,
        Arc::new(RejectAllPairing),
        Arc::new(Mutex::new(Vec::new())),
    );
    let host_public_key = server.host_public_key().to_vec();
    let handshake = build_paired_initiator(&device_keys, &host_public_key).expect("paired init");
    let (mut client, _) = connect_and_handshake(server.local_addr(), handshake).expect("handshake");
    client
        .send_frame(&ClientFrame::Hello(hello("Known Device")))
        .expect("send hello");
    assert!(matches!(
        client.read_frame().expect("welcome"),
        Some(ServerFrame::Welcome(_))
    ));
    let ping = client.request("host.ping", Value::Null).expect("ping");
    assert!(ping.ok);

    assert!(server.revoke_device(&device.id));
    std::thread::sleep(Duration::from_millis(50));
    assert!(client.request("host.ping", Value::Null).is_err());
    assert!(server.paired_devices().is_empty());
}

#[test]
fn dropping_server_closes_active_connection() {
    let device_keys = ChannelKeyPair::generate().expect("device keys");
    let mut devices = DeviceRegistry::new();
    devices
        .register(device_keys.public_key(), "Known Device", now_ms())
        .expect("register device");
    let server = start_test_server(
        devices,
        Arc::new(RejectAllPairing),
        Arc::new(Mutex::new(Vec::new())),
    );
    let host_public_key = server.host_public_key().to_vec();
    let handshake = build_paired_initiator(&device_keys, &host_public_key).expect("paired init");
    let (mut client, _) = connect_and_handshake(server.local_addr(), handshake).expect("handshake");
    client
        .send_frame(&ClientFrame::Hello(hello("Known Device")))
        .expect("send hello");
    assert!(matches!(
        client.read_frame().expect("welcome"),
        Some(ServerFrame::Welcome(_))
    ));

    drop(server);
    std::thread::sleep(Duration::from_millis(50));
    assert!(matches!(client.read_frame(), Ok(None) | Err(_)));
}

#[test]
fn connection_limit_rejects_extra_clients() {
    let device_keys = ChannelKeyPair::generate().expect("device keys");
    let mut devices = DeviceRegistry::new();
    devices
        .register(device_keys.public_key(), "Known Device", now_ms())
        .expect("register device");
    let server = start_test_server_custom(
        devices,
        Arc::new(RejectAllPairing),
        Arc::new(Mutex::new(Vec::new())),
        None,
        1,
    );
    let host_public_key = server.host_public_key().to_vec();
    let first_handshake =
        build_paired_initiator(&device_keys, &host_public_key).expect("first init");
    let (mut first, _) =
        connect_and_handshake(server.local_addr(), first_handshake).expect("first handshake");
    first
        .send_frame(&ClientFrame::Hello(hello("Known Device")))
        .expect("first hello");
    assert!(matches!(
        first.read_frame().expect("first welcome"),
        Some(ServerFrame::Welcome(_))
    ));

    let second_handshake =
        build_paired_initiator(&device_keys, &host_public_key).expect("second init");
    let second = connect_and_handshake(server.local_addr(), second_handshake);
    assert!(second.is_err(), "超过 max_connections 的连接必须被拒绝");
    let ping = first.request("host.ping", Value::Null).expect("first ping");
    assert!(ping.ok);
}

fn ws_client_send_masked(stream: &mut TcpStream, payload: &[u8]) {
    use std::io::Write as _;
    let mask = [0x37u8, 0xFA, 0x21, 0x3D];
    let mut frame = Vec::with_capacity(14 + payload.len());
    frame.push(0x82);
    if payload.len() <= 125 {
        frame.push(0x80 | payload.len() as u8);
    } else {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    }
    frame.extend_from_slice(&mask);
    for (i, b) in payload.iter().enumerate() {
        frame.push(b ^ mask[i & 3]);
    }
    stream.write_all(&frame).expect("ws write");
    stream.flush().expect("ws flush");
}

fn ws_client_read(stream: &mut TcpStream) -> Vec<u8> {
    match arcpi_remote::ws::read_transport_frame(stream, arcpi_remote::ws::TransportMode::WebSocket)
        .expect("ws read")
    {
        arcpi_remote::ws::TransportRead::Data(bytes) => bytes,
        other => panic!("expected ws data frame, got {other:?}"),
    }
}

fn ws_connect_and_handshake(
    addr: SocketAddr,
    mut handshake: HandshakeState,
) -> (TcpStream, Channel, [u8; 32]) {
    use std::io::Write as _;
    let mut stream = TcpStream::connect(addr).expect("ws tcp connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("read timeout");
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .expect("write timeout");
    let req = format!(
        "GET /ws HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).expect("send ws upgrade");
    stream.flush().expect("flush ws upgrade");
    let mut resp = Vec::new();
    let mut b = [0u8; 1];
    loop {
        use std::io::Read as _;
        let n = stream.read(&mut b).expect("read ws upgrade resp");
        assert!(n > 0, "unexpected eof on ws upgrade");
        resp.push(b[0]);
        if resp.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let resp_str = String::from_utf8(resp).expect("utf8 resp");
    assert!(resp_str.starts_with("HTTP/1.1 101"), "{resp_str}");
    assert!(
        resp_str.contains("s3pPLMBiTxaQ9kYGzzhZRbK+xOo="),
        "{resp_str}"
    );
    let msg1 = handshake_write(&mut handshake, &[]).expect("ws msg1");
    ws_client_send_masked(&mut stream, &msg1);
    let msg2 = ws_client_read(&mut stream);
    handshake_read(&mut handshake, &msg2).expect("ws msg2");
    let hash = handshake_hash(&handshake).expect("ws hash");
    let channel = Channel::from_handshake(handshake).expect("ws channel");
    (stream, channel, hash)
}

#[test]
fn http_serves_embedded_web_client_and_ws_pairs_then_reconnects() {
    use std::io::{Read as _, Write as _};
    let server = start_test_server(
        DeviceRegistry::new(),
        Arc::new(AcceptAllPairing),
        Arc::new(Mutex::new(Vec::new())),
    );
    let addr = server.local_addr();

    // 1. GET / 返回 200 HTML 内嵌移动工作台
    let mut http = TcpStream::connect(addr).expect("http connect");
    http.set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    http.write_all(b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .expect("http req");
    let mut body = String::new();
    http.read_to_string(&mut body).expect("http resp");
    assert!(body.starts_with("HTTP/1.1 200 OK"), "{body}");
    assert!(body.contains("ArcPi Remote"));
    assert!(body.contains("Noise_IKpsk1_25519_AESGCM_SHA256"));
    assert!(body.contains("manifest+json"));
    assert!(body.contains("renderMarkdown"));
    assert!(body.contains("sessions.set_model"));
    assert!(body.contains("sessions.set_permission_mode"));
    assert!(body.contains("visibilitychange"));
    assert!(body.contains("buildCandidateRoutes"));
    assert!(body.contains("directAddresses"));

    // 2. /ws 配对（Noise_IKpsk1）→ Hello/Welcome → host.ping
    let payload = pairing_payload(&server, now_ms());
    let host_pub = payload.host_public_key_bytes().expect("host pub");
    let secret = payload.secret_bytes().expect("secret");
    let dev_keys = ChannelKeyPair::generate().expect("dev keys");
    let init_pair = build_pairing_initiator(&dev_keys, &host_pub, &secret).expect("pair init");
    let (mut ws_pair, mut pair_ch, _) = ws_connect_and_handshake(addr, init_pair);
    let hello_ct = pair_ch
        .encrypt(&serde_json::to_vec(&ClientFrame::Hello(hello("Web Browser"))).expect("ser"))
        .expect("enc");
    ws_client_send_masked(&mut ws_pair, &hello_ct);
    let welcome: ServerFrame =
        serde_json::from_slice(&pair_ch.decrypt(&ws_client_read(&mut ws_pair)).expect("dec"))
            .expect("de welcome");
    assert!(matches!(welcome, ServerFrame::Welcome(_)));
    let ping_ct = pair_ch
        .encrypt(
            &serde_json::to_vec(&ClientFrame::Request(RpcRequest {
                id: 7,
                method: "host.ping".to_owned(),
                params: Value::Null,
            }))
            .expect("ser ping"),
        )
        .expect("enc ping");
    ws_client_send_masked(&mut ws_pair, &ping_ct);
    let pong: ServerFrame =
        serde_json::from_slice(&pair_ch.decrypt(&ws_client_read(&mut ws_pair)).expect("dec"))
            .expect("de pong");
    assert!(matches!(pong, ServerFrame::Response(r) if r.id == 7 && r.ok));
    drop(ws_pair);

    // 3. 断开后用已配对密钥经 /ws（Noise_IK）重连
    let init_paired = build_paired_initiator(&dev_keys, &host_pub).expect("paired init");
    let (mut ws_paired, mut paired_ch, _) = ws_connect_and_handshake(addr, init_paired);
    let hello_ct = paired_ch
        .encrypt(&serde_json::to_vec(&ClientFrame::Hello(hello("Web Browser"))).expect("ser"))
        .expect("enc");
    ws_client_send_masked(&mut ws_paired, &hello_ct);
    let welcome: ServerFrame = serde_json::from_slice(
        &paired_ch
            .decrypt(&ws_client_read(&mut ws_paired))
            .expect("dec"),
    )
    .expect("de welcome");
    assert!(matches!(welcome, ServerFrame::Welcome(_)));
}

#[test]
fn relay_forwards_noise_pairing_and_reconnect_blindly() {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
    let access_key = "relay-secret-xyz";
    let relay = arcpi_remote::RelayServer::start(arcpi_remote::RelayServerConfig {
        bind_addr: "127.0.0.1:0".parse().expect("relay bind"),
        access_key: Some(access_key.to_owned()),
    })
    .expect("start relay");
    let relay_url = format!("http://{}", relay.local_addr());

    let server = RemoteServer::start(RemoteServerConfig {
        bind_addr: "127.0.0.1:0".parse().expect("host bind"),
        host_keys: ChannelKeyPair::generate().expect("host keys"),
        host_name: "Relay Host".to_owned(),
        host_version: "0.1.0".to_owned(),
        direct_addresses: Vec::new(),
        devices: DeviceRegistry::new(),
        pairing: PairingRegistry::new(),
        pairing_policy: Arc::new(AcceptAllPairing),
        host_handler: Arc::new(TestHost {
            calls: Arc::new(Mutex::new(Vec::new())),
        }),
        event_hub: Arc::new(EventHub::new()),
        device_change_hook: None,
        max_connections: DEFAULT_MAX_CONNECTIONS,
        handshake_timeout: Duration::from_secs(5),
        relay_url: Some(relay_url.clone()),
        relay_access_key: Some(access_key.to_owned()),
    })
    .expect("start host with relay");

    // 等待宿主注册至中继
    let mut online = false;
    for _ in 0..40 {
        if server.relay_status().connected && relay.online_hosts() == 1 {
            online = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(online, "host should connect to relay");
    let health = arcpi_remote::check_relay_health(&relay_url, Some(access_key)).expect("health");
    assert!(health.contains('1'), "{health}");

    let host_id = URL_SAFE_NO_PAD.encode(server.host_public_key());
    let payload = pairing_payload(&server, now_ms());
    let host_pub = payload.host_public_key_bytes().expect("host pub");
    let secret = payload.secret_bytes().expect("secret");
    let dev_keys = ChannelKeyPair::generate().expect("dev keys");

    // 经中继 WS 配对（Noise_IKpsk1）
    let mut client = arcpi_remote::ws::connect_client_ws(
        &relay.local_addr().to_string(),
        &format!("/ws?host={host_id}"),
        Some(access_key),
        Duration::from_secs(5),
    )
    .expect("client connect relay");
    let mut pair_hs = build_pairing_initiator(&dev_keys, &host_pub, &secret).expect("pair init");
    ws_client_send_masked(
        &mut client,
        &handshake_write(&mut pair_hs, &[]).expect("msg1"),
    );
    handshake_read(&mut pair_hs, &ws_client_read(&mut client)).expect("msg2");
    let mut ch = Channel::from_handshake(pair_hs).expect("ch");
    ws_client_send_masked(
        &mut client,
        &ch.encrypt(&serde_json::to_vec(&ClientFrame::Hello(hello("Relay Web"))).expect("ser"))
            .expect("enc"),
    );
    let welcome: ServerFrame =
        serde_json::from_slice(&ch.decrypt(&ws_client_read(&mut client)).expect("dec"))
            .expect("welcome");
    assert!(matches!(welcome, ServerFrame::Welcome(_)));
    ws_client_send_masked(
        &mut client,
        &ch.encrypt(
            &serde_json::to_vec(&ClientFrame::Request(RpcRequest {
                id: 99,
                method: "host.ping".to_owned(),
                params: Value::Null,
            }))
            .expect("ser ping"),
        )
        .expect("enc ping"),
    );
    let pong: ServerFrame =
        serde_json::from_slice(&ch.decrypt(&ws_client_read(&mut client)).expect("dec"))
            .expect("pong");
    assert!(matches!(pong, ServerFrame::Response(r) if r.id == 99 && r.ok));

    let activities = server.device_activity();
    assert!(
        activities
            .iter()
            .any(|a| a.online && a.transport.as_deref() == Some("Relay")),
        "expected Relay activity: {activities:?}"
    );
}

#[test]
fn ac_host_info_and_welcome_negotiate_supported_capabilities() {
    let host_keys = ChannelKeyPair::generate().expect("host keys");
    let dev_keys = ChannelKeyPair::generate().expect("dev keys");
    let mut devices = DeviceRegistry::new();
    devices
        .register(dev_keys.public_key(), "Cap Test", 1)
        .expect("register");
    let server = RemoteServer::start(RemoteServerConfig {
        bind_addr: "127.0.0.1:0".parse().expect("addr"),
        host_keys: host_keys.clone(),
        host_name: "Cap Host".to_owned(),
        host_version: "0.1.0".to_owned(),
        direct_addresses: Vec::new(),
        devices,
        pairing: PairingRegistry::new(),
        pairing_policy: Arc::new(RejectAllPairing),
        host_handler: Arc::new(TestHost {
            calls: Arc::new(Mutex::new(Vec::new())),
        }),
        event_hub: Arc::new(EventHub::new()),
        device_change_hook: None,
        max_connections: 4,
        handshake_timeout: Duration::from_secs(5),
        relay_url: None,
        relay_access_key: None,
    })
    .expect("start server");

    let handshake = build_paired_initiator(&dev_keys, host_keys.public_key()).expect("initiator");
    let (mut client, _) =
        connect_and_handshake(server.local_addr(), handshake).expect("connect paired");
    let mut h = hello("Cap Client");
    h.features = vec![
        "profiles_list".to_owned(),
        "unknown_future_feat".to_owned(),
        "since_seq".to_owned(),
    ];
    client
        .send_frame(&ClientFrame::Hello(h))
        .expect("send hello");
    let welcome = match client.read_frame().expect("welcome frame") {
        Some(ServerFrame::Welcome(w)) => w,
        other => panic!("期望 welcome，收到 {other:?}"),
    };
    assert_eq!(welcome.features, vec!["since_seq", "profiles_list"]);

    let info = client.request("host.info", Value::Null).expect("host.info");
    assert!(info.ok);
    let result = info.result.expect("host.info result");
    assert_eq!(result["hostname"], "Cap Host");
    assert_eq!(result["app_version"], "0.1.0");
    assert_eq!(result["capabilities"]["since_seq"], true);
    assert_eq!(result["capabilities"]["files_ro"], true);
    assert_eq!(result["capabilities"]["profiles_list"], true);
    assert_eq!(result["capabilities"]["data_lane"], false);
}
