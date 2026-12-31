//! Windows 原生 WinHTTP FFI 客户端（零新增第三方 crate，支持 HTTPS、系统代理与 SSE 流式读取）。

use std::time::Duration;

/// 解析后的 HTTP(S) URL 组成。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedHttpUrl {
    pub secure: bool,
    pub host: String,
    pub port: u16,
    /// 包含前导 `/` 与可选 `?query`。
    pub path_and_query: String,
}

/// 完整的缓冲式 HTTP 响应。
#[derive(Debug, Clone)]
pub struct WinHttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl WinHttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// 严格解析 `http://` 或 `https://` URL，拒绝控制字符与空主机。
pub fn parse_http_url(url: &str) -> Result<ParsedHttpUrl, String> {
    let trimmed = url.trim();
    if trimmed.chars().any(|c| c.is_control()) {
        return Err("URL 包含非法控制字符".to_owned());
    }
    let (secure, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (false, r)
    } else {
        return Err("URL 必须以 http:// 或 https:// 开头".to_owned());
    };
    let rest_no_frag = rest.split('#').next().unwrap_or(rest);
    let (authority, path_and_query) = match rest_no_frag.find(['/', '?']) {
        Some(idx) => {
            let suffix = &rest_no_frag[idx..];
            let normalized = if suffix.starts_with('?') {
                format!("/{suffix}")
            } else {
                suffix.to_owned()
            };
            (&rest_no_frag[..idx], normalized)
        }
        None => (rest_no_frag, "/".to_owned()),
    };
    let authority_no_auth = authority
        .rsplit_once('@')
        .map(|(_, after)| after)
        .unwrap_or(authority);
    if authority_no_auth.is_empty() {
        return Err("URL 主机名不能为空".to_owned());
    }

    let default_port = if secure { 443 } else { 80 };
    let (host, port) = if let Some(stripped) = authority_no_auth.strip_prefix('[') {
        let Some((ipv6, tail)) = stripped.split_once(']') else {
            return Err("IPv6 地址缺少右括号".to_owned());
        };
        if ipv6.is_empty() {
            return Err("IPv6 地址不能为空".to_owned());
        }
        if tail.is_empty() {
            (ipv6.to_owned(), default_port)
        } else if let Some(port_str) = tail.strip_prefix(':') {
            let port = port_str
                .parse::<u16>()
                .map_err(|_| format!("无效端口：{port_str}"))?;
            (ipv6.to_owned(), port)
        } else {
            return Err("无效的 IPv6 URL 权威段".to_owned());
        }
    } else if let Some((h, port_str)) = authority_no_auth.rsplit_once(':') {
        let port = port_str
            .parse::<u16>()
            .map_err(|_| format!("无效端口：{port_str}"))?;
        (h.to_owned(), port)
    } else {
        (authority_no_auth.to_owned(), default_port)
    };

    if host.is_empty() {
        return Err("URL 主机名不能为空".to_owned());
    }

    Ok(ParsedHttpUrl {
        secure,
        host,
        port,
        path_and_query,
    })
}

/// 解析 WinHTTP 返回的 CRLF 分隔响应头块，忽略首行状态行。
pub fn parse_raw_response_headers(raw: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim_end_matches('\r');
        if idx == 0 && trimmed.starts_with("HTTP/") {
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim();
            if !key.is_empty() {
                out.push((key.to_owned(), v.trim().to_owned()));
            }
        }
    }
    out
}

const MAX_BUFFERED_BODY_BYTES: usize = 8 * 1024 * 1024;

/// 发起缓冲式 HTTP(S) 请求（读取完整响应体，上限 8 MiB）。
pub fn winhttp_request(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: &[u8],
    timeout: Duration,
) -> Result<WinHttpResponse, String> {
    let mut status_out = 0u16;
    let mut headers_out = Vec::new();
    let mut body_out = Vec::new();
    winhttp_stream_request(
        method,
        url,
        headers,
        body,
        timeout,
        |status, resp_headers| {
            status_out = status;
            headers_out = resp_headers.to_vec();
            true
        },
        |chunk| {
            if body_out.len().saturating_add(chunk.len()) > MAX_BUFFERED_BODY_BYTES {
                return false;
            }
            body_out.extend_from_slice(chunk);
            true
        },
    )?;
    Ok(WinHttpResponse {
        status: status_out,
        headers: headers_out,
        body: body_out,
    })
}

