//! 单端口 HTTP/WebSocket 传输层（零新增依赖，RFC 6455 子集）。
//!
//! 同一端口（默认 `4567`）按连接首字节自动区分：
//! - 原始 TCP（`Noise` + 2 字节大端长度帧，兼容既有 Android / Rust 客户端）
//! - HTTP `GET /`（托管内嵌轻量 Web 移动工作台，零外链）
//! - WebSocket `GET /ws`（承载与原始 TCP 完全同构的 Noise 密文消息）

use std::io::{Read, Write};
use std::net::TcpStream;

use arcpi_contract::AppResult;
use base64::{engine::general_purpose::STANDARD, Engine as _};

use crate::frame::{read_frame, write_frame, MAX_FRAME_LEN};
use crate::protocol_error;

/// 单条连接使用的底层传输模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportMode {
    RawTcp,
    WebSocket,
}

/// 解析后的最小 HTTP/1.1 请求头。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub query: String,
    pub is_websocket_upgrade: bool,
    pub ws_key: Option<String>,
    pub relay_key: Option<String>,
}

/// WebSocket 读帧结果（控制帧 `Ping` 由调用方持有写锁回复，避免并发写交错）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportRead {
    Data(Vec<u8>),
    Ping(Vec<u8>),
    Closed,
}

const HTTP_HEADER_MAX_BYTES: usize = 8 * 1024;
const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const WEB_CLIENT_HTML: &str = include_str!("web_client.html");

/// 判断 peek 到的连接前 4 字节是否像 HTTP 请求。
pub fn is_http_prefix(prefix: &[u8]) -> bool {
    prefix.starts_with(b"GET ") || prefix.starts_with(b"HEAD")
}

/// 读取 HTTP/1.1 请求头（截止 `\r\n\r\n`，上限 8 KiB）。
pub fn read_http_request<R: Read>(reader: &mut R) -> AppResult<Option<HttpRequest>> {
    let mut buf = Vec::with_capacity(512);
    let mut byte = [0u8; 1];
    loop {
        match reader.read(&mut byte) {
            Ok(0) => {
                if buf.is_empty() {
                    return Ok(None);
                }
                return Err(protocol_error("HTTP 请求头被提前截断"));
            }
            Ok(_) => {
                buf.push(byte[0]);
                if buf.len() > HTTP_HEADER_MAX_BYTES {
                    return Err(protocol_error("HTTP 请求头超过大小上限"));
                }
                if buf.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            Err(err) => return Err(protocol_error(format!("读取 HTTP 请求头失败：{err}"))),
        }
    }

    let text =
        std::str::from_utf8(&buf).map_err(|_| protocol_error("HTTP 请求头不是合法 UTF-8"))?;
    let mut lines = text.split("\r\n");
    let request_line = lines
        .next()
        .ok_or_else(|| protocol_error("缺少 HTTP 请求行"))?;
    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| protocol_error("HTTP 请求行缺少方法"))?
        .to_owned();
    let raw_target = parts
        .next()
        .ok_or_else(|| protocol_error("HTTP 请求行缺少路径"))?;
    let without_hash = raw_target.split('#').next().unwrap_or("/");
    let (path_str, query_str) = match without_hash.split_once('?') {
        Some((p, q)) => (p, q),
        None => (without_hash, ""),
    };
    let path = if path_str.is_empty() {
        "/".to_owned()
    } else {
        path_str.to_owned()
    };
    let query = query_str.to_owned();

    let mut upgrade_ws = false;
    let mut ws_key = None;
    let mut relay_key = query_param(&query, "key");
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            let name_lower = name.trim().to_ascii_lowercase();
            let val_trim = value.trim();
            if name_lower == "upgrade" && val_trim.eq_ignore_ascii_case("websocket") {
                upgrade_ws = true;
            } else if name_lower == "sec-websocket-key" && !val_trim.is_empty() {
                ws_key = Some(val_trim.to_owned());
            } else if name_lower == "x-arcpi-relay-key" && !val_trim.is_empty() {
                relay_key = Some(val_trim.to_owned());
            }
        }
    }

    Ok(Some(HttpRequest {
        method,
        path,
        query,
        is_websocket_upgrade: upgrade_ws,
        ws_key,
        relay_key,
    }))
}

