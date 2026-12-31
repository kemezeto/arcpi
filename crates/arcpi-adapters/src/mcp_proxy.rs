//! 本地 MCP HTTP/SSE 反向代理与 OAuth 2.1 生命周期服务（ADR-029 / P7 / P9）。
//!
//! - 仅绑定 `127.0.0.1:0` 回环地址，并使用进程级随机 `proxy_token` 进行恒定时间校验。
//! - 上游真实 OAuth Token 仅保存在内存中与 DPAPI 加密文件内，永不写入 Agent 配置文件。
//! - 通过原生 WinHTTP 流式转发 Streamable HTTP / SSE 响应；上游返回 401 时自动刷新重试一次。

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use arcpi_contract::{ManagedMcpServer, McpOAuthState, McpOAuthUpdateEvent, McpTransport};

use crate::mcp_oauth::{
    build_authorize_url, discover_oauth, exchange_authorization_code, generate_pkce_pair,
    generate_random_token_b64url, now_unix_ms, refresh_oauth_token, register_dynamic_client,
    run_loopback_callback, OAuthDiscoveryOutcome, OAuthStoredSignIn, OAuthTokenStore, ProtectFn,
    UnprotectFn, OAUTH_LOGIN_TIMEOUT, OAUTH_RENEW_EARLY_MS,
};
use crate::winhttp_client::winhttp_stream_request;

pub type OpenBrowserFn = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

struct ActiveLogin {
    login_id: String,
    auth_url: String,
    cancel: Arc<AtomicBool>,
}

struct RegisteredServer {
    url: String,
    headers: BTreeMap<String, String>,
}

struct ProxyShared {
    port: u16,
    proxy_token: String,
    store: OAuthTokenStore,
    open_browser: OpenBrowserFn,
    event_tx: Sender<McpOAuthUpdateEvent>,
    servers: Mutex<HashMap<String, RegisteredServer>>,
    sign_ins: Mutex<BTreeMap<String, OAuthStoredSignIn>>,
    states: Mutex<HashMap<String, McpOAuthState>>,
    active_logins: Mutex<HashMap<String, ActiveLogin>>,
}

/// 本地 MCP OAuth 代理与授权管理句柄。
pub struct McpOAuthProxyService {
    shared: Arc<ProxyShared>,
    stop: Arc<AtomicBool>,
}

impl Drop for McpOAuthProxyService {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(mut logins) = self.shared.active_logins.lock() {
            for (_, login) in logins.drain() {
                login.cancel.store(true, Ordering::Relaxed);
            }
        }
    }
}

