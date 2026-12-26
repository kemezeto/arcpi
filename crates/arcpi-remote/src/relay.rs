//! 无账号自托管加密中继（`arcpi-relay`）：仅盲转发 Noise 密文帧，零明文可见。
//!
//! 路由：
//! - `GET /`：托管同一份内嵌 Web 移动工作台
//! - `GET /health`：健康检查 `{"ok":true,"hosts":N,"version":"..."}`
//! - `GET /host?id=<host_pub_b64u>`：桌面宿主出站注册 WebSocket 隧道
//! - `GET /ws?host=<host_pub_b64u>`：Web / Android 客户端接入，按 `conn_id` 双向盲转发
//!
//! 多路复用二进制信封（Host ↔ Relay）：
//! - `0x01 + u32_be(conn_id)`：客户端接入（Relay → Host）
//! - `0x02 + u32_be(conn_id) + ciphertext`：双向 Noise 密文帧
//! - `0x03 + u32_be(conn_id)`：客户端断开（双向）
//! - `0x04`：心跳保活

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use arcpi_contract::AppResult;
use serde_json::json;

use crate::frame::MAX_FRAME_LEN;
use crate::protocol_error;
use crate::ws::{
    accept_websocket, connect_client_ws, query_param, read_http_request, read_transport_frame,
    serve_http_error, serve_http_json, serve_http_web_client, write_transport_frame,
    write_ws_masked_frame, write_ws_pong, TransportMode, TransportRead,
};

pub const FRAME_CLIENT_OPEN: u8 = 0x01;
pub const FRAME_DATA: u8 = 0x02;
pub const FRAME_CLIENT_CLOSE: u8 = 0x03;
pub const FRAME_HEARTBEAT: u8 = 0x04;

/// 规范化后的自托管中继地址。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedRelayUrl {
    /// HTTP 源地址（如 `http://relay.example.com:4568`）。
    pub origin: String,
    /// `host:port`（用于 TCP 连接）。
    pub host_port: String,
    pub is_tls: bool,
    pub access_key: Option<String>,
}

/// 解析用户输入的中继地址（支持 `http://`、`ws://` 及 `?key=`/`#key=`）。
pub fn parse_relay_url(raw: &str) -> AppResult<ParsedRelayUrl> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(protocol_error("中继地址不能为空"));
    }
    let (without_hash, hash_part) = match trimmed.split_once('#') {
        Some((a, b)) => (a, Some(b)),
        None => (trimmed, None),
    };
    let (without_query, query_part) = match without_hash.split_once('?') {
        Some((a, b)) => (a, Some(b)),
        None => (without_hash, None),
    };
    let (is_tls, rest) = if let Some(r) = without_query.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = without_query.strip_prefix("wss://") {
        (true, r)
    } else if let Some(r) = without_query.strip_prefix("http://") {
        (false, r)
    } else if let Some(r) = without_query.strip_prefix("ws://") {
        (false, r)
    } else {
        (false, without_query)
    };
    let host_part = rest.split('/').next().unwrap_or("").trim();
    if host_part.is_empty() {
        return Err(protocol_error("中继地址缺少主机名"));
    }
    let default_port = if is_tls { 443 } else { 80 };
    let host_port = if host_part.contains(':') {
        host_part.to_owned()
    } else {
        format!("{host_part}:{default_port}")
    };
    let scheme = if is_tls { "https" } else { "http" };
    let origin = format!("{scheme}://{host_part}");
    let access_key = query_part
        .and_then(|q| query_param(q, "key"))
        .or_else(|| hash_part.and_then(|h| query_param(h, "key")));
    Ok(ParsedRelayUrl {
        origin,
        host_port,
        is_tls,
        access_key,
    })
}

/// 探测中继 `/health` 状态（仅明文 `http://` / `ws://`；TLS 需由反代终结）。
pub fn check_relay_health(url: &str, access_key: Option<&str>) -> AppResult<String> {
    let parsed = parse_relay_url(url)?;
    if parsed.is_tls {
        return Err(protocol_error(
            "当前内置探测仅支持 http:// / ws://，HTTPS 中继请在反代内网地址测试",
        ));
    }
    let addr = parsed
        .host_port
        .to_socket_addrs()
        .map_err(|err| protocol_error(format!("解析中继地址失败：{err}")))?
        .next()
        .ok_or_else(|| protocol_error("中继地址无可用 IP"))?;
    let timeout = Duration::from_secs(4);
    let mut stream = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|err| protocol_error(format!("无法连接中继：{err}")))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let effective_key = access_key
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(parsed.access_key.as_deref());
    let mut req = format!(
        "GET /health HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n",
        parsed.host_port
    );
    if let Some(key) = effective_key {
        req.push_str(&format!("X-ArcPi-Relay-Key: {key}\r\n"));
    }
    req.push_str("\r\n");
    stream
        .write_all(req.as_bytes())
        .and_then(|()| stream.flush())
        .map_err(|err| protocol_error(format!("发送健康检查请求失败：{err}")))?;
    let mut buf = String::new();
    let _ = stream.read_to_string(&mut buf);
    let status = buf.lines().next().unwrap_or("");
    if !status.contains(" 200 ") {
        return Err(protocol_error(format!("中继健康检查返回异常：{status}")));
    }
    let body = buf.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
    let val: serde_json::Value =
        serde_json::from_str(body).map_err(|_| protocol_error("中继健康检查返回了无效 JSON"))?;
    let hosts = val.get("hosts").and_then(|v| v.as_u64()).unwrap_or(0);
    Ok(format!("中继正常 · 当前在线主机 {hosts}"))
}

