//! MCP 实时探活适配器集成测试（ADR-027 Phase 2，零外网依赖）。

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use arcpi_adapters::probe_mcp_server;
use arcpi_contract::McpTransport;

static COUNTER: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "arcpi-mcp-probe-{label}-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(windows)]
#[test]
fn ac_ext_07_mcp_stdio_probe_lists_tools() {
    let dir = TempDir::new("stdio");
    let script_path = dir.0.join("fake_mcp.ps1");
    let script = "\u{feff}[Console]::InputEncoding = [System.Text.Encoding]::UTF8
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
while ($null -ne ($line = [Console]::In.ReadLine())) {
    if ($line -match '\"method\"\\s*:\\s*\"initialize\"') {
        [Console]::Out.WriteLine('{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"protocolVersion\":\"2024-11-05\",\"serverInfo\":{\"name\":\"fake-stdio-mcp\",\"version\":\"1.2.3\"}}}')
        [Console]::Out.Flush()
    } elseif ($line -match '\"method\"\\s*:\\s*\"tools/list\"') {
        [Console]::Out.WriteLine('{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[{\"name\":\"echo\",\"description\":\"echo text\"},{\"name\":\"ping\",\"description\":\"check connectivity\"}]}}')
        [Console]::Out.Flush()
        break
    }
}
";
    fs::write(&script_path, script).expect("write fake mcp script");

    let transport = McpTransport::Stdio {
        command: "powershell".to_owned(),
        args: vec![
            "-NoProfile".to_owned(),
            "-ExecutionPolicy".to_owned(),
            "Bypass".to_owned(),
            "-File".to_owned(),
            script_path.to_string_lossy().into_owned(),
        ],
        env: BTreeMap::new(),
    };

    let res = probe_mcp_server("srv-stdio", &transport, Duration::from_secs(10));
    assert!(res.ok, "expected probe ok, got error: {:?}", res.error);
    assert_eq!(res.server_name.as_deref(), Some("fake-stdio-mcp"));
    assert_eq!(res.server_version.as_deref(), Some("1.2.3"));
    assert_eq!(res.tools.len(), 2);
    assert_eq!(res.tools[0].name, "echo");
    assert_eq!(res.tools[1].name, "ping");
}

#[test]
fn ac_ext_08_mcp_http_probe_and_https_notice() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock http server");
    let addr = listener.local_addr().expect("local addr");
    let handle = std::thread::spawn(move || {
        for _ in 0..2 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let body = if req.contains("tools/list") {
                r#"{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"http_tool","description":"HTTP 工具"}]}}"#
            } else {
                r#"{"jsonrpc":"2.0","id":1,"result":{"serverInfo":{"name":"fake-http-mcp","version":"2.0.0"}}}"#
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
    });

    let http_transport = McpTransport::Http {
        url: format!("http://{addr}/mcp"),
        headers: BTreeMap::new(),
    };
    let res = probe_mcp_server("srv-http", &http_transport, Duration::from_secs(5));
    let _ = handle.join();

    assert!(res.ok, "expected http probe ok, got error: {:?}", res.error);
    assert_eq!(res.server_name.as_deref(), Some("fake-http-mcp"));
    assert_eq!(res.server_version.as_deref(), Some("2.0.0"));
    assert_eq!(res.tools.len(), 1);
    assert_eq!(res.tools[0].name, "http_tool");

    let https_transport = McpTransport::Http {
        url: "https://example.com/mcp".to_owned(),
        headers: BTreeMap::new(),
    };
    let https_res = probe_mcp_server("srv-https", &https_transport, Duration::from_secs(2));
    assert!(!https_res.ok);
    assert!(https_res
        .error
        .as_deref()
        .is_some_and(|e| e.contains("https://")));
}