/// 发起流式 HTTP(S) 请求：响应头到达时调用 `on_head`，每收到数据块即刻调用 `on_chunk`。
pub fn winhttp_stream_request<FH, FC>(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: &[u8],
    timeout: Duration,
    on_head: FH,
    on_chunk: FC,
) -> Result<(), String>
where
    FH: FnMut(u16, &[(String, String)]) -> bool,
    FC: FnMut(&[u8]) -> bool,
{
    #[cfg(windows)]
    {
        win::stream_request(method, url, headers, body, timeout, on_head, on_chunk)
    }
    #[cfg(not(windows))]
    {
        let _ = (method, url, headers, body, timeout, on_head, on_chunk);
        Err("当前平台暂不支持原生 WinHTTP 请求".to_owned())
    }
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::time::Duration;

    use super::{parse_http_url, parse_raw_response_headers};

    type HInternet = *mut c_void;
    type Dword = u32;
    type Bool = i32;
    type Lpcwstr = *const u16;

    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: Dword = 4;
    const WINHTTP_FLAG_SECURE: Dword = 0x0080_0000;
    const WINHTTP_ADDREQ_FLAG_ADD: Dword = 0x2000_0000;
    const WINHTTP_ADDREQ_FLAG_REPLACE: Dword = 0x8000_0000;
    const WINHTTP_QUERY_STATUS_CODE: Dword = 19;
    const WINHTTP_QUERY_FLAG_NUMBER: Dword = 0x2000_0000;
    const WINHTTP_QUERY_RAW_HEADERS_CRLF: Dword = 22;
    const ERROR_INSUFFICIENT_BUFFER: Dword = 122;

    #[link(name = "winhttp")]
    extern "system" {
        fn WinHttpOpen(
            user_agent: Lpcwstr,
            access_type: Dword,
            proxy_name: Lpcwstr,
            proxy_bypass: Lpcwstr,
            flags: Dword,
        ) -> HInternet;
        fn WinHttpCloseHandle(internet: HInternet) -> Bool;
        fn WinHttpSetTimeouts(
            internet: HInternet,
            resolve_timeout: i32,
            connect_timeout: i32,
            send_timeout: i32,
            receive_timeout: i32,
        ) -> Bool;
        fn WinHttpConnect(
            session: HInternet,
            server_name: Lpcwstr,
            server_port: u16,
            reserved: Dword,
        ) -> HInternet;
        fn WinHttpOpenRequest(
            connect: HInternet,
            verb: Lpcwstr,
            object_name: Lpcwstr,
            version: Lpcwstr,
            referrer: Lpcwstr,
            accept_types: *const Lpcwstr,
            flags: Dword,
        ) -> HInternet;
        fn WinHttpAddRequestHeaders(
            request: HInternet,
            headers: Lpcwstr,
            headers_length: Dword,
            modifiers: Dword,
        ) -> Bool;
        fn WinHttpSendRequest(
            request: HInternet,
            headers: Lpcwstr,
            headers_length: Dword,
            optional: *const c_void,
            optional_length: Dword,
            total_length: Dword,
            context: usize,
        ) -> Bool;
        fn WinHttpReceiveResponse(request: HInternet, reserved: *mut c_void) -> Bool;
        fn WinHttpQueryHeaders(
            request: HInternet,
            info_level: Dword,
            name: Lpcwstr,
            buffer: *mut c_void,
            buffer_length: *mut Dword,
            index: *mut Dword,
        ) -> Bool;
        fn WinHttpQueryDataAvailable(request: HInternet, bytes_available: *mut Dword) -> Bool;
        fn WinHttpReadData(
            request: HInternet,
            buffer: *mut c_void,
            bytes_to_read: Dword,
            bytes_read: *mut Dword,
        ) -> Bool;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetLastError() -> Dword;
    }

    struct HandleGuard(HInternet);

    impl HandleGuard {
        fn new(handle: HInternet) -> Option<Self> {
            if handle.is_null() {
                None
            } else {
                Some(Self(handle))
            }
        }

        fn as_raw(&self) -> HInternet {
            self.0
        }
    }

    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // Safety: handle came from WinHttpOpen/Connect/OpenRequest and is closed once.
                unsafe {
                    WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    fn wide_null(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn last_err(ctx: &str) -> String {
        let code = unsafe { GetLastError() };
        format!("{ctx}（WinHTTP 错误码 {code}）")
    }

    fn query_status_code(req: HInternet) -> Result<u16, String> {
        let mut status: Dword = 0;
        let mut size: Dword = std::mem::size_of::<Dword>() as Dword;
        let ok = unsafe {
            WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                std::ptr::null(),
                (&mut status as *mut Dword).cast(),
                &mut size,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(last_err("读取 HTTP 状态码失败"));
        }
        Ok(u16::try_from(status).unwrap_or(500))
    }

    fn query_raw_headers(req: HInternet) -> Vec<(String, String)> {
        let mut size: Dword = 0;
        let first = unsafe {
            WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_RAW_HEADERS_CRLF,
                std::ptr::null(),
                std::ptr::null_mut(),
                &mut size,
                std::ptr::null_mut(),
            )
        };
        if first != 0 || size == 0 {
            return Vec::new();
        }
        if unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER {
            return Vec::new();
        }
        let u16_len = (size as usize).div_ceil(2);
        let mut buf: Vec<u16> = vec![0; u16_len];
        let ok = unsafe {
            WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_RAW_HEADERS_CRLF,
                std::ptr::null(),
                buf.as_mut_ptr().cast(),
                &mut size,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Vec::new();
        }
        let chars_len = (size as usize / 2).min(buf.len());
        let text = String::from_utf16_lossy(&buf[..chars_len]);
        parse_raw_response_headers(&text)
    }

    pub(super) fn stream_request<FH, FC>(
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
        timeout: Duration,
        mut on_head: FH,
        mut on_chunk: FC,
    ) -> Result<(), String>
    where
        FH: FnMut(u16, &[(String, String)]) -> bool,
        FC: FnMut(&[u8]) -> bool,
    {
        let parsed = parse_http_url(url)?;
        let timeout_ms = i32::try_from(timeout.as_millis().clamp(1_000, 300_000)).unwrap_or(15_000);
        let ua = wide_null("ArcPi/0.1");

        let session = HandleGuard::new(unsafe {
            WinHttpOpen(
                ua.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                std::ptr::null(),
                std::ptr::null(),
                0,
            )
        })
        .ok_or_else(|| last_err("初始化 WinHTTP 会话失败"))?;

        unsafe {
            WinHttpSetTimeouts(
                session.as_raw(),
                timeout_ms,
                timeout_ms,
                timeout_ms,
                timeout_ms,
            );
        }

        let host_w = wide_null(&parsed.host);
        let connect = HandleGuard::new(unsafe {
            WinHttpConnect(session.as_raw(), host_w.as_ptr(), parsed.port, 0)
        })
        .ok_or_else(|| last_err("连接目标主机失败"))?;

        let verb_w = wide_null(method);
        let path_w = wide_null(&parsed.path_and_query);
        let flags = if parsed.secure {
            WINHTTP_FLAG_SECURE
        } else {
            0
        };
        let req = HandleGuard::new(unsafe {
            WinHttpOpenRequest(
                connect.as_raw(),
                verb_w.as_ptr(),
                path_w.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                flags,
            )
        })
        .ok_or_else(|| last_err("创建 HTTP 请求失败"))?;

        for (k, v) in headers {
            let k_clean = k.replace(['\r', '\n'], "");
            let v_clean = v.replace(['\r', '\n'], "");
            if k_clean.trim().is_empty() {
                continue;
            }
            let line_w = wide_null(&format!("{}: {}\r\n", k_clean.trim(), v_clean));
            unsafe {
                WinHttpAddRequestHeaders(
                    req.as_raw(),
                    line_w.as_ptr(),
                    (line_w.len() - 1) as Dword,
                    WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
                );
            }
        }

        let body_len = Dword::try_from(body.len()).map_err(|_| "请求体过大".to_owned())?;
        let body_ptr = if body.is_empty() {
            std::ptr::null()
        } else {
            body.as_ptr().cast()
        };
        let send_ok = unsafe {
            WinHttpSendRequest(
                req.as_raw(),
                std::ptr::null(),
                0,
                body_ptr,
                body_len,
                body_len,
                0,
            )
        };
        if send_ok == 0 {
            return Err(last_err("发送 HTTP 请求失败"));
        }

        let recv_ok = unsafe { WinHttpReceiveResponse(req.as_raw(), std::ptr::null_mut()) };
        if recv_ok == 0 {
            return Err(last_err("等待 HTTP 响应失败"));
        }

        let status = query_status_code(req.as_raw())?;
        let resp_headers = query_raw_headers(req.as_raw());
        if !on_head(status, &resp_headers) {
            return Ok(());
        }

        let mut scratch = vec![0u8; 16 * 1024];
        loop {
            let mut avail: Dword = 0;
            let q_ok = unsafe { WinHttpQueryDataAvailable(req.as_raw(), &mut avail) };
            if q_ok == 0 {
                return Err(last_err("查询响应流可用字节失败"));
            }
            if avail == 0 {
                break;
            }
            let to_read = (avail as usize).min(scratch.len()) as Dword;
            let mut read: Dword = 0;
            let r_ok = unsafe {
                WinHttpReadData(
                    req.as_raw(),
                    scratch.as_mut_ptr().cast(),
                    to_read,
                    &mut read,
                )
            };
            if r_ok == 0 {
                return Err(last_err("读取响应流数据失败"));
            }
            if read == 0 {
                break;
            }
            if !on_chunk(&scratch[..read as usize]) {
                break;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_http_url_handles_schemes_ports_ipv6_and_queries() {
        let https = parse_http_url("https://mcp.notion.com/mcp?foo=bar#frag").unwrap();
        assert!(https.secure);
        assert_eq!(https.host, "mcp.notion.com");
        assert_eq!(https.port, 443);
        assert_eq!(https.path_and_query, "/mcp?foo=bar");

        let http_port = parse_http_url("http://127.0.0.1:3845/mcp").unwrap();
        assert!(!http_port.secure);
        assert_eq!(http_port.host, "127.0.0.1");
        assert_eq!(http_port.port, 3845);
        assert_eq!(http_port.path_and_query, "/mcp");

        let root_q = parse_http_url("https://example.com?x=1").unwrap();
        assert_eq!(root_q.path_and_query, "/?x=1");

        let ipv6 = parse_http_url("http://[::1]:8080/v1").unwrap();
        assert_eq!(ipv6.host, "::1");
        assert_eq!(ipv6.port, 8080);
        assert_eq!(ipv6.path_and_query, "/v1");

        assert!(parse_http_url("ftp://example.com/file").is_err());
        assert!(parse_http_url("https://bad.com/\r\nInject: 1").is_err());
    }

    #[test]
    fn parse_raw_response_headers_skips_status_line() {
        let raw =
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nMcp-Session-Id: abc-123\r\n\r\n";
        let headers = parse_raw_response_headers(raw);
        assert_eq!(headers.len(), 2);
        assert_eq!(
            headers[0],
            ("Content-Type".to_owned(), "text/event-stream".to_owned())
        );
        assert_eq!(
            headers[1],
            ("Mcp-Session-Id".to_owned(), "abc-123".to_owned())
        );
    }
}