/// 编码多路复用信封帧。
pub fn encode_mux_frame(kind: u8, conn_id: u32, payload: &[u8]) -> Vec<u8> {
    if kind == FRAME_HEARTBEAT {
        return vec![FRAME_HEARTBEAT];
    }
    let mut out = Vec::with_capacity(5 + payload.len());
    out.push(kind);
    out.extend_from_slice(&conn_id.to_be_bytes());
    out.extend_from_slice(payload);
    out
}

/// 解码多路复用信封帧。
pub fn decode_mux_frame(raw: &[u8]) -> Option<(u8, u32, &[u8])> {
    let &kind = raw.first()?;
    if kind == FRAME_HEARTBEAT {
        return Some((FRAME_HEARTBEAT, 0, &[]));
    }
    if raw.len() < 5 {
        return None;
    }
    let conn_id = u32::from_be_bytes([raw[1], raw[2], raw[3], raw[4]]);
    Some((kind, conn_id, &raw[5..]))
}

/// 桌面宿主侧中继连接状态。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelayStatus {
    pub connected: bool,
    pub error: Option<String>,
}

/// 独立的自托管中继服务配置。
pub struct RelayServerConfig {
    pub bind_addr: SocketAddr,
    pub access_key: Option<String>,
}

struct HostTunnel {
    writer: Mutex<TcpStream>,
    clients: Mutex<HashMap<u32, Arc<Mutex<TcpStream>>>>,
}

impl HostTunnel {
    fn send_mux(&self, frame: &[u8]) -> AppResult<()> {
        let mut w = self
            .writer
            .lock()
            .map_err(|_| protocol_error("宿主隧道写锁损坏"))?;
        write_transport_frame(&mut *w, TransportMode::WebSocket, frame)
    }

    fn close_all_clients(&self) {
        if let Ok(mut map) = self.clients.lock() {
            for (_, stream) in map.drain() {
                if let Ok(s) = stream.lock() {
                    let _ = s.shutdown(std::net::Shutdown::Both);
                }
            }
        }
    }
}

struct RelayState {
    access_key: Option<String>,
    hosts: Mutex<HashMap<String, Arc<HostTunnel>>>,
    next_conn_id: AtomicU32,
}

impl RelayState {
    fn check_auth(&self, provided: Option<&str>) -> bool {
        match self.access_key.as_deref().filter(|k| !k.is_empty()) {
            None => true,
            Some(expected) => provided == Some(expected),
        }
    }
}

/// 无账号加密中继服务器句柄；`Drop` 时停止接受新连接。
pub struct RelayServer {
    local_addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
    accept_thread: Option<JoinHandle<()>>,
    state: Arc<RelayState>,
}

