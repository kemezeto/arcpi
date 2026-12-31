#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod platform;
mod remote;
mod remote_peers;
mod runtime;

use std::borrow::Cow;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use arcpi_contract::{AgentKind, AppResult, PermissionMode};
use arcpi_core::AppCore;
use arcpi_ui::{
    default_key_bindings, list_agent_assets, list_brand_assets, list_lucide_assets, list_os_assets,
    load_agent_asset, load_brand_asset, load_lucide_asset, load_os_asset, ArcPiShell,
};
use gpui::{
    prelude::*, px, size, App, AssetSource, Bounds, Result as GpuiResult, SharedString,
    TitlebarOptions, WindowBounds, WindowOptions,
};
use runtime::ProcessRuntimeBridge;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::EnvFilter;

const BRAND_LOGO_ASSET: &str = "brand/arcpi-logo.svg";
const BRAND_MARK_ASSET: &str = "brand/arcpi-mark.svg";
const BRAND_MARK_SMALL_ASSET: &str = "brand/arcpi-mark-small.svg";
const BRAND_BALL_OUTER_ASSET: &str = "brand/arcpi-ball-outer.svg";
const BRAND_BALL_INNER_ASSET: &str = "brand/arcpi-ball-inner.svg";
const BRAND_BALL_CORE_ASSET: &str = "brand/arcpi-ball-core.svg";
const BRAND_BALL_CORE_BASE_ASSET: &str = "brand/arcpi-ball-core-base.svg";
const BRAND_BALL_CORE_LIGHT_ASSET: &str = "brand/arcpi-ball-core-light.svg";
const BRAND_BALL_CORE_SHADOW_ASSET: &str = "brand/arcpi-ball-core-shadow.svg";
const BRAND_BALL_CORE_STROKE_ASSET: &str = "brand/arcpi-ball-core-stroke.svg";
const BRAND_LOGO_SVG: &[u8] = include_bytes!("../../../assets/arcpi-logo.svg");
const BRAND_MARK_SVG: &[u8] = include_bytes!("../../../assets/arcpi-mark.svg");
const BRAND_MARK_SMALL_SVG: &[u8] = include_bytes!("../../../assets/arcpi-mark-small.svg");
const BRAND_BALL_OUTER_SVG: &[u8] = include_bytes!("../../../assets/arcpi-ball-outer.svg");
const BRAND_BALL_INNER_SVG: &[u8] = include_bytes!("../../../assets/arcpi-ball-inner.svg");
const BRAND_BALL_CORE_SVG: &[u8] = include_bytes!("../../../assets/arcpi-ball-core.svg");
const BRAND_BALL_CORE_BASE_SVG: &[u8] = include_bytes!("../../../assets/arcpi-ball-core-base.svg");
const BRAND_BALL_CORE_LIGHT_SVG: &[u8] =
    include_bytes!("../../../assets/arcpi-ball-core-light.svg");
const BRAND_BALL_CORE_SHADOW_SVG: &[u8] =
    include_bytes!("../../../assets/arcpi-ball-core-shadow.svg");
const BRAND_BALL_CORE_STROKE_SVG: &[u8] =
    include_bytes!("../../../assets/arcpi-ball-core-stroke.svg");

const DEFAULT_WINDOW_WIDTH: f32 = 1240.0;
const DEFAULT_WINDOW_HEIGHT: f32 = 780.0;
/// 最小窗口尺寸：保证顶栏（48px）+ 输入框托盘（~182px）+ 最高弹窗（模型切换 ~396px）+ 净空完整显示不被裁切。
const MIN_WINDOW_WIDTH: f32 = 960.0;
const MIN_WINDOW_HEIGHT: f32 = 680.0;

struct ArcPiAssetSource;

