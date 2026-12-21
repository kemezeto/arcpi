mod runtime;

use std::borrow::Cow;
use std::path::PathBuf;

use arcpi_contract::{AgentKind, AppResult, PermissionMode};
use arcpi_core::AppCore;
use arcpi_ui::{default_key_bindings, ArcPiShell};
use gpui::{
    prelude::*, px, size, App, AssetSource, Bounds, Result as GpuiResult, SharedString,
    TitlebarOptions, WindowBounds, WindowOptions,
};
use gpui_icons::LucideAssetSource;
use runtime::ProcessRuntimeBridge;
use tracing_subscriber::EnvFilter;

const BRAND_LOGO_ASSET: &str = "brand/arcpi-logo.svg";
const BRAND_MARK_ASSET: &str = "brand/arcpi-mark.svg";
const WSL_PENGUIN_ASSET: &str = "brand/wsl-penguin.svg";
const BRAND_LOGO_SVG: &[u8] = include_bytes!("../../../assets/arcpi-logo.svg");
const BRAND_MARK_SVG: &[u8] = include_bytes!("../../../assets/arcpi-mark.svg");
const WSL_PENGUIN_SVG: &[u8] = include_bytes!("../../../assets/wsl-penguin.svg");

struct ArcPiAssetSource;

impl AssetSource for ArcPiAssetSource {
    fn load(&self, path: &str) -> GpuiResult<Option<Cow<'static, [u8]>>> {
        match path {
            BRAND_LOGO_ASSET => Ok(Some(Cow::Borrowed(BRAND_LOGO_SVG))),
            BRAND_MARK_ASSET => Ok(Some(Cow::Borrowed(BRAND_MARK_SVG))),
            WSL_PENGUIN_ASSET => Ok(Some(Cow::Borrowed(WSL_PENGUIN_SVG))),
            _ => LucideAssetSource.load(path),
        }
    }

    fn list(&self, path: &str) -> GpuiResult<Vec<SharedString>> {
        if path == "brand" || path == "brand/" {
            return Ok(vec![
                BRAND_LOGO_ASSET.into(),
                BRAND_MARK_ASSET.into(),
                WSL_PENGUIN_ASSET.into(),
            ]);
        }
        LucideAssetSource.list(path)
    }
}

fn init_logging() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(filter)
        .init();
}

fn default_db_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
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
            let bounds = Bounds::centered(None, size(px(1240.0), px(780.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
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
        for asset in [BRAND_LOGO_ASSET, BRAND_MARK_ASSET] {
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
        let listed = source.list("brand").expect("brand list should succeed");
        assert_eq!(listed.len(), 3);
        let penguin = source
            .load(WSL_PENGUIN_ASSET)
            .expect("wsl penguin load should succeed")
            .expect("wsl penguin asset must exist");
        let penguin_svg = std::str::from_utf8(&penguin).expect("penguin svg must be valid utf-8");
        assert!(penguin_svg.contains("<svg"), "penguin missing <svg> root");
        assert!(
            penguin_svg.contains("currentColor"),
            "penguin must follow theme currentColor"
        );
        let lucide = source
            .load("icons/lucide/house.svg")
            .expect("lucide fallback should succeed");
        assert!(lucide.is_some(), "lucide icon fallback must work");
        assert!(source
            .load("brand/missing.svg")
            .expect("unknown asset should not error")
            .is_none());
    }
}