impl RelayServer {
    pub fn start(config: RelayServerConfig) -> AppResult<Self> {
        let listener = TcpListener::bind(config.bind_addr)
            .map_err(|err| protocol_error(format!("中继服务监听失败：{err}")))?;
        let local_addr = listener
            .local_addr()
            .map_err(|err| protocol_error(format!("读取中继监听地址失败：{err}")))?;
        let state = Arc::new(RelayState {
            access_key: config
                .access_key
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            hosts: Mutex::new(HashMap::new()),
            next_conn_id: AtomicU32::new(1),
        });
        let shutdown = Arc::new(AtomicBool::new(false));
        let accept_shutdown = Arc::clone(&shutdown);
        let accept_state = Arc::clone(&state);
        let accept_thread = thread::Builder::new()
            .name("arcpi-relay-accept".to_owned())
            .spawn(move || {
                for incoming in listener.incoming() {
                    if accept_shutdown.load(Ordering::SeqCst) {
                        break;
                    }
                    if let Ok(stream) = incoming {
                        let st = Arc::clone(&accept_state);
                        let _ = thread::Builder::new()
                            .name("arcpi-relay-conn".to_owned())
                            .spawn(move || {
                                let _ = handle_relay_conn(stream, st);
                            });
                    }
                }
            })
            .map_err(|err| protocol_error(format!("启动中继接受线程失败：{err}")))?;
        Ok(Self {
            local_addr,
            shutdown,
            accept_thread: Some(accept_thread),
            state,
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub fn online_hosts(&self) -> usize {
        self.state.hosts.lock().map(|h| h.len()).unwrap_or(0)
    }
}

impl Drop for RelayServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        let wake_ip = match self.local_addr {
            SocketAddr::V4(v4) if v4.ip().is_unspecified() => {
                SocketAddr::from(([127, 0, 0, 1], v4.port()))
            }
            other => other,
        };
        let _ = TcpStream::connect_timeout(&wake_ip, Duration::from_millis(150));
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
    }
}

fn handle_relay_conn(mut stream: TcpStream, state: Arc<RelayState>) -> AppResult<()> {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(120)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let Some(req) = read_http_request(&mut stream)? else {
        return Ok(());
    };
    match req.path.as_str() {
        "/" | "/index.html" if req.method == "GET" || req.method == "HEAD" => {
            serve_http_web_client(&mut stream, req.method == "HEAD")
        }
        "/health" if req.method == "GET" => {
            let hosts = state.hosts.lock().map(|h| h.len()).unwrap_or(0);
            let body = json!({
                "ok": true,
                "hosts": hosts,
                "version": env!("CARGO_PKG_VERSION"),
            })
            .to_string();
            serve_http_json(&mut stream, 200, "OK", &body)
        }
        "/host" if req.method == "GET" && req.is_websocket_upgrade => {
            if !state.check_auth(req.relay_key.as_deref()) {
                return serve_http_error(&mut stream, 403, "Forbidden");
            }
            let Some(host_id) = query_param(&req.query, "id") else {
                return serve_http_error(&mut stream, 400, "Bad Request");
            };
            let Some(ws_key) = req.ws_key.as_deref() else {
                return serve_http_error(&mut stream, 400, "Bad Request");
            };
            accept_websocket(&mut stream, ws_key)?;
            serve_host_tunnel(stream, state, host_id)
        }
        "/ws" if req.method == "GET" && req.is_websocket_upgrade => {
            if !state.check_auth(req.relay_key.as_deref()) {
                return serve_http_error(&mut stream, 403, "Forbidden");
            }
            let Some(host_id) = query_param(&req.query, "host") else {
                return serve_http_error(&mut stream, 400, "Bad Request");
            };
            let Some(ws_key) = req.ws_key.as_deref() else {
                return serve_http_error(&mut stream, 400, "Bad Request");
            };
            let tunnel = state
                .hosts
                .lock()
                .ok()
                .and_then(|map| map.get(&host_id).cloned());
            let Some(tunnel) = tunnel else {
                return serve_http_error(&mut stream, 502, "Host Offline");
            };
            accept_websocket(&mut stream, ws_key)?;
            serve_client_via_tunnel(stream, state, tunnel)
        }
        _ => serve_http_error(&mut stream, 404, "Not Found"),
    }
}

fn serve_host_tunnel(
    mut stream: TcpStream,
    state: Arc<RelayState>,
    host_id: String,
) -> AppResult<()> {
    let writer = stream
        .try_clone()
        .map_err(|err| protocol_error(format!("克隆宿主隧道写端失败：{err}")))?;
    let tunnel = Arc::new(HostTunnel {
        writer: Mutex::new(writer),
        clients: Mutex::new(HashMap::new()),
    });
    if let Ok(mut hosts) = state.hosts.lock() {
        if let Some(prev) = hosts.insert(host_id.clone(), Arc::clone(&tunnel)) {
            prev.close_all_clients();
        }
    }

    loop {
        match read_transport_frame(&mut stream, TransportMode::WebSocket) {
            Ok(TransportRead::Data(raw)) => {
                let Some((kind, conn_id, payload)) = decode_mux_frame(&raw) else {
                    continue;
                };
                match kind {
                    FRAME_HEARTBEAT => {}
                    FRAME_DATA => {
                        if payload.is_empty() || payload.len() > MAX_FRAME_LEN {
                            continue;
                        }
                        let client = tunnel
                            .clients
                            .lock()
                            .ok()
                            .and_then(|m| m.get(&conn_id).cloned());
                        if let Some(client) = client {
                            if let Ok(mut cw) = client.lock() {
                                let _ = write_transport_frame(
                                    &mut *cw,
                                    TransportMode::WebSocket,
                                    payload,
                                );
                            }
                        }
                    }
                    FRAME_CLIENT_CLOSE => {
                        let removed = tunnel
                            .clients
                            .lock()
                            .ok()
                            .and_then(|mut m| m.remove(&conn_id));
                        if let Some(client) = removed {
                            if let Ok(cw) = client.lock() {
                                let _ = cw.shutdown(std::net::Shutdown::Both);
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(TransportRead::Ping(payload)) => {
                if let Ok(mut w) = tunnel.writer.lock() {
                    let _ = write_ws_pong(&mut *w, &payload);
                }
            }
            Ok(TransportRead::Closed) | Err(_) => break,
        }
    }

    tunnel.close_all_clients();
    if let Ok(mut hosts) = state.hosts.lock() {
        let same = hosts
            .get(&host_id)
            .is_some_and(|cur| Arc::ptr_eq(cur, &tunnel));
        if same {
            hosts.remove(&host_id);
        }
    }
    Ok(())
}

fn serve_client_via_tunnel(
    mut stream: TcpStream,
    state: Arc<RelayState>,
    tunnel: Arc<HostTunnel>,
) -> AppResult<()> {
    let conn_id = state.next_conn_id.fetch_add(1, Ordering::SeqCst);
    let writer = stream
        .try_clone()
        .map_err(|err| protocol_error(format!("克隆中继客户端写端失败：{err}")))?;
    let writer = Arc::new(Mutex::new(writer));
    if let Ok(mut map) = tunnel.clients.lock() {
        map.insert(conn_id, Arc::clone(&writer));
    }
    if tunnel
        .send_mux(&encode_mux_frame(FRAME_CLIENT_OPEN, conn_id, &[]))
        .is_err()
    {
        if let Ok(mut map) = tunnel.clients.lock() {
            map.remove(&conn_id);
        }
        return Ok(());
    }

    loop {
        match read_transport_frame(&mut stream, TransportMode::WebSocket) {
            Ok(TransportRead::Data(payload)) => {
                if payload.len() > MAX_FRAME_LEN {
                    break;
                }
                if tunnel
                    .send_mux(&encode_mux_frame(FRAME_DATA, conn_id, &payload))
                    .is_err()
                {
                    break;
                }
            }
            Ok(TransportRead::Ping(payload)) => {
                if let Ok(mut w) = writer.lock() {
                    let _ = write_ws_pong(&mut *w, &payload);
                }
            }
            Ok(TransportRead::Closed) | Err(_) => break,
        }
    }

    if let Ok(mut map) = tunnel.clients.lock() {
        map.remove(&conn_id);
    }
    let _ = tunnel.send_mux(&encode_mux_frame(FRAME_CLIENT_CLOSE, conn_id, &[]));
    Ok(())
}

/// 宿主端连接至中继 `/host?id=<host_pub_b64u>`。
pub fn connect_relay_host_ws(
    url: &str,
    host_id: &str,
    access_key: Option<&str>,
    timeout: Duration,
) -> AppResult<TcpStream> {
    let parsed = parse_relay_url(url)?;
    if parsed.is_tls {
        return Err(protocol_error(
            "当前内置隧道仅支持 ws:// / http://，请通过反代内网地址连接",
        ));
    }
    let effective_key = access_key
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(parsed.access_key.as_deref());
    connect_client_ws(
        &parsed.host_port,
        &format!("/host?id={host_id}"),
        effective_key,
        timeout,
    )
}

/// 宿主端向中继发送一条带掩码的多路复用帧。
pub fn send_host_mux_frame(
    writer: &mut TcpStream,
    kind: u8,
    conn_id: u32,
    payload: &[u8],
) -> AppResult<()> {
    write_ws_masked_frame(writer, &encode_mux_frame(kind, conn_id, payload))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_relay_url_supports_schemes_and_keys() {
        let p = parse_relay_url("http://127.0.0.1:4568?key=abc123").expect("parse");
        assert_eq!(p.origin, "http://127.0.0.1:4568");
        assert_eq!(p.host_port, "127.0.0.1:4568");
        assert!(!p.is_tls);
        assert_eq!(p.access_key.as_deref(), Some("abc123"));

        let p2 = parse_relay_url("wss://relay.example.com#key=secret").expect("parse wss");
        assert_eq!(p2.origin, "https://relay.example.com");
        assert_eq!(p2.host_port, "relay.example.com:443");
        assert!(p2.is_tls);
        assert_eq!(p2.access_key.as_deref(), Some("secret"));
    }

    #[test]
    fn mux_frame_roundtrip_and_heartbeat() {
        let data = encode_mux_frame(FRAME_DATA, 42, b"cipher");
        let (k, id, pl) = decode_mux_frame(&data).expect("decode data");
        assert_eq!(k, FRAME_DATA);
        assert_eq!(id, 42);
        assert_eq!(pl, b"cipher");

        let hb = encode_mux_frame(FRAME_HEARTBEAT, 0, &[]);
        assert_eq!(decode_mux_frame(&hb), Some((FRAME_HEARTBEAT, 0, &[][..])));
    }
}
