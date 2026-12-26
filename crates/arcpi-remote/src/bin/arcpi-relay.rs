//! `arcpi-relay`：无账号自托管加密中继单二进制（仅盲转发 Noise 密文）。
//!
//! 用法：
//! `arcpi-relay --listen 0.0.0.0:4568 --access-key <可选密钥>`
//! 或通过环境变量 `ARCPI_RELAY_LISTEN` / `ARCPI_RELAY_KEY` 配置。

use std::net::SocketAddr;
use std::time::Duration;

use arcpi_remote::{RelayServer, RelayServerConfig};

fn main() {
    let mut listen =
        std::env::var("ARCPI_RELAY_LISTEN").unwrap_or_else(|_| "0.0.0.0:4568".to_owned());
    let mut access_key = std::env::var("ARCPI_RELAY_KEY")
        .ok()
        .filter(|s| !s.trim().is_empty());

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--listen" | "-l" => {
                if let Some(val) = args.next() {
                    listen = val;
                }
            }
            "--access-key" | "-k" => {
                if let Some(val) = args.next() {
                    access_key = Some(val);
                }
            }
            "--help" | "-h" => {
                println!(
                    "arcpi-relay - 无账号端到端加密中继\n\
                     参数:\n  \
                     --listen <addr>      监听地址（默认 0.0.0.0:4568，或 ARCPI_RELAY_LISTEN）\n  \
                     --access-key <key>   可选访问密钥（或 ARCPI_RELAY_KEY）"
                );
                return;
            }
            other => {
                eprintln!("未知参数：{other}");
                std::process::exit(2);
            }
        }
    }

    let bind_addr: SocketAddr = match listen.parse() {
        Ok(addr) => addr,
        Err(err) => {
            eprintln!("监听地址非法（{listen}）：{err}");
            std::process::exit(2);
        }
    };

    let auth_state = if access_key.is_some() {
        "已启用访问密钥鉴权"
    } else {
        "未设置访问密钥（建议公网部署时通过 --access-key 设置）"
    };
    let server = match RelayServer::start(RelayServerConfig {
        bind_addr,
        access_key,
    }) {
        Ok(srv) => srv,
        Err(err) => {
            eprintln!("启动失败：{}", err.message);
            std::process::exit(1);
        }
    };
    println!(
        "arcpi-relay 已启动，监听 http://{}（{}）",
        server.local_addr(),
        auth_state
    );
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}
