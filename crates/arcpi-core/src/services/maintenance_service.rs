use std::path::Path;

use arcpi_contract::{AppError, AppErrorCode, AppResult};
use rusqlite::params;

use crate::services::{db_err, AppCore};

impl AppCore {
    /// 执行 SQLite 完整性检查，正常返回 `"ok"`。
    pub fn integrity_check(&self) -> AppResult<String> {
        self.conn
            .query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0))
            .map_err(|err| db_err("数据库完整性检查失败", err))
    }

    /// 触发 WAL checkpoint（TRUNCATE），回收 WAL 文件空间；失败不致命。
    pub fn checkpoint_wal(&self) -> AppResult<()> {
        self.conn
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .map_err(|err| db_err("WAL checkpoint 失败", err))
    }

    /// 使用 SQLite `VACUUM INTO` 生成一致性备份文件；目标文件必须不存在。
    pub fn backup_database(&self, dest: &Path) -> AppResult<()> {
        if dest.exists() {
            return Err(AppError::new(
                AppErrorCode::DbWriteFailed,
                format!("备份目标已存在：{}", dest.display()),
            ));
        }
        if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|err| {
                AppError::new(
                    AppErrorCode::DbWriteFailed,
                    format!("创建备份目录失败：{err}"),
                )
            })?;
        }
        let dest_str = dest.to_string_lossy().into_owned();
        self.conn
            .execute("VACUUM INTO ?1", params![dest_str])
            .map_err(|err| db_err("数据库备份失败", err))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcpi_contract::{AgentKind, PermissionMode};
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn backup_integrity_and_wal_checkpoint_work_on_temp_database() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("arcpi-backup-{nanos}"));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let db_path = dir.join("arcpi.db");
        let backup_path = dir.join("backup").join("arcpi-backup.db");

        let (mut core, _) = AppCore::open(&db_path).expect("open db");
        core.create_profile(
            AgentKind::Claude,
            "备份测试模板",
            "claude",
            None,
            PermissionMode::Manual,
            Vec::new(),
        )
        .expect("create profile");
        assert_eq!(core.integrity_check().expect("integrity"), "ok");
        core.checkpoint_wal().expect("checkpoint");
        core.backup_database(&backup_path).expect("backup");
        assert!(backup_path.is_file());
        // 目标已存在时应拒绝覆盖
        assert!(core.backup_database(&backup_path).is_err());

        let (restored, _) = AppCore::open(&backup_path).expect("open backup");
        assert_eq!(restored.integrity_check().expect("integrity backup"), "ok");
        let profiles = restored.list_profiles(10).expect("list profiles");
        assert!(profiles.iter().any(|p| p.name == "备份测试模板"));
        drop(core);
        drop(restored);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
