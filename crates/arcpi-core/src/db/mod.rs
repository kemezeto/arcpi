pub mod migrator;

use std::path::Path;

use arcpi_contract::{AppError, AppErrorCode, AppResult};
use rusqlite::Connection;

pub fn open_database(path: &Path) -> AppResult<Connection> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|err| {
                AppError::new(
                    AppErrorCode::DbWriteFailed,
                    format!("创建数据库目录失败: {err}"),
                )
            })?;
        }
    }

    let conn = Connection::open(path).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("打开数据库失败: {err}"),
        )
    })?;
    configure_pragmas(&conn)?;
    Ok(conn)
}

pub fn open_in_memory() -> AppResult<Connection> {
    let conn = Connection::open_in_memory().map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("打开内存库失败: {err}"),
        )
    })?;
    configure_pragmas(&conn)?;
    Ok(conn)
}

fn configure_pragmas(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA busy_timeout = 5000;
         PRAGMA temp_store = MEMORY;",
    )
    .map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("配置 SQLite PRAGMA 失败: {err}"),
        )
    })
}
