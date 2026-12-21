use std::path::PathBuf;

use arcpi_contract::AppResult;
use arcpi_core::{apply_migrations, open_database, recover_orphans};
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

fn run() -> AppResult<()> {
    init_logging();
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
        "arcpi skeleton bootstrap complete"
    );
    Ok(())
}

fn main() {
    if let Err(err) = run() {
        tracing::error!(code = ?err.code, message = %err.message, "arcpi startup failed");
        std::process::exit(1);
    }
}