impl AssetSource for ArcPiAssetSource {
    fn load(&self, path: &str) -> GpuiResult<Option<Cow<'static, [u8]>>> {
        match path {
            BRAND_LOGO_ASSET => Ok(Some(Cow::Borrowed(BRAND_LOGO_SVG))),
            BRAND_MARK_ASSET => Ok(Some(Cow::Borrowed(BRAND_MARK_SVG))),
            BRAND_MARK_SMALL_ASSET => Ok(Some(Cow::Borrowed(BRAND_MARK_SMALL_SVG))),
            BRAND_BALL_OUTER_ASSET => Ok(Some(Cow::Borrowed(BRAND_BALL_OUTER_SVG))),
            BRAND_BALL_INNER_ASSET => Ok(Some(Cow::Borrowed(BRAND_BALL_INNER_SVG))),
            BRAND_BALL_CORE_ASSET => Ok(Some(Cow::Borrowed(BRAND_BALL_CORE_SVG))),
            BRAND_BALL_CORE_BASE_ASSET => Ok(Some(Cow::Borrowed(BRAND_BALL_CORE_BASE_SVG))),
            BRAND_BALL_CORE_LIGHT_ASSET => Ok(Some(Cow::Borrowed(BRAND_BALL_CORE_LIGHT_SVG))),
            BRAND_BALL_CORE_SHADOW_ASSET => Ok(Some(Cow::Borrowed(BRAND_BALL_CORE_SHADOW_SVG))),
            BRAND_BALL_CORE_STROKE_ASSET => Ok(Some(Cow::Borrowed(BRAND_BALL_CORE_STROKE_SVG))),
            _ => Ok(load_lucide_asset(path)
                .or_else(|| load_agent_asset(path))
                .or_else(|| load_os_asset(path))
                .or_else(|| load_brand_asset(path))
                .map(Cow::Borrowed)),
        }
    }

    fn list(&self, path: &str) -> GpuiResult<Vec<SharedString>> {
        if path == "brand" || path == "brand/" {
            return Ok(vec![
                BRAND_LOGO_ASSET.into(),
                BRAND_MARK_ASSET.into(),
                BRAND_MARK_SMALL_ASSET.into(),
                BRAND_BALL_OUTER_ASSET.into(),
                BRAND_BALL_INNER_ASSET.into(),
                BRAND_BALL_CORE_ASSET.into(),
                BRAND_BALL_CORE_BASE_ASSET.into(),
                BRAND_BALL_CORE_LIGHT_ASSET.into(),
                BRAND_BALL_CORE_SHADOW_ASSET.into(),
                BRAND_BALL_CORE_STROKE_ASSET.into(),
            ]);
        }
        if path == "icons/lucide" || path == "icons/lucide/" {
            return Ok(list_lucide_assets().into_iter().map(Into::into).collect());
        }
        if path == "icons/agents" || path == "icons/agents/" {
            return Ok(list_agent_assets().into_iter().map(Into::into).collect());
        }
        if path == "icons/os" || path == "icons/os/" {
            return Ok(list_os_assets().into_iter().map(Into::into).collect());
        }
        if path == "icons/brands" || path == "icons/brands/" {
            return Ok(list_brand_assets().into_iter().map(Into::into).collect());
        }
        Ok(Vec::new())
    }
}

#[derive(Clone)]
struct SharedLogFile(Arc<Mutex<File>>);

struct LogFileHandle(Arc<Mutex<File>>);

impl Write for LogFileHandle {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let text = String::from_utf8_lossy(buf);
        let redacted = redact_sensitive(&text);
        let mut file = self
            .0
            .lock()
            .map_err(|_| io::Error::other("log lock poisoned"))?;
        file.write_all(redacted.as_bytes())?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut file = self
            .0
            .lock()
            .map_err(|_| io::Error::other("log lock poisoned"))?;
        file.flush()
    }
}

impl<'a> MakeWriter<'a> for SharedLogFile {
    type Writer = LogFileHandle;

    fn make_writer(&'a self) -> Self::Writer {
        LogFileHandle(Arc::clone(&self.0))
    }
}

