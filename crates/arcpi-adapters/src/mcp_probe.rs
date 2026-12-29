//! MCP 服务实时连接探活与 `tools/list` 预览（零新增第三方依赖，ADR-027 Phase 2）。

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use arcpi_contract::{McpProbeResult, McpToolInfo, McpTransport};
use serde_json::{json, Value};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 对指定 MCP 服务执行一次性 `initialize` + `tools/list` 探活。
/// 所有失败路径均返回 `ok: false` 与脱敏后的错误文本，不 panic、不泄漏 env/header 密钥值。
pub fn probe_mcp_server(
    server_id: &str,
    transport: &McpTransport,
    timeout: Duration,
) -> McpProbeResult {
    let start = Instant::now();
    let mut res = match transport {
        McpTransport::Stdio { command, args, env } => {
            probe_stdio(server_id, command, args, env, timeout)
        }
        McpTransport::Http { url, headers } => probe_http(server_id, url, headers, timeout),
    };
    res.latency_ms = start.elapsed().as_millis() as u64;
    res
}

fn expand_env_refs(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(var) = trimmed.strip_prefix("${").and_then(|s| s.strip_suffix('}')) {
        return std::env::var(var).unwrap_or_default();
    }
    if let Some(rest) = trimmed.strip_prefix("Bearer ") {
        if let Some(var) = rest.strip_prefix("${").and_then(|s| s.strip_suffix('}')) {
            return format!("Bearer {}", std::env::var(var).unwrap_or_default());
        }
    }
    if let Some(rest) = trimmed.strip_prefix("Basic ") {
        if let Some(var) = rest.strip_prefix("${").and_then(|s| s.strip_suffix('}')) {
            return format!("Basic {}", std::env::var(var).unwrap_or_default());
        }
    }
    raw.to_owned()
}

fn fail_result(server_id: &str, msg: impl Into<String>) -> McpProbeResult {
    McpProbeResult {
        server_id: server_id.to_owned(),
        ok: false,
        server_name: None,
        server_version: None,
        tools: Vec::new(),
        latency_ms: 0,
        error: Some(msg.into()),
    }
}

fn probe_stdio(
    server_id: &str,
    command: &str,
    args: &[String],
    env: &std::collections::BTreeMap<String, String>,
    timeout: Duration,
) -> McpProbeResult {
    let cmd_trimmed = command.trim();
    if cmd_trimmed.is_empty() {
        return fail_result(server_id, "stdio 启动命令为空");
    }
    let mut cmd = Command::new(cmd_trimmed);
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (k, v) in env {
        cmd.env(k, expand_env_refs(v));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => return fail_result(server_id, format!("启动 MCP 子进程失败：{err}")),
    };

    let Some(mut stdin) = child.stdin.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return fail_result(server_id, "无法打开 MCP 子进程 stdin");
    };
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return fail_result(server_id, "无法打开 MCP 子进程 stdout");
    };

    let init_req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "ArcPi", "version": "0.1.0" }
        }
    });
    let inited_note = json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized"
    });
    let tools_req = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/list",
        "params": {}
    });

    for frame in [&init_req, &inited_note, &tools_req] {
        let line = format!("{frame}\n");
        if let Err(err) = stdin
            .write_all(line.as_bytes())
            .and_then(|()| stdin.flush())
        {
            let _ = child.kill();
            let _ = child.wait();
            return fail_result(server_id, format!("发送 JSON-RPC 请求失败：{err}"));
        }
    }
    drop(stdin);

    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let line = String::from_utf8_lossy(&buf).trim_end().to_owned();
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            }
        }
    });

    let deadline = Instant::now() + timeout;
    let mut server_name: Option<String> = None;
    let mut server_version: Option<String> = None;
    let mut tools: Vec<McpToolInfo> = Vec::new();
    let mut got_init = false;
    let mut got_tools = false;

    while !(got_init && got_tools) {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            let _ = child.kill();
            let _ = child.wait();
            return fail_result(server_id, "探活超时（未在规定时间内收到完整响应）");
        };
        let line = match rx.recv_timeout(remaining) {
            Ok(l) => l,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let _ = child.kill();
                let _ = child.wait();
                return fail_result(server_id, "探活超时（未收到完整响应）");
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let Ok(val) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        match val.get("id").and_then(Value::as_u64) {
            Some(1) => {
                if let Some(info) = val.pointer("/result/serverInfo") {
                    server_name = info.get("name").and_then(Value::as_str).map(str::to_owned);
                    server_version = info
                        .get("version")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                }
                got_init = true;
            }
            Some(2) => {
                tools = parse_tools_array(val.pointer("/result/tools"));
                got_tools = true;
            }
            _ => {}
        }
    }

    let _ = child.kill();
    let _ = child.wait();

    if !got_init && !got_tools {
        return fail_result(server_id, "MCP 服务已退出但未返回 initialize/tools 响应");
    }

    McpProbeResult {
        server_id: server_id.to_owned(),
        ok: true,
        server_name,
        server_version,
        tools,
        latency_ms: 0,
        error: None,
    }
}