impl McpOAuthProxyService {
    /// 启动本地回环代理服务并加载 DPAPI 加密令牌库。
    pub fn start(
        store_path: PathBuf,
        protect: ProtectFn,
        unprotect: UnprotectFn,
        open_browser: OpenBrowserFn,
        event_tx: Sender<McpOAuthUpdateEvent>,
    ) -> Result<Self, String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|err| format!("绑定本地 MCP 代理端口失败：{err}"))?;
        let port = listener
            .local_addr()
            .map_err(|err| format!("获取代理监听地址失败：{err}"))?
            .port();
        listener
            .set_nonblocking(true)
            .map_err(|err| format!("设置代理非阻塞失败：{err}"))?;

        let proxy_token = generate_random_token_b64url()?;
        let store = OAuthTokenStore::new(store_path, protect, unprotect);
        let loaded = store.load_all();
        let mut initial_states = HashMap::new();
        for (id, rec) in &loaded {
            initial_states.insert(
                id.clone(),
                McpOAuthState::Connected {
                    account: rec.account.clone(),
                    expires_at_ms: rec.expires_at_ms,
                    is_open: rec.is_open,
                },
            );
        }

        let shared = Arc::new(ProxyShared {
            port,
            proxy_token,
            store,
            open_browser,
            event_tx,
            servers: Mutex::new(HashMap::new()),
            sign_ins: Mutex::new(loaded),
            states: Mutex::new(initial_states),
            active_logins: Mutex::new(HashMap::new()),
        });
        let stop = Arc::new(AtomicBool::new(false));
        let stop_loop = Arc::clone(&stop);
        let shared_loop = Arc::clone(&shared);
        let _ = std::thread::Builder::new()
            .name("arcpi-mcp-oauth-proxy".to_owned())
            .spawn(move || accept_loop(listener, shared_loop, stop_loop));

        Ok(Self { shared, stop })
    }

    pub fn port(&self) -> u16 {
        self.shared.port
    }

    pub fn proxy_token(&self) -> &str {
        &self.shared.proxy_token
    }

    /// 同步最新托管 MCP 列表到代理路由表（仅记录 HTTP 服务）。
    pub fn register_servers(&self, servers: &[ManagedMcpServer]) {
        if let Ok(mut reg) = self.shared.servers.lock() {
            reg.clear();
            for srv in servers {
                if let McpTransport::Http { url, headers } = &srv.transport {
                    reg.insert(
                        srv.id.clone(),
                        RegisteredServer {
                            url: url.clone(),
                            headers: headers.clone(),
                        },
                    );
                }
            }
        }
        // 若已有登录态的服务 URL 已变更，标记需重连
        let changed: Vec<String> = {
            let Ok(reg) = self.shared.servers.lock() else {
                return;
            };
            let Ok(signs) = self.shared.sign_ins.lock() else {
                return;
            };
            signs
                .iter()
                .filter_map(|(id, rec)| {
                    reg.get(id)
                        .filter(|s| s.url.trim() != rec.server_url.trim())
                        .map(|_| id.clone())
                })
                .collect()
        };
        for id in changed {
            self.shared.set_state_and_emit(
                id,
                McpOAuthState::NeedsReconnect {
                    reason: "服务地址已变更，请重新授权".to_owned(),
                },
                true,
            );
        }
    }

    pub fn status_snapshot(&self) -> HashMap<String, McpOAuthState> {
        self.shared
            .states
            .lock()
            .map(|m| m.clone())
            .unwrap_or_default()
    }

    /// 生成需要经过本地代理的 MCP 覆盖映射（仅包含 `Connected { is_open: false }` 的服务）。
    pub fn proxy_transport_overrides(&self) -> BTreeMap<String, McpTransport> {
        let mut out = BTreeMap::new();
        let Ok(states) = self.shared.states.lock() else {
            return out;
        };
        for (server_id, st) in states.iter() {
            if st.uses_local_proxy() {
                let mut headers = BTreeMap::new();
                headers.insert(
                    "Authorization".to_owned(),
                    format!("Bearer {}", self.shared.proxy_token),
                );
                out.insert(
                    server_id.clone(),
                    McpTransport::Http {
                        url: format!("http://127.0.0.1:{}/mcp/{server_id}", self.shared.port),
                        headers,
                    },
                );
            }
        }
        out
    }

    /// 在后台线程发起标准 OAuth 2.1（PKCE + DCR + Loopback）授权登录。
    pub fn start_connect(
        &self,
        server_id: &str,
        title: &str,
        url: &str,
        extra_headers: BTreeMap<String, String>,
    ) {
        self.cancel_connect(server_id);
        let shared = Arc::clone(&self.shared);
        let server_id = server_id.to_owned();
        let title = title.to_owned();
        let url = url.to_owned();
        let login_id = format!("oauth-{}", now_unix_ms());
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_worker = Arc::clone(&cancel);

        if let Ok(mut logins) = self.shared.active_logins.lock() {
            logins.insert(
                server_id.clone(),
                ActiveLogin {
                    login_id: login_id.clone(),
                    auth_url: String::new(),
                    cancel,
                },
            );
        }

        let _ = std::thread::Builder::new()
            .name("arcpi-mcp-oauth-login".to_owned())
            .spawn(move || {
                run_connect_flow(
                    shared,
                    server_id,
                    title,
                    url,
                    extra_headers,
                    login_id,
                    cancel_worker,
                );
            });
    }

    /// 仅针对当前活跃登录会话重新在系统浏览器打开授权链接。
    pub fn reopen_browser(&self, server_id: &str) -> Result<(), String> {
        let auth_url = self
            .shared
            .active_logins
            .lock()
            .ok()
            .and_then(|m| m.get(server_id).map(|a| a.auth_url.clone()))
            .filter(|u| !u.is_empty())
            .ok_or_else(|| "当前没有进行中的浏览器授权会话".to_owned())?;
        (self.shared.open_browser)(&auth_url)
    }

    pub fn cancel_connect(&self, server_id: &str) {
        if let Ok(mut logins) = self.shared.active_logins.lock() {
            if let Some(active) = logins.remove(server_id) {
                active.cancel.store(true, Ordering::Relaxed);
                let revert = self
                    .shared
                    .sign_ins
                    .lock()
                    .ok()
                    .and_then(|m| m.get(server_id).cloned())
                    .map(|rec| McpOAuthState::Connected {
                        account: rec.account,
                        expires_at_ms: rec.expires_at_ms,
                        is_open: rec.is_open,
                    })
                    .unwrap_or(McpOAuthState::Disconnected);
                self.shared
                    .set_state_and_emit(server_id.to_owned(), revert, false);
            }
        }
    }

    pub fn disconnect(&self, server_id: &str) {
        self.cancel_connect(server_id);
        if let Ok(mut signs) = self.shared.sign_ins.lock() {
            signs.remove(server_id);
            let _ = self.shared.store.save_all(&signs);
        }
        self.shared
            .set_state_and_emit(server_id.to_owned(), McpOAuthState::Disconnected, true);
    }
}