/// P9 日志脱敏：对常见令牌与敏感键值进行兜底遮蔽。
pub fn redact_sensitive(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let lower: Vec<char> = input.to_ascii_lowercase().chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    let starts = |i: usize, needle: &str| -> bool {
        let n: Vec<char> = needle.chars().collect();
        i + n.len() <= chars.len() && (0..n.len()).all(|k| lower[i + k] == n[k])
    };
    while i < chars.len() {
        if starts(i, "bearer ") {
            for c in &chars[i..i + 7] {
                out.push(*c);
            }
            i += 7;
            while i < chars.len() && chars[i].is_whitespace() {
                out.push(chars[i]);
                i += 1;
            }
            let start = i;
            while i < chars.len()
                && !chars[i].is_whitespace()
                && !matches!(chars[i], '"' | '\'' | ',' | '}' | ']')
            {
                i += 1;
            }
            if i > start {
                out.push_str("[REDACTED]");
            }
            continue;
        }
        let prefixes = ["sk-", "ghp_", "gho_", "github_pat_", "xoxb-"];
        if let Some(prefix) = prefixes.iter().find(|prefix| starts(i, prefix)) {
            let boundary_ok = i == 0
                || !(chars[i - 1].is_ascii_alphanumeric() || matches!(chars[i - 1], '_' | '-'));
            if boundary_ok {
                let prefix_len = prefix.chars().count();
                let mut j = i + prefix_len;
                while j < chars.len()
                    && (chars[j].is_ascii_alphanumeric() || matches!(chars[j], '_' | '-'))
                {
                    j += 1;
                }
                if j - i >= prefix_len + 4 {
                    out.push_str("[REDACTED]");
                    i = j;
                    continue;
                }
            }
        }
        let keys = [
            "api_key",
            "apikey",
            "access_token",
            "authorization",
            "password",
            "secret",
            "token",
        ];
        if let Some(key) = keys.iter().find(|key| starts(i, key)) {
            let boundary_ok =
                i == 0 || !(chars[i - 1].is_ascii_alphanumeric() || chars[i - 1] == '_');
            let key_len = key.chars().count();
            if boundary_ok
                && (i + key_len == chars.len()
                    || !(chars[i + key_len].is_ascii_alphanumeric() || chars[i + key_len] == '_'))
            {
                for c in &chars[i..i + key_len] {
                    out.push(*c);
                }
                let mut probe = i + key_len;
                let mut between = String::new();
                while probe < chars.len() && (matches!(chars[probe], '"' | '\'' | ' ' | '\t')) {
                    between.push(chars[probe]);
                    probe += 1;
                }
                if probe < chars.len() && matches!(chars[probe], ':' | '=') {
                    between.push(chars[probe]);
                    probe += 1;
                    while probe < chars.len() && matches!(chars[probe], ' ' | '\t') {
                        between.push(chars[probe]);
                        probe += 1;
                    }
                    out.push_str(&between);
                    let quote = if probe < chars.len() && matches!(chars[probe], '"' | '\'') {
                        let q = chars[probe];
                        out.push(q);
                        probe += 1;
                        Some(q)
                    } else {
                        None
                    };
                    let value_start = probe;
                    match quote {
                        Some(q) => {
                            while probe < chars.len() && chars[probe] != q {
                                probe += 1;
                            }
                        }
                        None => {
                            while probe < chars.len()
                                && !chars[probe].is_whitespace()
                                && !matches!(chars[probe], ',' | '&' | '}' | ']' | ';')
                            {
                                probe += 1;
                            }
                        }
                    }
                    if probe > value_start {
                        out.push_str("[REDACTED]");
                    }
                    if let Some(q) = quote {
                        if probe < chars.len() && chars[probe] == q {
                            out.push(q);
                            probe += 1;
                        }
                    }
                    i = probe;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn format_crash_record(timestamp_ms: u128, message: &str) -> String {
    format!("[{timestamp_ms}] {}\n", redact_sensitive(message))
}

fn append_crash_record(message: &str) {
    let Some(path) = log_file_path().map(|p| p.with_file_name("crash.log")) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let _ = file.write_all(format_crash_record(ts, message).as_bytes());
        let _ = file.flush();
    }
}

fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info.to_string();
        append_crash_record(&message);
        previous(info);
    }));
}

/// 解析数据库与日志路径：若可执行文件同级存在 `data/` 目录则启用便携模式，
/// 否则沿用 `%LOCALAPPDATA%\ArcPi\`（缺失时回退临时目录）。
fn resolve_app_paths(exe_path: Option<&Path>, local_app_data: Option<&Path>) -> (PathBuf, PathBuf) {
    if let Some(portable_data) = exe_path
        .and_then(Path::parent)
        .map(|dir| dir.join("data"))
        .filter(|dir| dir.is_dir())
    {
        return (
            portable_data.join("arcpi.db"),
            portable_data.join("logs").join("arcpi.log"),
        );
    }
    let base = local_app_data
        .map(Path::to_path_buf)
        .unwrap_or_else(std::env::temp_dir);
    let root = base.join("ArcPi");
    (
        root.join("data").join("arcpi.db"),
        root.join("logs").join("arcpi.log"),
    )
}

