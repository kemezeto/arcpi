//! `arcpi-hostd`：面向 WSL2 / Linux / macOS / 无头服务器的 ArcPi 加密宿主守护进程。
//!
//! 暴露与桌面端完全一致的 `arcpi-host` + `arcpi-remote` Noise 协议，
//! Windows / macOS 桌面端可在「设置 › 远程控制 › 已连接的远程主机」直接粘贴配对链接接入。

mod runtime;

use std::io::{self, BufRead, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use arcpi_contract::{AgentEvent, AgentKind, AppError, AppErrorCode, AppResult};
use arcpi_core::{AppCore, PairedDeviceRecord};
use arcpi_host::{
    dispatch_rpc, ensure_space_and_profile_for, AgentRuntime, ClaudeLiveStore, HostContext,
    RemoteRequestQueue, RemoteRequestSender,
};
use arcpi_remote::{
    encode_pairing_link, ChannelKeyPair, DeviceChangeHook, DeviceRegistry, EventHub, HostHandler,
    PairedDevice, PairingPayload, PairingPolicy, PairingRegistry, RemoteServer, RemoteServerConfig,
    DEFAULT_MAX_CONNECTIONS,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use runtime::HeadlessRuntime;
use serde_json::Value;

const DEFAULT_BIND_ADDR: &str = "127.0.0.1:4567";
const LOOP_TICK_MS: u64 = 25;

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliArgs {
    bind: SocketAddr,
    host_name: String,
    data_dir: PathBuf,
    spaces: Vec<PathBuf>,
    relay_url: Option<String>,
    relay_key: Option<String>,
    pairing_file: Option<PathBuf>,
    auto_approve_pairing: bool,
    show_help: bool,
}

impl Default for CliArgs {
    fn default() -> Self {
        Self {
            bind: DEFAULT_BIND_ADDR.parse().expect("valid default bind"),
            host_name: default_host_name(),
            data_dir: default_data_dir(),
            spaces: Vec::new(),
            relay_url: None,
            relay_key: None,
            pairing_file: None,
            auto_approve_pairing: false,
            show_help: false,
        }
    }
}

fn default_host_name() -> String {
    std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "ArcPi Host".to_owned())
}

fn default_data_dir() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let p = PathBuf::from(local).join("ArcPi").join("hostd");
        if !p.as_os_str().is_empty() {
            return p;
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let p = PathBuf::from(home).join(".arcpi-hostd");
        if !p.as_os_str().is_empty() {
            return p;
        }
    }
    PathBuf::from(".arcpi-hostd")
}

fn parse_args<I>(args: I) -> Result<CliArgs, String>
where
    I: IntoIterator<Item = String>,
{
    let mut cfg = CliArgs::default();
    let mut iter = args.into_iter().peekable();
    if iter.peek().is_some_and(|s| s == "serve") {
        let _ = iter.next();
    }
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                cfg.show_help = true;
                return Ok(cfg);
            }
            "--bind" => {
                let raw = iter
                    .next()
                    .ok_or_else(|| "--bind 需要一个监听地址（如 127.0.0.1:4567）".to_owned())?;
                cfg.bind = raw
                    .parse::<SocketAddr>()
                    .map_err(|err| format!("无效监听地址 `{raw}`：{err}"))?;
            }
            "--name" => {
                let name = iter
                    .next()
                    .ok_or_else(|| "--name 需要主机展示名称".to_owned())?;
                let trimmed = name.trim();
                if trimmed.is_empty() {
                    return Err("--name 不能为空".to_owned());
                }
                cfg.host_name = trimmed.to_owned();
            }
            "--data-dir" => {
                let raw = iter
                    .next()
                    .ok_or_else(|| "--data-dir 需要目录路径".to_owned())?;
                cfg.data_dir = PathBuf::from(raw);
            }
            "--space" => {
                let raw = iter
                    .next()
                    .ok_or_else(|| "--space 需要工作空间目录路径".to_owned())?;
                cfg.spaces.push(PathBuf::from(raw));
            }
            "--relay" => {
                let raw = iter
                    .next()
                    .ok_or_else(|| "--relay 需要中继服务器 URL".to_owned())?;
                let trimmed = raw.trim();
                if !trimmed.is_empty() {
                    cfg.relay_url = Some(trimmed.to_owned());
                }
            }
            "--relay-key" => {
                let raw = iter
                    .next()
                    .ok_or_else(|| "--relay-key 需要中继访问密钥".to_owned())?;
                let trimmed = raw.trim();
                if !trimmed.is_empty() {
                    cfg.relay_key = Some(trimmed.to_owned());
                }
            }
            "--pairing-file" => {
                let raw = iter
                    .next()
                    .ok_or_else(|| "--pairing-file 需要输出文件路径".to_owned())?;
                cfg.pairing_file = Some(PathBuf::from(raw));
            }
            "--auto-approve-pairing" => {
                cfg.auto_approve_pairing = true;
            }
            other => {
                return Err(format!("未知参数：{other}（使用 --help 查看用法）"));
            }
        }
    }
    Ok(cfg)
}