impl ProxyShared {
    fn set_state_and_emit(&self, server_id: String, state: McpOAuthState, sync_needed: bool) {
        if let Ok(mut map) = self.states.lock() {
            map.insert(server_id.clone(), state.clone());
        }
        let _ = self.event_tx.send(McpOAuthUpdateEvent {
            server_id,
            state,
            sync_needed,
        });
    }

    fn save_sign_in(&self, server_id: &str, record: OAuthStoredSignIn) -> Result<(), String> {
        let mut signs = self
            .sign_ins
            .lock()
            .map_err(|_| "令牌状态锁不可用".to_owned())?;
        signs.insert(server_id.to_owned(), record);
        self.store.save_all(&signs)
    }

    fn ensure_fresh_access_token(
        &self,
        server_id: &str,
        force_refresh: bool,
    ) -> Result<Option<String>, String> {
        let rec = {
            let signs = self
                .sign_ins
                .lock()
                .map_err(|_| "令牌状态锁不可用".to_owned())?;
            let Some(r) = signs.get(server_id).cloned() else {
                return Err("服务未登录".to_owned());
            };
            r
        };
        if rec.is_open {
            return Ok(None);
        }
        let now = now_unix_ms();
        let needs_refresh = force_refresh
            || rec
                .expires_at_ms
                .is_some_and(|exp| exp.saturating_sub(now) < OAUTH_RENEW_EARLY_MS);
        if !needs_refresh {
            if let Some(tok) = rec.access_token {
                return Ok(Some(tok));
            }
        }
        let (Some(token_ep), Some(client_id), Some(refresh_tok)) = (
            rec.token_endpoint.as_deref(),
            rec.client_id.as_deref(),
            rec.refresh_token.as_deref(),
        ) else {
            self.set_state_and_emit(
                server_id.to_owned(),
                McpOAuthState::NeedsReconnect {
                    reason: "令牌已过期且缺少 refresh_token".to_owned(),
                },
                true,
            );
            return Err("令牌已过期，请重新授权".to_owned());
        };
        match refresh_oauth_token(
            token_ep,
            client_id,
            rec.client_secret.as_deref(),
            refresh_tok,
            rec.resource.as_deref(),
        ) {
            Ok(renewed) => {
                let mut updated = rec;
                let access = renewed.access_token.clone();
                updated.access_token = Some(renewed.access_token);
                if renewed.refresh_token.is_some() {
                    updated.refresh_token = renewed.refresh_token;
                }
                updated.expires_at_ms = renewed.expires_at_ms;
                updated.saved_at_ms = now_unix_ms();
                let exp = updated.expires_at_ms;
                let acct = updated.account.clone();
                let _ = self.save_sign_in(server_id, updated);
                self.set_state_and_emit(
                    server_id.to_owned(),
                    McpOAuthState::Connected {
                        account: acct,
                        expires_at_ms: exp,
                        is_open: false,
                    },
                    false,
                );
                Ok(Some(access))
            }
            Err(err) => {
                self.set_state_and_emit(
                    server_id.to_owned(),
                    McpOAuthState::NeedsReconnect {
                        reason: format!("自动续期失败：{err}"),
                    },
                    true,
                );
                Err(format!("自动续期失败：{err}"))
            }
        }
    }
}