/// 解析命令行首个位置目录参数（如 `arcpi .`），支持本机目录与 WSL UNC 路径。
fn parse_startup_project_arg<I>(args: I, cwd: Option<&Path>) -> Option<PathBuf>
where
    I: IntoIterator<Item = String>,
{
    for arg in args.into_iter().skip(1) {
        if arg.starts_with('-') {
            continue;
        }
        let trimmed = arg.trim();
        if trimmed.is_empty() {
            continue;
        }
        if arcpi_contract::parse_wsl_unc_path(trimmed).is_some() {
            return Some(PathBuf::from(trimmed));
        }
        let raw_path = PathBuf::from(trimmed);
        let candidate = if raw_path.is_absolute() {
            raw_path
        } else {
            cwd.map(|base| base.join(&raw_path)).unwrap_or(raw_path)
        };
        if candidate.is_dir() {
            let resolved = candidate.canonicalize().unwrap_or(candidate);
            let cleaned =
                arcpi_contract::strip_windows_extended_prefix(&resolved.to_string_lossy());
            return Some(PathBuf::from(cleaned));
        }
        return None;
    }
    None
}

fn log_file_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok();
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let (_, log_path) = resolve_app_paths(exe.as_deref(), local_app_data.as_deref());
    Some(log_path)
}

fn open_log_file(path: &std::path::Path) -> io::Result<File> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
    if let Ok(meta) = std::fs::metadata(path) {
        if meta.len() >= MAX_LOG_BYTES {
            let rotated = path.with_extension("log.1");
            let _ = std::fs::remove_file(&rotated);
            let _ = std::fs::rename(path, rotated);
        }
    }
    OpenOptions::new().create(true).append(true).open(path)
}

fn init_logging() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    if let Some(path) = log_file_path() {
        if let Ok(file) = open_log_file(&path) {
            let writer = SharedLogFile(Arc::new(Mutex::new(file)));
            tracing_subscriber::fmt()
                .json()
                .with_env_filter(filter)
                .with_writer(writer)
                .init();
            return;
        }
    }
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(filter)
        .init();
}

fn default_db_path() -> PathBuf {
    let exe = std::env::current_exe().ok();
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let (db_path, _) = resolve_app_paths(exe.as_deref(), local_app_data.as_deref());
    db_path
}

fn seed_default_profiles(core: &mut AppCore) -> AppResult<()> {
    if !core.list_profiles(1)?.is_empty() {
        return Ok(());
    }
    let defaults = [
        (AgentKind::Claude, "Claude Code", "claude"),
        (AgentKind::Codex, "Codex", "codex"),
        (AgentKind::Pi, "Pi", "pi"),
    ];
    for (kind, name, exec) in defaults {
        core.create_profile(kind, name, exec, None, PermissionMode::Manual, Vec::new())?;
    }
    tracing::info!("seeded default agent profiles with manual permission mode");
    Ok(())
}

fn bootstrap_core() -> AppResult<AppCore> {
    let db_path = default_db_path();
    let (mut core, recovered) = AppCore::open(&db_path)?;
    seed_default_profiles(&mut core)?;
    let integrity = core
        .integrity_check()
        .unwrap_or_else(|err| format!("error: {}", err.message));
    if let Err(err) = core.checkpoint_wal() {
        tracing::warn!(error = %err.message, "startup wal checkpoint failed");
    }
    tracing::info!(
        db = %db_path.display(),
        recovered_sessions = recovered.recovered_sessions,
        cancelled_approvals = recovered.cancelled_approvals,
        cancelled_tool_calls = recovered.cancelled_tool_calls,
        interrupted_messages = recovered.interrupted_messages,
        integrity = %integrity,
        ui_ready = arcpi_ui::UI_MODULE_READY,
        "arcpi core bootstrap complete"
    );
    Ok(core)
}