fn print_help() {
    println!(
        "arcpi-hostd — ArcPi 无头宿主守护进程（WSL2 / Linux / 服务器）

用法:
  arcpi-hostd [serve] [选项]

选项:
  --bind <ip:port>           监听地址（默认 {DEFAULT_BIND_ADDR}）
  --name <主机名>            对外展示的主机名（默认系统主机名）
  --data-dir <目录>          数据与 SQLite 目录（默认 ~/.arcpi-hostd）
  --space <目录>             启动时登记的工作空间目录（可重复传入）
  --relay <url>              可选自托管零知识中继地址
  --relay-key <key>          可选中继访问密钥
  --pairing-file <路径>      将一次性配对链接写入指定文件（供本地启动器读取）
  --auto-approve-pairing     自动确认一次性配对请求（仅建议本地 WSL / 受控内网）
  -h, --help                 显示此帮助"
    );
}

struct QueueHostHandler {
    sender: RemoteRequestSender,
}

impl HostHandler for QueueHostHandler {
    fn handle_request(&self, method: &str, params: Value) -> AppResult<Value> {
        self.sender.submit(method, params)
    }
}

struct AutoApprovePairing;

impl PairingPolicy for AutoApprovePairing {
    fn confirm_pairing(&self, device_name: &str, verification_code: &str) -> bool {
        tracing::info!(
            device = device_name,
            code = verification_code,
            "auto-approved pairing request"
        );
        true
    }
}

struct StdinPairingPolicy;

impl PairingPolicy for StdinPairingPolicy {
    fn confirm_pairing(&self, device_name: &str, verification_code: &str) -> bool {
        eprint!(
            "\n收到设备 `{device_name}` 的配对请求，校验码：{verification_code}\n是否允许配对？[y/N] "
        );
        let _ = io::stderr().flush();
        let mut line = String::new();
        if io::stdin().lock().read_line(&mut line).is_err() {
            return false;
        }
        matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
    }
}

