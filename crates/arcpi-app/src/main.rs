mod platform;
mod runtime;

use std::borrow::Cow;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use arcpi_contract::{AgentKind, AppResult, PermissionMode};
use arcpi_core::AppCore;
use arcpi_ui::{
    default_key_bindings, list_agent_assets, list_lucide_assets, load_agent_asset,
    load_lucide_asset, ArcPiShell,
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
const BRAND_LOGO_SVG: &[u8] = include_bytes!("../../../assets/arcpi-logo.svg");
const BRAND_MARK_SVG: &[u8] = include_bytes!("../../../assets/arcpi-mark.svg");
const BRAND_MARK_SMALL_SVG: &[u8] = include_bytes!("../../../assets/arcpi-mark-small.svg");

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
            _ => Ok(load_lucide_asset(path)
                .or_else(|| load_agent_asset(path))
                .map(Cow::Borrowed)),
        }
    }

    fn list(&self, path: &str) -> GpuiResult<Vec<SharedString>> {
        if path == "brand" || path == "brand/" {
            return Ok(vec![
                BRAND_LOGO_ASSET.into(),
                BRAND_MARK_ASSET.into(),
                BRAND_MARK_SMALL_ASSET.into(),
            ]);
        }
        if path == "icons/lucide" || path == "icons/lucide/" {
            return Ok(list_lucide_assets().into_iter().map(Into::into).collect());
        }
        if path == "icons/agents" || path == "icons/agents/" {
            return Ok(list_agent_assets().into_iter().map(Into::into).collect());
        }
        Ok(Vec::new())
    }
}

#[derive(Clone)]
struct SharedLogFile(Arc<Mutex<File>>);

struct LogFileHandle(Arc<Mutex<File>>);

impl Write for LogFileHandle {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut file = self
            .0
            .lock()
            .map_err(|_| io::Error::other("log lock poisoned"))?;
        file.write(buf)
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

fn log_file_path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    Some(base.join("ArcPi").join("logs").join("arcpi.log"))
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
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("ArcPi").join("data").join("arcpi.db")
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
    tracing::info!(
        db = %db_path.display(),
        recovered_sessions = recovered.recovered_sessions,
        cancelled_approvals = recovered.cancelled_approvals,
        cancelled_tool_calls = recovered.cancelled_tool_calls,
        interrupted_messages = recovered.interrupted_messages,
        ui_ready = arcpi_ui::UI_MODULE_READY,
        "arcpi core bootstrap complete"
    );
    Ok(core)
}

fn launch_window(core: AppCore) {
    let mut core_slot = Some(core);
    gpui_platform::application()
        .with_assets(ArcPiAssetSource)
        .run(move |cx: &mut App| {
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
            let open_task = cx.open_window(options, move |window, cx| {
                let focus = cx.focus_handle();
                focus.focus(window, cx);
                let runtime = Box::new(ProcessRuntimeBridge::new());
                cx.new(|cx| ArcPiShell::new(core, runtime, focus, cx))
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
    let smoke_exit = std::env::args().any(|arg| arg == "--smoke-exit");

    let core = match bootstrap_core() {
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

    launch_window(core);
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
                svg.contains("fill=\"#638C7D\""),
                "{asset} missing swift color"
            );
            assert!(
                svg.contains("fill=\"#E6C47A\""),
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
        assert_eq!(listed.len(), 3);
        let lucide_list = source
            .list("icons/lucide")
            .expect("lucide list should succeed");
        assert_eq!(lucide_list.len(), 55);
        let agent_list = source
            .list("icons/agents")
            .expect("agent list should succeed");
        assert_eq!(agent_list.len(), 3);
        for path in [
            "icons/agents/claude.svg",
            "icons/agents/codex.svg",
            "icons/agents/pi.svg",
        ] {
            assert!(
                source
                    .load(path)
                    .expect("agent load should succeed")
                    .is_some(),
                "{path} must resolve from ArcPiAssetSource"
            );
        }
        for path in ["icons/lucide/house.svg", "icons/lucide/terminal.svg"] {
            let bytes = source
                .load(path)
                .expect("lucide load should succeed")
                .expect("on-demand lucide icon must exist");
            let svg = std::str::from_utf8(&bytes).expect("lucide svg must be valid utf-8");
            assert!(
                svg.contains("stroke-width=\"1.5\""),
                "{path} must use refined 1.5 stroke-width"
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
}