fn launch_window(
    core: AppCore,
    remote_init: remote::RemoteIdentityInit,
    startup_project: Option<PathBuf>,
) {
    let mut core_slot = Some(core);
    let mut remote_slot = Some(remote_init);
    let mut startup_project_slot = startup_project;
    gpui_platform::application()
        .with_assets(ArcPiAssetSource)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            cx.bind_keys(default_key_bindings());
            let bounds = Bounds::centered(
                None,
                size(px(DEFAULT_WINDOW_WIDTH), px(DEFAULT_WINDOW_HEIGHT)),
                cx,
            );
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(MIN_WINDOW_WIDTH), px(MIN_WINDOW_HEIGHT))),
                titlebar: Some(TitlebarOptions {
                    title: Some("ArcPi".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                ..Default::default()
            };
            let Some(core) = core_slot.take() else {
                return;
            };
            let Some(remote_init) = remote_slot.take() else {
                return;
            };
            let startup_project = startup_project_slot.take();
            let open_task = cx.open_window(options, move |window, cx| {
                let focus = cx.focus_handle();
                focus.focus(window, cx);
                let runtime = Box::new(ProcessRuntimeBridge::new());
                let remote_queue = arcpi_host::RemoteRequestQueue::new();
                let request_sender = remote_queue.sender();
                let event_hub = Arc::new(arcpi_remote::EventHub::new());
                let bridge = arcpi_host::RemoteHostBridge {
                    requests: remote_queue,
                    events: Arc::new(remote::EventHubSink::new(Arc::clone(&event_hub))),
                };
                let peer_keys = remote_init.host_keys.clone();
                let controller: Box<dyn arcpi_host::RemoteAccessController> =
                    Box::new(remote::RemoteAccessRuntime::new(
                        remote_init,
                        request_sender,
                        event_hub,
                        remote::DEFAULT_REMOTE_PORT,
                    ));
                let peer_manager: Box<dyn arcpi_host::RemotePeerManager> =
                    Box::new(remote_peers::RemotePeerRuntime::new(peer_keys));
                let shell_view = cx.new(move |cx| {
                    let mut shell = ArcPiShell::new(core, runtime, focus, cx);
                    shell.attach_remote_bridge(bridge);
                    shell.attach_remote_access(controller);
                    shell.attach_remote_peers(peer_manager);
                    if let Some(dir) = startup_project.as_deref() {
                        shell.open_startup_project_path(dir, cx);
                    }
                    shell
                });
                cx.new(|cx| gpui_component::Root::new(shell_view, window, cx))
            });
            cx.spawn(async move |cx| {
                if let Err(err) = open_task.await {
                    tracing::error!(error = %err, "failed to open ArcPi main window");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
            cx.activate(true);
        });
}

fn main() {
    init_logging();
    install_panic_hook();
    let args: Vec<String> = std::env::args().collect();
    let smoke_exit = args.iter().any(|arg| arg == "--smoke-exit");
    let startup_project = parse_startup_project_arg(args, std::env::current_dir().ok().as_deref());

    let mut core = match bootstrap_core() {
        Ok(core) => core,
        Err(err) => {
            tracing::error!(code = ?err.code, message = %err.message, "arcpi startup failed");
            std::process::exit(1);
        }
    };

    if smoke_exit {
        tracing::info!("smoke-exit flag set; skipping GUI event loop");
        return;
    }

    let remote_init = match remote::load_remote_state(&mut core) {
        Ok(init) => init,
        Err(err) => {
            tracing::error!(code = ?err.code, message = %err.message, "arcpi remote bootstrap failed");
            std::process::exit(1);
        }
    };
    launch_window(core, remote_init, startup_project);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brand_assets_load_as_flat_vector_svgs() {
        let source = ArcPiAssetSource;
        for asset in [BRAND_LOGO_ASSET, BRAND_MARK_ASSET, BRAND_MARK_SMALL_ASSET] {
            let bytes = source
                .load(asset)
                .expect("asset load should succeed")
                .expect("brand asset must exist");
            let svg = std::str::from_utf8(&bytes).expect("brand svg must be valid utf-8");
            assert!(svg.contains("<svg"), "{asset} missing <svg> root");
            assert!(
                svg.contains("fill=\"#4E7B67\""),
                "{asset} missing swift color"
            );
            assert!(
                svg.contains("fill=\"#E8BD58\""),
                "{asset} missing moon color"
            );
            assert!(
                !svg.contains("Gradient"),
                "{asset} must not contain gradients"
            );
            assert!(
                !svg.contains("clipPath"),
                "{asset} must not contain clipPath"
            );
        }
        let small_bytes = source
            .load(BRAND_MARK_SMALL_ASSET)
            .expect("small brand mark load should succeed")
            .expect("small brand mark must exist");
        let small_svg = std::str::from_utf8(&small_bytes).expect("valid utf-8");
        assert!(small_svg.contains("width=\"24\" height=\"24\""));
        let listed = source.list("brand").expect("brand list should succeed");
        for asset in [
            BRAND_BALL_OUTER_ASSET,
            BRAND_BALL_INNER_ASSET,
            BRAND_BALL_CORE_ASSET,
            BRAND_BALL_CORE_BASE_ASSET,
            BRAND_BALL_CORE_LIGHT_ASSET,
            BRAND_BALL_CORE_SHADOW_ASSET,
            BRAND_BALL_CORE_STROKE_ASSET,
        ] {
            let bytes = source
                .load(asset)
                .expect("ball layer load should succeed")
                .expect("ball layer asset must exist");
            let svg = std::str::from_utf8(&bytes).expect("ball layer svg must be valid utf-8");
            assert!(svg.contains("<svg"), "{asset} missing <svg> root");
            assert!(
                !svg.contains("Gradient"),
                "{asset} must not contain gradients"
            );
            assert!(
                listed.iter().any(|item| item.as_ref() == asset),
                "{asset} missing from brand listing"
            );
        }
        assert_eq!(listed.len(), 10);
        let lucide_list = source
            .list("icons/lucide")
            .expect("lucide list should succeed");
        assert_eq!(lucide_list.len(), 60);
        let os_list = source.list("icons/os").expect("os list should succeed");
        assert_eq!(os_list.len(), 2);
        let agent_list = source
            .list("icons/agents")
            .expect("agent list should succeed");
        assert_eq!(agent_list.len(), 4);
        for path in [
            "icons/agents/claude.svg",
            "icons/agents/codex.svg",
            "icons/agents/pi.svg",
            "icons/agents/pi-color.svg",
        ] {
            assert!(
                source
                    .load(path)
                    .expect("agent load should succeed")
                    .is_some(),
                "{path} must resolve from ArcPiAssetSource"
            );
        }
        let win_bytes = source
            .load("icons/os/windows.svg")
            .expect("os load should succeed")
            .expect("windows icon must exist");
        let win_svg = std::str::from_utf8(&win_bytes).expect("os svg must be valid utf-8");
        assert!(win_svg.contains("#F1511B") && win_svg.contains("#00ADEF"));
        let linux_bytes = source
            .load("icons/os/linux.svg")
            .expect("os load should succeed")
            .expect("linux icon must exist");
        let linux_svg = std::str::from_utf8(&linux_bytes).expect("os svg must be valid utf-8");
        assert!(linux_svg.contains("linearGradient"));
        for path in ["icons/lucide/house.svg", "icons/lucide/terminal.svg"] {
            let bytes = source
                .load(path)
                .expect("lucide load should succeed")
                .expect("on-demand lucide icon must exist");
            let svg = std::str::from_utf8(&bytes).expect("lucide svg must be valid utf-8");
            assert!(
                svg.contains("currentColor")
                    && svg.contains("stroke-width=\"1.75\"")
                    && svg.contains("stroke-linecap=\"round\"")
                    && svg.contains("stroke-linejoin=\"round\""),
                "{path} must use thesvg soft-round 1.75 stroke-width with currentColor"
            );
        }
        assert!(source
            .load("icons/lucide/not-included.svg")
            .expect("unknown lucide asset should not error")
            .is_none());
        assert!(source
            .load("brand/missing.svg")
            .expect("unknown asset should not error")
            .is_none());
    }

    #[test]
    fn window_min_size_fits_layout_and_tallest_popover() {
        const {
            assert!(DEFAULT_WINDOW_WIDTH >= MIN_WINDOW_WIDTH);
            assert!(DEFAULT_WINDOW_HEIGHT >= MIN_WINDOW_HEIGHT);
            // 48 顶栏 + 12 顶边距 + 396 模型弹窗 + 12 间隙 + 182 输入托盘区 = 650
            assert!(MIN_WINDOW_HEIGHT >= 650.0);
            assert!(MIN_WINDOW_WIDTH >= 900.0);
        }
    }

    #[test]
    fn default_db_path_uses_app_data_layout_or_temp_fallback() {
        let path = default_db_path();
        assert!(path.ends_with("ArcPi/data/arcpi.db") || path.ends_with(r"ArcPi\data\arcpi.db"));
        if std::env::var_os("LOCALAPPDATA").is_none() {
            assert!(path.starts_with(std::env::temp_dir()));
        }
    }

    #[test]
    fn log_redaction_masks_tokens_and_sensitive_keys() {
        let raw =
            r#"{"api_key":"sk-abcdef123456","authorization":"Bearer abc.def.ghi","msg":"ok"}"#;
        let clean = redact_sensitive(raw);
        assert!(!clean.contains("sk-abcdef123456"));
        assert!(!clean.contains("abc.def.ghi"));
        assert!(clean.contains("[REDACTED]"));
        assert!(clean.contains("\"msg\":\"ok\""));

        let env = "password=hunter2 token: ghp_1234567890abcdef session=normal123";
        let clean_env = redact_sensitive(env);
        assert!(!clean_env.contains("hunter2"));
        assert!(!clean_env.contains("ghp_1234567890abcdef"));
        assert!(clean_env.contains("session=normal123"));
    }

    #[test]
    fn crash_record_is_redacted_and_newline_terminated() {
        let line = format_crash_record(123, "panicked with api_key=secret-value");
        assert!(line.starts_with("[123] "));
        assert!(line.ends_with('\n'));
        assert!(!line.contains("secret-value"));
        assert!(line.contains("[REDACTED]"));
    }

    #[test]
    fn installer_manifest_version_matches_cargo_package_version() {
        let iss = include_str!("../../../installer/arcpi.iss");
        let version = env!("CARGO_PKG_VERSION");
        assert!(iss.contains(&format!("#define AppVersion \"{version}\"")));
        assert!(iss.contains(&format!("VersionInfoProductVersion={version}")));
        let rc = include_str!("../arcpi.rc");
        assert!(rc.contains("VERSIONINFO"));
        assert!(
            rc.contains(&format!("VALUE \"ProductVersion\", \"{version}\"")),
            "rc: {rc}"
        );
    }

    #[test]
    fn resolve_app_paths_prefers_portable_data_dir_when_present() {
        let base = std::env::temp_dir().join(format!("arcpi-portable-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let portable_data = base.join("data");
        std::fs::create_dir_all(&portable_data).expect("create portable data dir");
        let fake_exe = base.join("arcpi.exe");
        let fallback_root = base.join("localappdata");

        let (db, log) = resolve_app_paths(Some(&fake_exe), Some(&fallback_root));
        assert_eq!(db, portable_data.join("arcpi.db"));
        assert_eq!(log, portable_data.join("logs").join("arcpi.log"));

        std::fs::remove_dir_all(&portable_data).expect("remove portable data dir");
        let (db_fallback, log_fallback) = resolve_app_paths(Some(&fake_exe), Some(&fallback_root));
        assert_eq!(
            db_fallback,
            fallback_root.join("ArcPi").join("data").join("arcpi.db")
        );
        assert_eq!(
            log_fallback,
            fallback_root.join("ArcPi").join("logs").join("arcpi.log")
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn parse_startup_project_arg_handles_flags_relative_dirs_and_wsl() {
        let base = std::env::temp_dir().join(format!("arcpi-cli-arg-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let sub = base.join("proj");
        std::fs::create_dir_all(&sub).expect("create temp project dir");

        let resolved = parse_startup_project_arg(
            vec![
                "arcpi.exe".to_owned(),
                "--smoke-exit".to_owned(),
                "proj".to_owned(),
            ],
            Some(&base),
        )
        .expect("relative existing dir should resolve");
        assert!(resolved.ends_with("proj"));

        assert!(parse_startup_project_arg(
            vec!["arcpi.exe".to_owned(), "does-not-exist".to_owned()],
            Some(&base),
        )
        .is_none());

        let wsl_arg = r"\\wsl.localhost\Ubuntu\home\dev\app";
        assert_eq!(
            parse_startup_project_arg(
                vec!["arcpi.exe".to_owned(), wsl_arg.to_owned()],
                Some(&base)
            ),
            Some(PathBuf::from(wsl_arg))
        );

        let _ = std::fs::remove_dir_all(&base);
    }
}