fn load_or_init_identity(core: &mut AppCore) -> AppResult<(ChannelKeyPair, Vec<PairedDevice>)> {
    let host_keys = match core.load_remote_identity()? {
        Some(record) => {
            let public = URL_SAFE_NO_PAD
                .decode(record.public_key.trim())
                .map_err(|err| hostd_error(format!("主机公钥 Base64URL 非法：{err}")))?;
            let private = URL_SAFE_NO_PAD
                .decode(record.private_key.trim())
                .map_err(|err| hostd_error(format!("主机私钥 Base64URL 非法：{err}")))?;
            ChannelKeyPair::from_parts(&private, &public)?
        }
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
    Ok((host_keys, devices))
}

fn register_initial_spaces(core: &mut AppCore, spaces: &[PathBuf]) {
    for raw in spaces {
        let dir = raw.to_string_lossy().into_owned();
        if dir.trim().is_empty() {
            continue;
        }
        let name = raw
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("space");
        if let Err(err) = ensure_space_and_profile_for(core, AgentKind::Claude, &dir, name) {
            tracing::warn!(space = %dir, error = %err.message, "register initial space failed");
        }
    }
}

struct RunningDaemon {
    server: RemoteServer,
    pairing_link: String,
    short_code: String,
    host_id: String,
    requests: RemoteRequestQueue,
    device_rx: Receiver<Vec<PairedDevice>>,
    event_hub: Arc<EventHub>,
}

fn start_daemon(
    core: &mut AppCore,
    args: &CliArgs,
    pairing_policy: Arc<dyn PairingPolicy>,
) -> AppResult<RunningDaemon> {
    let (host_keys, paired_devices) = load_or_init_identity(core)?;
    register_initial_spaces(core, &args.spaces);
    let devices = DeviceRegistry::from_paired_devices(paired_devices)?;
    let mut pairing = PairingRegistry::new();
    let offer = pairing.issue(now_unix_ms())?;
    let requests = RemoteRequestQueue::new();
    let request_sender = requests.sender();
    let event_hub = Arc::new(EventHub::new());
    let (device_tx, device_rx) = mpsc::channel::<Vec<PairedDevice>>();
    let hook: DeviceChangeHook = Arc::new(move |updated| {
        let _ = device_tx.send(updated);
    });
    let host_id = URL_SAFE_NO_PAD.encode(host_keys.public_key());

    let server = RemoteServer::start(RemoteServerConfig {
        bind_addr: args.bind,
        host_keys: host_keys.clone(),
        host_name: args.host_name.clone(),
        host_version: env!("CARGO_PKG_VERSION").to_owned(),
        direct_addresses: Vec::new(),
        devices,
        pairing,
        pairing_policy,
        host_handler: Arc::new(QueueHostHandler {
            sender: request_sender,
        }),
        event_hub: Arc::clone(&event_hub),
        device_change_hook: Some(hook),
        max_connections: DEFAULT_MAX_CONNECTIONS,
        handshake_timeout: Duration::from_secs(10),
        relay_url: args.relay_url.clone(),
        relay_access_key: args.relay_key.clone(),
    })?;

    let mut payload = PairingPayload::new(
        host_keys.public_key(),
        args.host_name.clone(),
        vec![server.local_addr().to_string()],
        &offer.secret,
        offer.expires_at_ms,
    )?;
    payload.relay = args.relay_url.clone();
    let pairing_link = encode_pairing_link(&payload)?;

    Ok(RunningDaemon {
        server,
        pairing_link,
        short_code: offer.code,
        host_id,
        requests,
        device_rx,
        event_hub,
    })
}

fn step_daemon(
    core: &mut AppCore,
    runtime: &mut HeadlessRuntime,
    store: &mut ClaudeLiveStore,
    daemon: &RunningDaemon,
) {
    while let Some(mut cmd) = daemon.requests.try_recv() {
        let mut ctx = HostContext {
            core,
            runtime,
            store,
        };
        let params = std::mem::take(&mut cmd.params);
        let result = dispatch_rpc(&mut ctx, &cmd.method, params);
        cmd.respond(result);
    }

    let now = Instant::now();
    for env in runtime.drain_events() {
        let exited = matches!(env.event, AgentEvent::ProcessExited { .. });
        if let Err(err) = store.on_agent_event(core, &env.session_id, &env.event, now) {
            tracing::warn!(
                error = %err.message,
                session = %env.session_id,
                "persist headless agent event failed"
            );
        }
        let _ = daemon.event_hub.publish(env.clone());
        if exited {
            runtime.stop_session(&env.session_id);
        }
    }
    if let Err(err) = store.flush_due(core, now) {
        tracing::warn!(error = %err.message, "flush headless assistant draft failed");
    }
    while let Ok(devices) = daemon.device_rx.try_recv() {
        let records: Vec<PairedDeviceRecord> = devices
            .into_iter()
            .map(|d| PairedDeviceRecord {
                id: d.id,
                name: d.name,
                public_key: d.public_key,
                added_at: d.added_at_ms,
            })
            .collect();
        if let Err(err) = core.replace_paired_devices(&records) {
            tracing::warn!(error = %err.message, "persist headless paired devices failed");
        }
    }
}

fn write_pairing_file(path: &Path, link: &str) -> AppResult<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|err| {
            hostd_error(format!("创建配对文件目录失败 {}：{err}", parent.display()))
        })?;
    }
    std::fs::write(path, link)
        .map_err(|err| hostd_error(format!("写入配对文件失败 {}：{err}", path.display())))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn ensure_parent_dir(path: &Path) -> AppResult<()> {
    std::fs::create_dir_all(path)
        .map_err(|err| hostd_error(format!("创建数据目录失败 {}：{err}", path.display())))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

fn hostd_error(message: impl Into<String>) -> AppError {
    AppError::new(AppErrorCode::AdapterProtocolError, message)
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args = match parse_args(std::env::args().skip(1)) {
        Ok(cfg) => cfg,
        Err(msg) => {
            eprintln!("参数错误：{msg}");
            std::process::exit(2);
        }
    };
    if args.show_help {
        print_help();
        return;
    }

    if let Err(err) = ensure_parent_dir(&args.data_dir) {
        eprintln!("初始化失败：{}", err.message);
        std::process::exit(1);
    }
    let db_path = args.data_dir.join("arcpi-hostd.sqlite");
    let mut core = match AppCore::open(&db_path) {
        Ok((core, _recovery)) => core,
        Err(err) => {
            eprintln!("打开数据库失败：{}", err.message);
            std::process::exit(1);
        }
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&db_path, std::fs::Permissions::from_mode(0o600));
    }

    let policy: Arc<dyn PairingPolicy> = if args.auto_approve_pairing {
        Arc::new(AutoApprovePairing)
    } else {
        Arc::new(StdinPairingPolicy)
    };
    let daemon = match start_daemon(&mut core, &args, policy) {
        Ok(daemon) => daemon,
        Err(err) => {
            eprintln!("启动 arcpi-hostd 失败：{}", err.message);
            std::process::exit(1);
        }
    };

    if let Some(ref pairing_file) = args.pairing_file {
        if let Err(err) = write_pairing_file(pairing_file, &daemon.pairing_link) {
            tracing::warn!(
                path = %pairing_file.display(),
                error = %err.message,
                "write pairing file failed"
            );
        }
    }

    println!("arcpi-hostd 已启动");
    println!("  主机名:   {}", args.host_name);
    println!("  主机 ID:  {}", daemon.host_id);
    println!("  监听地址: {}", daemon.server.local_addr());
    println!("  数据目录: {}", args.data_dir.display());
    println!("  配对短码: {}", daemon.short_code);
    println!("  配对链接: {}", daemon.pairing_link);
    println!("请在桌面 ArcPi「设置 › 远程控制 › 已连接的远程主机」粘贴上方配对链接接入。");
    let _ = io::stdout().flush();

    let mut runtime = HeadlessRuntime::new();
    let mut store = ClaudeLiveStore::new();
    let stop = Arc::new(AtomicBool::new(false));
    while !stop.load(Ordering::SeqCst) {
        step_daemon(&mut core, &mut runtime, &mut store, &daemon);
        thread::sleep(Duration::from_millis(LOOP_TICK_MS));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcpi_remote::{RemoteClientConfig, RemotePeerClient};
    use serde_json::json;

    #[test]
    fn cli_args_parses_bind_spaces_relay_and_auto_approve() {
        let parsed = parse_args(
            [
                "serve",
                "--bind",
                "0.0.0.0:5678",
                "--name",
                "WSL-Ubuntu",
                "--data-dir",
                "/tmp/hostd",
                "--space",
                "/home/dev/app1",
                "--space",
                "/home/dev/app2",
                "--relay",
                "http://127.0.0.1:4568",
                "--relay-key",
                "secret-key",
                "--pairing-file",
                "/tmp/hostd/pairing.txt",
                "--auto-approve-pairing",
            ]
            .into_iter()
            .map(str::to_owned),
        )
        .expect("parse args");
        assert_eq!(parsed.bind, "0.0.0.0:5678".parse().expect("addr"));
        assert_eq!(parsed.host_name, "WSL-Ubuntu");
        assert_eq!(parsed.data_dir, PathBuf::from("/tmp/hostd"));
        assert_eq!(parsed.spaces.len(), 2);
        assert_eq!(parsed.relay_url.as_deref(), Some("http://127.0.0.1:4568"));
        assert_eq!(parsed.relay_key.as_deref(), Some("secret-key"));
        assert_eq!(
            parsed.pairing_file,
            Some(PathBuf::from("/tmp/hostd/pairing.txt"))
        );
        assert!(parsed.auto_approve_pairing);
    }

    #[test]
    fn ac_hostd_loopback_pair_lists_registered_space_and_creates_session() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let space_dir = std::env::temp_dir().to_string_lossy().into_owned();
        let args = CliArgs {
            bind: "127.0.0.1:0".parse().expect("bind"),
            host_name: "WSL-Test".to_owned(),
            data_dir: std::env::temp_dir(),
            spaces: vec![PathBuf::from(&space_dir)],
            relay_url: None,
            relay_key: None,
            pairing_file: None,
            auto_approve_pairing: true,
            show_help: false,
        };
        let daemon = start_daemon(&mut core, &args, Arc::new(AutoApprovePairing)).expect("daemon");
        let link = daemon.pairing_link.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_loop = Arc::clone(&stop);

        let worker = thread::spawn(move || {
            let mut runtime = HeadlessRuntime::new();
            let mut store = ClaudeLiveStore::new();
            while !stop_loop.load(Ordering::SeqCst) {
                step_daemon(&mut core, &mut runtime, &mut store, &daemon);
                thread::sleep(Duration::from_millis(10));
            }
            (core, daemon)
        });

        let client_keys = ChannelKeyPair::generate().expect("client keys");
        let cfg = RemoteClientConfig::new(client_keys, "Win-Desktop");
        let outcome = RemotePeerClient::pair_with_link(&link, cfg).expect("pair hostd");
        let info = outcome.client.host_info().expect("host.info");
        assert_eq!(info["name"], "WSL-Test");
        assert_eq!(info["os"], std::env::consts::OS);

        let spaces = outcome
            .client
            .request("spaces.list", json!({ "limit": 10 }))
            .expect("spaces.list");
        let space_arr = spaces["spaces"].as_array().expect("spaces array");
        assert_eq!(space_arr.len(), 1);
        assert_eq!(space_arr[0]["root_dir"], space_dir);

        let created = outcome
            .client
            .request(
                "sessions.create",
                json!({ "cwd": space_dir, "kind": "claude", "title": "原生WSL会话" }),
            )
            .expect("sessions.create");
        assert_eq!(created["title"], "原生WSL会话");

        let sessions = outcome
            .client
            .request("sessions.list", json!({ "archived": false }))
            .expect("sessions.list");
        assert_eq!(sessions["sessions"].as_array().expect("sessions").len(), 1);

        drop(outcome);
        stop.store(true, Ordering::SeqCst);
        let (core, _daemon) = worker.join().expect("join worker");
        assert_eq!(core.list_paired_devices().expect("devices").len(), 1);
    }
}