fn probe_http(
    server_id: &str,
    url: &str,
    headers: &std::collections::BTreeMap<String, String>,
    timeout: Duration,
) -> McpProbeResult {
    let trimmed = url.trim();
    if trimmed.starts_with("https://") {
        return fail_result(
            server_id,
            "当前零依赖模式仅支持 stdio 与本机 http:// 探活；https:// 服务请直接开启同步由 Agent CLI 连接",
        );
    }
    let Some(rest) = trimmed.strip_prefix("http://") else {
        return fail_result(server_id, "URL 必须以 http:// 或 https:// 开头");
    };
    let (host_port, path) = match rest.split_once('/') {
        Some((hp, p)) => (hp, format!("/{p}")),
        None => (rest, "/".to_owned()),
    };
    let host_port_no_auth = host_port
        .rsplit_once('@')
        .map(|(_, after)| after)
        .unwrap_or(host_port);
    let connect_target = if host_port_no_auth.contains(':') {
        host_port_no_auth.to_owned()
    } else {
        format!("{host_port_no_auth}:80")
    };

    let mut addrs = match connect_target.to_socket_addrs() {
        Ok(it) => it,
        Err(err) => return fail_result(server_id, format!("解析 HTTP 主机失败：{err}")),
    };
    let Some(addr) = addrs.next() else {
        return fail_result(server_id, "无法解析目标主机地址");
    };

    let init_body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "ArcPi", "version": "0.1.0" }
        }
    })
    .to_string();
    let init_resp =
        match http_post_json(addr, host_port_no_auth, &path, headers, &init_body, timeout) {
            Ok(v) => v,
            Err(msg) => return fail_result(server_id, msg),
        };
    let server_name = init_resp
        .pointer("/result/serverInfo/name")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let server_version = init_resp
        .pointer("/result/serverInfo/version")
        .and_then(Value::as_str)
        .map(str::to_owned);

    let tools_body = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/list",
        "params": {}
    })
    .to_string();
    let tools = match http_post_json(
        addr,
        host_port_no_auth,
        &path,
        headers,
        &tools_body,
        timeout,
    ) {
        Ok(v) => parse_tools_array(v.pointer("/result/tools")),
        Err(_) => Vec::new(),
    };

    McpProbeResult {
        server_id: server_id.to_owned(),
        ok: true,
        server_name,
        server_version,
        tools,
        latency_ms: 0,
        error: None,
    }
}

fn http_post_json(
    addr: std::net::SocketAddr,
    host_header: &str,
    path: &str,
    headers: &std::collections::BTreeMap<String, String>,
    body: &str,
    timeout: Duration,
) -> Result<Value, String> {
    let mut stream = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|err| format!("连接 MCP HTTP 服务失败：{err}"))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let mut req = format!(
        "POST {path} HTTP/1.1\r\nHost: {host_header}\r\nContent-Type: application/json\r\nAccept: application/json\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (k, v) in headers {
        let k_clean = k.replace(['\r', '\n'], "");
        let v_clean = expand_env_refs(v).replace(['\r', '\n'], "");
        if !k_clean.is_empty() {
            req.push_str(&format!("{k_clean}: {v_clean}\r\n"));
        }
    }
    req.push_str("\r\n");
    req.push_str(body);

    stream
        .write_all(req.as_bytes())
        .and_then(|()| stream.flush())
        .map_err(|err| format!("发送 HTTP 请求失败：{err}"))?;

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|err| format!("读取 HTTP 响应失败：{err}"))?;
    let resp_str = String::from_utf8_lossy(&raw);
    let Some((head, resp_body)) = resp_str.split_once("\r\n\r\n") else {
        return Err("HTTP 响应格式无效".to_owned());
    };
    let status_line = head.lines().next().unwrap_or("");
    if !status_line.contains(" 200")
        && !status_line.contains(" 201")
        && !status_line.contains(" 202")
    {
        return Err(format!("HTTP 服务返回异常状态：{status_line}"));
    }
    serde_json::from_str::<Value>(resp_body.trim())
        .map_err(|_| "HTTP 响应体不是有效 JSON".to_owned())
}

fn parse_tools_array(val: Option<&Value>) -> Vec<McpToolInfo> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let name = item.get("name").and_then(Value::as_str)?.trim();
            if name.is_empty() {
                return None;
            }
            let description = item
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_owned();
            Some(McpToolInfo {
                name: name.to_owned(),
                description,
            })
        })
        .collect()
}