/// 从 URL query 字符串中提取并解码指定参数值。
pub fn query_param(query: &str, name: &str) -> Option<String> {
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        if k == name {
            let decoded = percent_decode(v);
            if !decoded.is_empty() {
                return Some(decoded);
            }
        }
    }
    None
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// 返回轻量 JSON HTTP 响应。
pub fn serve_http_json(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    body: &str,
) -> AppResult<()> {
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: application/json; charset=utf-8\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(response.as_bytes())
        .and_then(|()| stream.flush())
        .map_err(|err| protocol_error(format!("发送 JSON 响应失败：{err}")))
}

/// 以客户端身份写入带掩码的 RFC 6455 Binary 帧。
pub fn write_ws_masked_frame<W: Write>(writer: &mut W, payload: &[u8]) -> AppResult<()> {
    if payload.is_empty() {
        return Err(protocol_error("拒绝编码空 WebSocket 帧"));
    }
    if payload.len() > MAX_FRAME_LEN + 16 {
        return Err(protocol_error("WebSocket 掩码帧超过上限"));
    }
    let mut mask = [0u8; 4];
    crate::fill_random(&mut mask)?;
    let mut out = Vec::with_capacity(14 + payload.len());
    out.push(0x82);
    if payload.len() <= 125 {
        out.push(0x80 | payload.len() as u8);
    } else if payload.len() <= u16::MAX as usize {
        out.push(0x80 | 126);
        out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        out.push(0x80 | 127);
        out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    out.extend_from_slice(&mask);
    for (i, &b) in payload.iter().enumerate() {
        out.push(b ^ mask[i & 3]);
    }
    writer
        .write_all(&out)
        .and_then(|()| writer.flush())
        .map_err(|err| protocol_error(format!("写入客户端 WebSocket 帧失败：{err}")))
}

/// 以客户端身份连接 `ws://` / `http://` 服务并完成 RFC 6455 升级。
pub fn connect_client_ws(
    host_port: &str,
    path_and_query: &str,
    relay_key: Option<&str>,
    timeout: std::time::Duration,
) -> AppResult<TcpStream> {
    use std::net::ToSocketAddrs as _;
    let addr = host_port
        .to_socket_addrs()
        .map_err(|err| protocol_error(format!("解析中继地址失败：{err}")))?
        .next()
        .ok_or_else(|| protocol_error("中继地址无可用 IP"))?;
    let mut stream = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|err| protocol_error(format!("连接中继失败：{err}")))?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let mut nonce = [0u8; 16];
    crate::fill_random(&mut nonce)?;
    let ws_key = STANDARD.encode(nonce);
    let expected_accept = compute_ws_accept(&ws_key);
    let mut req = format!(
        "GET {path_and_query} HTTP/1.1\r\n\
         Host: {host_port}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: {ws_key}\r\n\
         Sec-WebSocket-Version: 13\r\n"
    );
    if let Some(key) = relay_key.filter(|k| !k.trim().is_empty()) {
        req.push_str(&format!("X-ArcPi-Relay-Key: {}\r\n", key.trim()));
    }
    req.push_str("\r\n");
    stream
        .write_all(req.as_bytes())
        .and_then(|()| stream.flush())
        .map_err(|err| protocol_error(format!("发送中继升级请求失败：{err}")))?;
    let mut resp = Vec::with_capacity(512);
    let mut byte = [0u8; 1];
    loop {
        match stream.read(&mut byte) {
            Ok(0) => return Err(protocol_error("中继在握手期间关闭连接")),
            Ok(_) => {
                resp.push(byte[0]);
                if resp.len() > HTTP_HEADER_MAX_BYTES {
                    return Err(protocol_error("中继响应头过大"));
                }
                if resp.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            Err(err) => return Err(protocol_error(format!("读取中继握手响应失败：{err}"))),
        }
    }
    let text = std::str::from_utf8(&resp).map_err(|_| protocol_error("中继响应不是 UTF-8"))?;
    let status = text.lines().next().unwrap_or("");
    if !status.contains(" 101 ") {
        return Err(protocol_error(format!("中继拒绝升级：{status}")));
    }
    let ok_accept = text.lines().any(|line| {
        line.split_once(':').is_some_and(|(k, v)| {
            k.trim().eq_ignore_ascii_case("sec-websocket-accept") && v.trim() == expected_accept
        })
    });
    if !ok_accept {
        return Err(protocol_error("中继 Sec-WebSocket-Accept 校验失败"));
    }
    Ok(stream)
}

/// 根据 RFC 6455 §1.3 计算 `Sec-WebSocket-Accept`。
pub fn compute_ws_accept(ws_key: &str) -> String {
    let mut input = Vec::with_capacity(ws_key.len() + WS_GUID.len());
    input.extend_from_slice(ws_key.trim().as_bytes());
    input.extend_from_slice(WS_GUID.as_bytes());
    let digest = sha1(&input);
    STANDARD.encode(digest)
}

/// 发送 WebSocket `101 Switching Protocols` 握手响应。
pub fn accept_websocket<W: Write>(writer: &mut W, ws_key: &str) -> AppResult<()> {
    let accept = compute_ws_accept(ws_key);
    let response = format!(
        "HTTP/1.1 101 Switching Protocols\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    writer
        .write_all(response.as_bytes())
        .and_then(|()| writer.flush())
        .map_err(|err| protocol_error(format!("发送 WebSocket 升级响应失败：{err}")))
}

/// 托管内嵌 Web 移动工作台（零外链、禁用缓存、严格 CSP）。
pub fn serve_http_web_client(stream: &mut TcpStream, head_only: bool) -> AppResult<()> {
    let body = WEB_CLIENT_HTML.as_bytes();
    let header = format!(
        "HTTP/1.1 200 OK\r\n\
         Content-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Referrer-Policy: no-referrer\r\n\
         Content-Security-Policy: default-src 'self'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self' ws: wss:; img-src 'self' data: blob:; object-src 'none'; base-uri 'none'; form-action 'none'\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(header.as_bytes())
        .map_err(|err| protocol_error(format!("发送 HTTP 响应头失败：{err}")))?;
    if !head_only {
        stream
            .write_all(body)
            .map_err(|err| protocol_error(format!("发送 HTTP 页面体失败：{err}")))?;
    }
    let _ = stream.flush();
    Ok(())
}

/// 返回轻量 HTTP 错误响应（`400`/`404`）。
pub fn serve_http_error(stream: &mut TcpStream, status: u16, reason: &str) -> AppResult<()> {
    let body = format!("{status} {reason}\n");
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(response.as_bytes())
        .and_then(|()| stream.flush())
        .map_err(|err| protocol_error(format!("发送 HTTP 错误响应失败：{err}")))
}

/// 按传输模式读取一条完整消息帧。
pub fn read_transport_frame<R: Read>(
    reader: &mut R,
    mode: TransportMode,
) -> AppResult<TransportRead> {
    match mode {
        TransportMode::RawTcp => match read_frame(reader)? {
            Some(bytes) => Ok(TransportRead::Data(bytes)),
            None => Ok(TransportRead::Closed),
        },
        TransportMode::WebSocket => read_ws_message(reader),
    }
}

/// 按传输模式写入一条完整二进制消息帧。
pub fn write_transport_frame<W: Write>(
    writer: &mut W,
    mode: TransportMode,
    payload: &[u8],
) -> AppResult<()> {
    match mode {
        TransportMode::RawTcp => write_frame(writer, payload),
        TransportMode::WebSocket => write_ws_frame(writer, 0x2, payload),
    }
}

/// 发送 WebSocket Pong 控制帧。
pub fn write_ws_pong<W: Write>(writer: &mut W, payload: &[u8]) -> AppResult<()> {
    let clamped = if payload.len() > 125 {
        &payload[..125]
    } else {
        payload
    };
    write_ws_raw_frame(writer, 0xA, clamped)
}

fn read_ws_message<R: Read>(reader: &mut R) -> AppResult<TransportRead> {
    let mut assembled = Vec::new();
    let mut expecting_cont = false;
    loop {
        let Some((fin, opcode, payload)) = read_ws_single_frame(reader)? else {
            return Ok(TransportRead::Closed);
        };
        match opcode {
            0x8 => return Ok(TransportRead::Closed),
            0x9 => return Ok(TransportRead::Ping(payload)),
            0xA => continue,
            0x0 => {
                if !expecting_cont {
                    return Err(protocol_error("收到意外的 WebSocket 延续帧"));
                }
                if assembled.len().saturating_add(payload.len()) > MAX_FRAME_LEN {
                    return Err(protocol_error("WebSocket 消息超过上限"));
                }
                assembled.extend_from_slice(&payload);
                if fin {
                    if assembled.is_empty() {
                        return Err(protocol_error("收到空 WebSocket 消息"));
                    }
                    return Ok(TransportRead::Data(assembled));
                }
            }
            0x1 | 0x2 => {
                if expecting_cont {
                    return Err(protocol_error("WebSocket 分片消息被新数据帧打断"));
                }
                if payload.len() > MAX_FRAME_LEN {
                    return Err(protocol_error("WebSocket 消息超过上限"));
                }
                if fin {
                    if payload.is_empty() {
                        return Err(protocol_error("收到空 WebSocket 消息"));
                    }
                    return Ok(TransportRead::Data(payload));
                }
                assembled = payload;
                expecting_cont = true;
            }
            other => {
                return Err(protocol_error(format!(
                    "不支持的 WebSocket 操作码：{other}"
                )));
            }
        }
    }
}

fn read_ws_single_frame<R: Read>(reader: &mut R) -> AppResult<Option<(bool, u8, Vec<u8>)>> {
    let mut head = [0u8; 2];
    match reader.read(&mut head[..1]) {
        Ok(0) => return Ok(None),
        Ok(_) => {}
        Err(err) => return Err(protocol_error(format!("读取 WebSocket 帧头失败：{err}"))),
    }
    reader
        .read_exact(&mut head[1..])
        .map_err(|err| protocol_error(format!("读取 WebSocket 帧头失败：{err}")))?;

    let fin = (head[0] & 0x80) != 0;
    let opcode = head[0] & 0x0F;
    let masked = (head[1] & 0x80) != 0;
    let len_code = (head[1] & 0x7F) as u64;

    let payload_len = match len_code {
        0..=125 => len_code,
        126 => {
            let mut ext = [0u8; 2];
            reader
                .read_exact(&mut ext)
                .map_err(|err| protocol_error(format!("读取 WebSocket 扩展长度失败：{err}")))?;
            u16::from_be_bytes(ext) as u64
        }
        _ => {
            let mut ext = [0u8; 8];
            reader
                .read_exact(&mut ext)
                .map_err(|err| protocol_error(format!("读取 WebSocket 扩展长度失败：{err}")))?;
            u64::from_be_bytes(ext)
        }
    };

    if payload_len > MAX_FRAME_LEN as u64 {
        return Err(protocol_error(format!(
            "WebSocket 帧过大：{payload_len} 字节（上限 {MAX_FRAME_LEN}）"
        )));
    }
    let len = payload_len as usize;

    let mask = if masked {
        let mut m = [0u8; 4];
        reader
            .read_exact(&mut m)
            .map_err(|err| protocol_error(format!("读取 WebSocket 掩码失败：{err}")))?;
        Some(m)
    } else {
        None
    };

    let mut payload = vec![0u8; len];
    if len > 0 {
        reader
            .read_exact(&mut payload)
            .map_err(|err| protocol_error(format!("读取 WebSocket 载荷失败：{err}")))?;
        if let Some(m) = mask {
            for (i, b) in payload.iter_mut().enumerate() {
                *b ^= m[i & 3];
            }
        }
    }

    Ok(Some((fin, opcode, payload)))
}

fn write_ws_frame<W: Write>(writer: &mut W, opcode: u8, payload: &[u8]) -> AppResult<()> {
    if payload.is_empty() {
        return Err(protocol_error("拒绝编码空 WebSocket 帧"));
    }
    if payload.len() > MAX_FRAME_LEN {
        return Err(protocol_error(format!(
            "WebSocket 帧过大：{} 字节（上限 {MAX_FRAME_LEN}）",
            payload.len()
        )));
    }
    write_ws_raw_frame(writer, opcode, payload)
}

fn write_ws_raw_frame<W: Write>(writer: &mut W, opcode: u8, payload: &[u8]) -> AppResult<()> {
    let mut out = Vec::with_capacity(10 + payload.len());
    out.push(0x80 | (opcode & 0x0F));
    if payload.len() <= 125 {
        out.push(payload.len() as u8);
    } else if payload.len() <= u16::MAX as usize {
        out.push(126);
        out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        out.push(127);
        out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    out.extend_from_slice(payload);
    writer
        .write_all(&out)
        .and_then(|()| writer.flush())
        .map_err(|err| protocol_error(format!("写入 WebSocket 帧失败：{err}")))
}

/// 纯 Rust FIPS 180-4 SHA-1（仅用于 RFC 6455 `Sec-WebSocket-Accept` 计算，零依赖）。
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for (i, slot) in w.iter_mut().take(16).enumerate() {
            let b = i * 4;
            *slot = u32::from_be_bytes([chunk[b], chunk[b + 1], chunk[b + 2], chunk[b + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }

    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn encode_masked_ws_frame(opcode: u8, fin: bool, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
        let mut out = Vec::with_capacity(14 + payload.len());
        out.push((if fin { 0x80 } else { 0 }) | (opcode & 0x0F));
        if payload.len() <= 125 {
            out.push(0x80 | payload.len() as u8);
        } else {
            out.push(0x80 | 126);
            out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        }
        out.extend_from_slice(&mask);
        for (i, &b) in payload.iter().enumerate() {
            out.push(b ^ mask[i & 3]);
        }
        out
    }

    #[test]
    fn rfc6455_websocket_accept_vector_matches() {
        assert_eq!(
            compute_ws_accept("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn ws_masked_frame_roundtrip_and_fragmentation() {
        let small = b"arcpi-noise-small";
        let mut cur = Cursor::new(encode_masked_ws_frame(0x2, true, small, [1, 2, 3, 4]));
        assert_eq!(
            read_transport_frame(&mut cur, TransportMode::WebSocket).expect("read small"),
            TransportRead::Data(small.to_vec())
        );

        let medium = vec![0x5Au8; 1024];
        let mut cur = Cursor::new(encode_masked_ws_frame(0x2, true, &medium, [9, 8, 7, 6]));
        assert_eq!(
            read_transport_frame(&mut cur, TransportMode::WebSocket).expect("read medium"),
            TransportRead::Data(medium)
        );

        let mut frag = encode_masked_ws_frame(0x2, false, b"hello ", [5, 5, 5, 5]);
        frag.extend_from_slice(&encode_masked_ws_frame(0x0, true, b"world", [1, 2, 3, 4]));
        let mut cur = Cursor::new(frag);
        assert_eq!(
            read_transport_frame(&mut cur, TransportMode::WebSocket).expect("read frag"),
            TransportRead::Data(b"hello world".to_vec())
        );

        let mut out = Vec::new();
        write_transport_frame(&mut out, TransportMode::WebSocket, b"server-msg").expect("write ws");
        let mut reader = Cursor::new(out);
        assert_eq!(
            read_transport_frame(&mut reader, TransportMode::WebSocket).expect("read back"),
            TransportRead::Data(b"server-msg".to_vec())
        );
    }

    #[test]
    fn http_request_parser_detects_upgrade_and_path() {
        let raw = b"GET /ws?v=1 HTTP/1.1\r\nHost: 127.0.0.1:4567\r\nUpgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n";
        let req = read_http_request(&mut Cursor::new(raw))
            .expect("parse http")
            .expect("present");
        assert_eq!(req.method, "GET");
        assert_eq!(req.path, "/ws");
        assert!(req.is_websocket_upgrade);
        assert_eq!(req.ws_key.as_deref(), Some("dGhlIHNhbXBsZSBub25jZQ=="));
        assert!(is_http_prefix(b"GET "));
        assert!(is_http_prefix(b"HEAD"));
        assert!(!is_http_prefix(&[0x00, 0x30, 0x01, 0x02]));
    }
}