fn run_connect_flow(
    shared: Arc<ProxyShared>,
    server_id: String,
    title: String,
    url: String,
    extra_headers: BTreeMap<String, String>,
    login_id: String,
    cancel: Arc<AtomicBool>,
) {
    let finish_error = |msg: String| {
        if let Ok(mut logins) = shared.active_logins.lock() {
            if logins
                .get(&server_id)
                .is_some_and(|a| a.login_id == login_id)
            {
                logins.remove(&server_id);
            }
        }
        if !cancel.load(Ordering::Relaxed) {
            shared.set_state_and_emit(
                server_id.clone(),
                McpOAuthState::Error { message: msg },
                false,
            );
        }
    };

    let meta = match discover_oauth(&url, &extra_headers, Duration::from_secs(12)) {
        Ok(OAuthDiscoveryOutcome::Open) => {
            let rec = OAuthStoredSignIn {
                version: 1,
                server_url: url,
                is_open: true,
                account: None,
                issuer: None,
                resource: None,
                token_endpoint: None,
                client_id: None,
                client_secret: None,
                access_token: None,
                refresh_token: None,
                expires_at_ms: None,
                saved_at_ms: now_unix_ms(),
            };
            if let Err(err) = shared.save_sign_in(&server_id, rec) {
                finish_error(err);
                return;
            }
            if let Ok(mut logins) = shared.active_logins.lock() {
                logins.remove(&server_id);
            }
            shared.set_state_and_emit(
                server_id,
                McpOAuthState::Connected {
                    account: None,
                    expires_at_ms: None,
                    is_open: true,
                },
                false,
            );
            return;
        }
        Ok(OAuthDiscoveryOutcome::RequiresOAuth(meta)) => meta,
        Err(err) => {
            finish_error(err);
            return;
        }
    };

    let Some(reg_ep) = meta.registration_endpoint.as_deref() else {
        finish_error("该服务未提供动态客户端注册端点（如 GitHub），请填写 PAT 令牌接入".to_owned());
        return;
    };
    let listener = match TcpListener::bind("127.0.0.1:0") {
        Ok(l) => l,
        Err(err) => {
            finish_error(format!("绑定 OAuth 回调端口失败：{err}"));
            return;
        }
    };
    let callback_port = match listener.local_addr() {
        Ok(a) => a.port(),
        Err(err) => {
            finish_error(format!("读取回调地址失败：{err}"));
            return;
        }
    };
    let redirect_uri = format!("http://127.0.0.1:{callback_port}/callback");
    let (client_id, client_secret) =
        match register_dynamic_client(reg_ep, &redirect_uri, Duration::from_secs(15)) {
            Ok(pair) => pair,
            Err(err) => {
                finish_error(err);
                return;
            }
        };
    let (verifier, challenge) = match generate_pkce_pair() {
        Ok(pair) => pair,
        Err(err) => {
            finish_error(err);
            return;
        }
    };
    let state_nonce = match generate_random_token_b64url() {
        Ok(s) => s,
        Err(err) => {
            finish_error(err);
            return;
        }
    };
    let auth_url = build_authorize_url(&meta, &client_id, &redirect_uri, &state_nonce, &challenge);
    let expires_at_ms = now_unix_ms().saturating_add(OAUTH_LOGIN_TIMEOUT.as_millis() as i64);

    if let Ok(mut logins) = shared.active_logins.lock() {
        if let Some(active) = logins.get_mut(&server_id) {
            if active.login_id == login_id {
                active.auth_url = auth_url.clone();
            }
        }
    }
    shared.set_state_and_emit(
        server_id.clone(),
        McpOAuthState::Authorizing {
            login_id: login_id.clone(),
            auth_url: auth_url.clone(),
            user_code: None,
            verification_uri: None,
            expires_at_ms,
        },
        false,
    );
    let _ = (shared.open_browser)(&auth_url);

    let code =
        match run_loopback_callback(listener, &state_nonce, &title, &cancel, OAUTH_LOGIN_TIMEOUT) {
            Ok(c) => c,
            Err(err) => {
                finish_error(err);
                return;
            }
        };

    let tokens = match exchange_authorization_code(
        &meta.token_endpoint,
        &client_id,
        client_secret.as_deref(),
        &code,
        &redirect_uri,
        &verifier,
        meta.resource.as_deref(),
    ) {
        Ok(t) => t,
        Err(err) => {
            finish_error(err);
            return;
        }
    };

    let exp = tokens.expires_at_ms;
    let rec = OAuthStoredSignIn {
        version: 1,
        server_url: url,
        is_open: false,
        account: None,
        issuer: Some(meta.issuer),
        resource: meta.resource,
        token_endpoint: Some(meta.token_endpoint),
        client_id: Some(client_id),
        client_secret,
        access_token: Some(tokens.access_token),
        refresh_token: tokens.refresh_token,
        expires_at_ms: exp,
        saved_at_ms: now_unix_ms(),
    };
    if let Err(err) = shared.save_sign_in(&server_id, rec) {
        finish_error(err);
        return;
    }
    if let Ok(mut logins) = shared.active_logins.lock() {
        logins.remove(&server_id);
    }
    shared.set_state_and_emit(
        server_id,
        McpOAuthState::Connected {
            account: None,
            expires_at_ms: exp,
            is_open: false,
        },
        true,
    );
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub(crate) fn verify_proxy_bearer(auth_header: Option<&str>, expected_token: &str) -> bool {
    let Some(raw) = auth_header else {
        return false;
    };
    let Some(provided) = raw
        .strip_prefix("Bearer ")
        .or_else(|| raw.strip_prefix("bearer "))
    else {
        return false;
    };
    constant_time_eq(provided.trim().as_bytes(), expected_token.as_bytes())
}

fn accept_loop(listener: TcpListener, shared: Arc<ProxyShared>, stop: Arc<AtomicBool>) {
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                let shared_conn = Arc::clone(&shared);
                let _ = std::thread::Builder::new()
                    .name("arcpi-mcp-proxy-conn".to_owned())
                    .spawn(move || handle_proxy_connection(stream, shared_conn));
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(30));
            }
            Err(_) => {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

fn write_simple_response(stream: &mut TcpStream, status: &str, msg: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{msg}",
        msg.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

struct ParsedIncomingRequest {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn read_incoming_request(stream: &mut TcpStream) -> Result<ParsedIncomingRequest, String> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let mut buf = Vec::new();
    let mut scratch = [0u8; 4096];
    let head_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if buf.len() > 64 * 1024 {
            return Err("请求头过大".to_owned());
        }
        let n = stream
            .read(&mut scratch)
            .map_err(|err| format!("读取请求失败：{err}"))?;
        if n == 0 {
            return Err("连接已提前关闭".to_owned());
        }
        buf.extend_from_slice(&scratch[..n]);
    };

    let head_str = String::from_utf8_lossy(&buf[..head_end - 4]);
    let mut lines = head_str.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_owned();
    let target = parts.next().unwrap_or("").to_owned();
    if method.is_empty() || target.is_empty() {
        return Err("请求行无效".to_owned());
    }

    let mut headers = Vec::new();
    let mut content_len: usize = 0;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("content-length") {
                content_len = val.parse::<usize>().unwrap_or(0).min(8 * 1024 * 1024);
            }
            headers.push((key.to_owned(), val.to_owned()));
        }
    }

    let mut body = buf[head_end..].to_vec();
    while body.len() < content_len {
        let n = stream
            .read(&mut scratch)
            .map_err(|err| format!("读取请求体失败：{err}"))?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&scratch[..n]);
    }
    body.truncate(content_len);

    Ok(ParsedIncomingRequest {
        method,
        target,
        headers,
        body,
    })
}

