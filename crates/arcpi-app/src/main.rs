use std::path::PathBuf;

use arcpi_contract::AppResult;
use arcpi_core::{apply_migrations, open_database, recover_orphans};
use arcpi_ui::ArcPiShell;
use gpui::{prelude::*, px, size, App, Bounds, TitlebarOptions, WindowBounds, WindowOptions};
use tracing_subscriber::EnvFilter;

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

fn bootstrap_core() -> AppResult<()> {
    let db_path = default_db_path();
    let mut conn = open_database(&db_path)?;
    let applied = apply_migrations(&mut conn)?;
    let recovered = recover_orphans(&mut conn)?;
    tracing::info!(
        db = %db_path.display(),
        applied_migrations = applied,
        recovered_sessions = recovered.recovered_sessions,
        cancelled_approvals = recovered.cancelled_approvals,
        cancelled_tool_calls = recovered.cancelled_tool_calls,
        ui_ready = arcpi_ui::UI_MODULE_READY,
        "arcpi core bootstrap complete"
    );
    Ok(())
}

fn launch_window() {
    gpui_platform::application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1200.0), px(760.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("ArcPi".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let open_task = cx.open_window(options, |_, cx| cx.new(|_| ArcPiShell::new()));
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

    if let Err(err) = bootstrap_core() {
        tracing::error!(code = ?err.code, message = %err.message, "arcpi startup failed");
        std::process::exit(1);
    }

    if smoke_exit {
        tracing::info!("smoke-exit flag set; skipping GUI event loop");
        return;
    }

    launch_window();
}
