pub mod git_service;
pub mod layout_service;
pub mod maintenance_service;
pub mod mcp_config_io;
pub mod mcp_service;
pub mod message_service;
pub mod profile_service;
pub mod project_mcp_service;
pub mod remote_service;
pub mod session_service;
pub mod skill_frontmatter;
pub mod skill_service;
pub mod space_service;
pub mod usage_service;

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use arcpi_contract::{AppError, AppErrorCode, AppResult};
use rusqlite::Connection;

use crate::db::migrator::{apply_migrations, recover_orphans, RecoverySummary};
use crate::db::{open_database, open_in_memory};

pub const MAX_SPLIT_PANES: usize = 4;

pub(crate) fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub(crate) fn db_err(context: &str, err: impl std::fmt::Display) -> AppError {
    AppError::new(AppErrorCode::DbWriteFailed, format!("{context}: {err}"))
}

/// 单写入口核心服务（所有 SQLite 读写均串行经过此处）。
pub struct AppCore {
    pub(crate) conn: Connection,
}

impl AppCore {
    pub fn open(path: &Path) -> AppResult<(Self, RecoverySummary)> {
        let mut conn = open_database(path)?;
        apply_migrations(&mut conn)?;
        let recovery = recover_orphans(&mut conn)?;
        Ok((Self { conn }, recovery))
    }

    pub fn open_in_memory() -> AppResult<Self> {
        let mut conn = open_in_memory()?;
        apply_migrations(&mut conn)?;
        Ok(Self { conn })
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }
}