fn handle_proxy_connection(mut stream: TcpStream, shared: Arc<ProxyShared>) {
    let req = match read_incoming_request(&mut stream) {
        Ok(r) => r,
        Err(_) => return,
    };

    let auth_hdr = req
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("authorization"))
        .map(|(_, v)| v.as_str());
    if !verify_proxy_bearer(auth_hdr, &shared.proxy_token) {
        write_simple_response(&mut stream, "401 Unauthorized", "Unauthorized proxy token");
        return;
    }

    let Some(rest) = req.target.strip_prefix("/mcp/") else {
        write_simple_response(&mut stream, "404 Not Found", "Unknown proxy path");
        return;
    };
    let (server_id, query_suffix) = match rest.split_once('?') {
        Some((id, q)) => (id, Some(q)),
        None => (rest, None),
    };
    let server_id = server_id.trim_end_matches('/');
    let upstream_base = shared.servers.lock().ok().and_then(|reg| {
        reg.get(server_id)
            .map(|s| (s.url.clone(), s.headers.clone()))
    });
    let Some((base_url, base_headers)) = upstream_base else {
        write_simple_response(&mut stream, "404 Not Found", "Unknown MCP server");
        return;
    };
    let upstream_url = match query_suffix {
        Some(q) if !q.is_empty() => format!("{base_url}?{q}"),
        _ => base_url,
    };

    let forward_once = |token: Option<String>,
                        client_stream: &mut TcpStream|
     -> Result<u16, String> {
        let mut up_headers: Vec<(String, String)> = Vec::new();
        for (k, v) in &req.headers {
            if matches!(
                k.to_ascii_lowercase().as_str(),
                "host" | "authorization" | "content-length" | "connection" | "transfer-encoding"
            ) {
                continue;
            }
            up_headers.push((k.clone(), v.clone()));
        }
        for (k, v) in &base_headers {
            if !k.eq_ignore_ascii_case("authorization") {
                up_headers.push((k.clone(), v.clone()));
            }
        }
        if let Some(tok) = token {
            up_headers.push(("Authorization".to_owned(), format!("Bearer {tok}")));
        }

        let mut head_status = 0u16;
        let stream_cell = std::cell::RefCell::new(&mut *client_stream);
        winhttp_stream_request(
            &req.method,
            &upstream_url,
            &up_headers,
            &req.body,
            Duration::from_secs(120),
            |status, resp_headers| {
                head_status = status;
                if status == 401 {
                    return false;
                }
                let mut out_head = format!(
                    "HTTP/1.1 {status} OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n"
                );
                for (k, v) in resp_headers {
                    if matches!(
                        k.to_ascii_lowercase().as_str(),
                        "content-type" | "mcp-session-id" | "cache-control" | "x-accel-buffering"
                    ) {
                        out_head.push_str(&format!("{k}: {v}\r\n"));
                    }
                }
                out_head.push_str("\r\n");
                stream_cell
                    .borrow_mut()
                    .write_all(out_head.as_bytes())
                    .is_ok()
            },
            |chunk| {
                let header = format!("{:X}\r\n", chunk.len());
                let mut s = stream_cell.borrow_mut();
                s.write_all(header.as_bytes()).is_ok()
                    && s.write_all(chunk).is_ok()
                    && s.write_all(b"\r\n").is_ok()
                    && s.flush().is_ok()
            },
        )?;
        if head_status != 401 {
            let _ = client_stream.write_all(b"0\r\n\r\n");
            let _ = client_stream.flush();
        }
        Ok(head_status)
    };

    let token = match shared.ensure_fresh_access_token(server_id, false) {
        Ok(t) => t,
        Err(err) => {
            write_simple_response(&mut stream, "401 Unauthorized", &err);
            return;
        }
    };
    match forward_once(token, &mut stream) {
        Ok(401) => match shared.ensure_fresh_access_token(server_id, true) {
            Ok(Some(new_tok)) => {
                if let Err(err) = forward_once(Some(new_tok), &mut stream) {
                    write_simple_response(&mut stream, "502 Bad Gateway", &err);
                }
            }
            _ => {
                write_simple_response(
                    &mut stream,
                    "401 Unauthorized",
                    "Upstream rejected OAuth token",
                );
            }
        },
        Ok(_) => {}
        Err(err) => {
            write_simple_response(&mut stream, "502 Bad Gateway", &err);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcpi_contract::McpTargetScope;
    use std::sync::mpsc;

    fn xor_protect() -> (ProtectFn, UnprotectFn) {
        let p: ProtectFn = Arc::new(|b| Ok(b.iter().map(|x| x ^ 0x5A).collect()));
        let u: UnprotectFn = Arc::new(|b| Ok(b.iter().map(|x| x ^ 0x5A).collect()));
        (p, u)
    }

    #[test]
    fn verify_proxy_bearer_checks_token_strictly() {
        assert!(verify_proxy_bearer(Some("Bearer secret-123"), "secret-123"));
        assert!(!verify_proxy_bearer(Some("Bearer wrong-123"), "secret-123"));
        assert!(!verify_proxy_bearer(Some("Basic secret-123"), "secret-123"));
        assert!(!verify_proxy_bearer(None, "secret-123"));
    }

    #[test]
    fn proxy_rejects_unauthorized_loopback_request_with_401() {
        let dir = std::env::temp_dir().join(format!("arcpi-proxy-test-{}", now_unix_ms()));
        let store_path = dir.join("oauth-store.json");
        let (p, u) = xor_protect();
        let (tx, _rx) = mpsc::channel();
        let opener: OpenBrowserFn = Arc::new(|_| Ok(()));
        let svc = McpOAuthProxyService::start(store_path, p, u, opener, tx).unwrap();

        let mut stream = TcpStream::connect(("127.0.0.1", svc.port())).unwrap();
        stream
            .write_all(b"POST /mcp/notion HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\n\r\n")
            .unwrap();
        let mut resp = String::new();
        stream.read_to_string(&mut resp).unwrap();
        assert!(resp.starts_with("HTTP/1.1 401 Unauthorized"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn proxy_transport_overrides_only_include_connected_oauth_servers() {
        let dir = std::env::temp_dir().join(format!("arcpi-proxy-ov-{}", now_unix_ms()));
        let store_path = dir.join("oauth-store.json");
        let (p, u) = xor_protect();
        let store = OAuthTokenStore::new(store_path.clone(), Arc::clone(&p), Arc::clone(&u));
        let mut map = BTreeMap::new();
        map.insert(
            "srv-notion".to_owned(),
            OAuthStoredSignIn {
                version: 1,
                server_url: "https://mcp.notion.com/mcp".to_owned(),
                is_open: false,
                account: None,
                issuer: None,
                resource: None,
                token_endpoint: None,
                client_id: None,
                client_secret: None,
                access_token: Some("tok".to_owned()),
                refresh_token: None,
                expires_at_ms: None,
                saved_at_ms: 1,
            },
        );
        map.insert(
            "srv-open".to_owned(),
            OAuthStoredSignIn {
                version: 1,
                server_url: "https://learn.microsoft.com/api/mcp".to_owned(),
                is_open: true,
                account: None,
                issuer: None,
                resource: None,
                token_endpoint: None,
                client_id: None,
                client_secret: None,
                access_token: None,
                refresh_token: None,
                expires_at_ms: None,
                saved_at_ms: 2,
            },
        );
        store.save_all(&map).unwrap();

        let (tx, _rx) = mpsc::channel();
        let opener: OpenBrowserFn = Arc::new(|_| Ok(()));
        let svc = McpOAuthProxyService::start(store_path, p, u, opener, tx).unwrap();
        svc.register_servers(&[ManagedMcpServer {
            id: "srv-notion".to_owned(),
            name: "notion".to_owned(),
            enabled: true,
            transport: McpTransport::Http {
                url: "https://mcp.notion.com/mcp".to_owned(),
                headers: BTreeMap::new(),
            },
            scope: McpTargetScope::All,
            source_label: None,
            updated_at_ms: 0,
        }]);

        let overrides = svc.proxy_transport_overrides();
        assert_eq!(overrides.len(), 1);
        match overrides.get("srv-notion").unwrap() {
            McpTransport::Http { url, headers } => {
                assert_eq!(
                    url,
                    &format!("http://127.0.0.1:{}/mcp/srv-notion", svc.port())
                );
                assert_eq!(
                    headers.get("Authorization").map(String::as_str),
                    Some(format!("Bearer {}", svc.proxy_token()).as_str())
                );
            }
            _ => panic!("expected http"),
        }
        assert!(!overrides.contains_key("srv-open"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
