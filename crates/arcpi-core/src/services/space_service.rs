use std::path::Path;

use arcpi_contract::{AppError, AppErrorCode, AppResult, ProfileId, SpaceId};
use rusqlite::{params, OptionalExtension};

use crate::models::SpaceRecord;
use crate::services::{db_err, now_unix_ms, AppCore};

const MAX_SPACE_NAME_CHARS: usize = 32;

fn normalize_dir_key(raw: &str) -> String {
    raw.trim()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

impl AppCore {
    pub fn create_space(
        &mut self,
        name: &str,
        root_dir: &str,
        accent_color: &str,
        default_profile_id: Option<&ProfileId>,
    ) -> AppResult<SpaceRecord> {
        let trimmed_name = name.trim();
        let name_len = trimmed_name.chars().count();
        if name_len == 0 {
            return Err(AppError::new(
                AppErrorCode::SpaceNameInvalid,
                "名称不能为空",
            ));
        }
        if name_len > MAX_SPACE_NAME_CHARS {
            return Err(AppError::new(
                AppErrorCode::SpaceNameInvalid,
                format!("名称最多 {MAX_SPACE_NAME_CHARS} 个字符"),
            ));
        }

        let trimmed_dir = root_dir.trim();
        let is_wsl_unc = arcpi_contract::wsl_target_for_path(trimmed_dir).is_some();
        if trimmed_dir.is_empty() || (!is_wsl_unc && !Path::new(trimmed_dir).is_dir()) {
            return Err(AppError::new(AppErrorCode::SpaceDirNotFound, "目录不存在"));
        }

        let next_order: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM spaces WHERE deleted_at IS NULL",
                [],
                |row| row.get(0),
            )
            .map_err(|e| db_err("计算 Space 排序失败", e))?;

        let now = now_unix_ms();
        let record = SpaceRecord {
            id: SpaceId::new_v7(),
            name: trimmed_name.to_owned(),
            root_dir: trimmed_dir.to_owned(),
            accent_color: accent_color.trim().to_owned(),
            default_profile_id: default_profile_id.cloned(),
            sort_order: next_order,
            created_at: now,
            updated_at: now,
        };

        self.conn
            .execute(
                "INSERT INTO spaces (id, name, root_dir, accent_color, default_profile_id, sort_order, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    record.id.as_str(),
                    record.name,
                    record.root_dir,
                    record.accent_color,
                    record.default_profile_id.as_ref().map(ProfileId::as_str),
                    record.sort_order,
                    record.created_at,
                    record.updated_at,
                ],
            )
            .map_err(|e| db_err("写入 Space 失败", e))?;

        Ok(record)
    }

    pub fn list_spaces(&self, limit: usize) -> AppResult<Vec<SpaceRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, name, root_dir, accent_color, default_profile_id, sort_order, created_at, updated_at
                 FROM spaces
                 WHERE deleted_at IS NULL
                 ORDER BY sort_order ASC, created_at ASC
                 LIMIT ?1",
            )
            .map_err(|e| db_err("准备查询 Space 列表失败", e))?;

        let rows = stmt
            .query_map(params![limit as i64], |row| {
                let default_profile: Option<String> = row.get(4)?;
                Ok(SpaceRecord {
                    id: SpaceId::from_raw(row.get::<_, String>(0)?),
                    name: row.get(1)?,
                    root_dir: row.get(2)?,
                    accent_color: row.get(3)?,
                    default_profile_id: default_profile.map(ProfileId::from_raw),
                    sort_order: row.get(5)?,
                    created_at: row.get(6)?,
                    updated_at: row.get(7)?,
                })
            })
            .map_err(|e| db_err("执行查询 Space 列表失败", e))?;

        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| db_err("映射 Space 记录失败", e))
    }

    pub fn get_space(&self, space_id: &SpaceId) -> AppResult<Option<SpaceRecord>> {
        self.conn
            .query_row(
                "SELECT id, name, root_dir, accent_color, default_profile_id, sort_order, created_at, updated_at
                 FROM spaces
                 WHERE id = ?1 AND deleted_at IS NULL",
                params![space_id.as_str()],
                |row| {
                    let default_profile: Option<String> = row.get(4)?;
                    Ok(SpaceRecord {
                        id: SpaceId::from_raw(row.get::<_, String>(0)?),
                        name: row.get(1)?,
                        root_dir: row.get(2)?,
                        accent_color: row.get(3)?,
                        default_profile_id: default_profile.map(ProfileId::from_raw),
                        sort_order: row.get(5)?,
                        created_at: row.get(6)?,
                        updated_at: row.get(7)?,
                    })
                },
            )
            .optional()
            .map_err(|e| db_err("查询 Space 失败", e))
    }

    /// 按项目根目录复用已存在的 Space（Windows 路径大小写不敏感，统一比较斜杠后忽略大小写）。
    pub fn find_space_by_root_dir(&self, root_dir: &str) -> AppResult<Option<SpaceRecord>> {
        let target = normalize_dir_key(root_dir);
        if target.is_empty() {
            return Ok(None);
        }
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, name, root_dir, accent_color, default_profile_id, sort_order, created_at, updated_at
                 FROM spaces
                 WHERE deleted_at IS NULL
                 ORDER BY sort_order ASC, created_at ASC
                 LIMIT 500",
            )
            .map_err(|e| db_err("准备按目录查询 Space 失败", e))?;
        let rows = stmt
            .query_map([], |row| {
                let default_profile: Option<String> = row.get(4)?;
                Ok(SpaceRecord {
                    id: SpaceId::from_raw(row.get::<_, String>(0)?),
                    name: row.get(1)?,
                    root_dir: row.get(2)?,
                    accent_color: row.get(3)?,
                    default_profile_id: default_profile.map(ProfileId::from_raw),
                    sort_order: row.get(5)?,
                    created_at: row.get(6)?,
                    updated_at: row.get(7)?,
                })
            })
            .map_err(|e| db_err("执行按目录查询 Space 失败", e))?;
        for row in rows {
            let space = row.map_err(|e| db_err("映射按目录查询的 Space 失败", e))?;
            if normalize_dir_key(&space.root_dir) == target {
                return Ok(Some(space));
            }
        }
        Ok(None)
    }

    pub fn rename_space(&mut self, space_id: &SpaceId, new_name: &str) -> AppResult<()> {
        let trimmed_name = new_name.trim();
        let name_len = trimmed_name.chars().count();
        if name_len == 0 || name_len > MAX_SPACE_NAME_CHARS {
            return Err(AppError::new(
                AppErrorCode::SpaceNameInvalid,
                format!("名称长度需为 1~{MAX_SPACE_NAME_CHARS} 个字符"),
            ));
        }
        let changed = self
            .conn
            .execute(
                "UPDATE spaces SET name = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL",
                params![trimmed_name, now_unix_ms(), space_id.as_str()],
            )
            .map_err(|e| db_err("重命名 Space 失败", e))?;
        if changed == 0 {
            return Err(AppError::new(
                AppErrorCode::SpaceNameInvalid,
                "Space 不存在或已删除",
            ));
        }
        Ok(())
    }

    pub fn restore_space(&mut self, space_id: &SpaceId) -> AppResult<()> {
        let now = now_unix_ms();
        let tx = self
            .conn
            .transaction()
            .map_err(|e| db_err("开启恢复 Space 事务失败", e))?;
        let space_rows = tx
            .execute(
                "UPDATE spaces SET deleted_at = NULL, updated_at = ?1 WHERE id = ?2 AND deleted_at IS NOT NULL",
                params![now, space_id.as_str()],
            )
            .map_err(|e| db_err("恢复 Space 失败", e))?;
        if space_rows > 0 {
            tx.execute(
                "UPDATE sessions SET deleted_at = NULL, updated_at = ?1 WHERE space_id = ?2 AND deleted_at IS NOT NULL",
                params![now, space_id.as_str()],
            )
            .map_err(|e| db_err("级联恢复 Space 下会话失败", e))?;
        }
        tx.commit()
            .map_err(|e| db_err("提交恢复 Space 事务失败", e))?;
        Ok(())
    }

    pub fn soft_delete_space(&mut self, space_id: &SpaceId) -> AppResult<usize> {
        let now = now_unix_ms();
        let tx = self
            .conn
            .transaction()
            .map_err(|e| db_err("开启删除 Space 事务失败", e))?;

        let space_rows = tx
            .execute(
                "UPDATE spaces SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2 AND deleted_at IS NULL",
                params![now, space_id.as_str()],
            )
            .map_err(|e| db_err("软删 Space 失败", e))?;

        if space_rows > 0 {
            tx.execute(
                "UPDATE sessions SET deleted_at = ?1, updated_at = ?1 WHERE space_id = ?2 AND deleted_at IS NULL",
                params![now, space_id.as_str()],
            )
            .map_err(|e| db_err("级联软删 Space 下会话失败", e))?;
        }

        tx.commit()
            .map_err(|e| db_err("提交删除 Space 事务失败", e))?;
        Ok(space_rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcpi_contract::{AgentKind, PermissionMode};

    #[test]
    fn ac_01_01_02_03_create_space_validates_name_and_dir() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let existing_dir = std::env::current_dir()
            .expect("cwd")
            .to_string_lossy()
            .into_owned();

        let err_empty = core
            .create_space("   ", &existing_dir, "#4f46e5", None)
            .expect_err("empty name must fail");
        assert_eq!(err_empty.code, AppErrorCode::SpaceNameInvalid);

        let err_dir = core
            .create_space("arcpi", "Z:\\__arcpi_missing_dir__", "#4f46e5", None)
            .expect_err("missing dir must fail");
        assert_eq!(err_dir.code, AppErrorCode::SpaceDirNotFound);

        let name_33: String = "a".repeat(33);
        let err_long = core
            .create_space(&name_33, &existing_dir, "#4f46e5", None)
            .expect_err("33 chars must fail");
        assert_eq!(err_long.code, AppErrorCode::SpaceNameInvalid);
        assert!(core.list_spaces(100).expect("list").is_empty());

        let name_32: String = "a".repeat(32);
        let created = core
            .create_space(&name_32, &existing_dir, "#4f46e5", None)
            .expect("32 chars must succeed");
        let reloaded = core
            .get_space(&created.id)
            .expect("get space")
            .expect("space exists");
        assert_eq!(reloaded.name.chars().count(), 32);
        assert_eq!(reloaded.root_dir, existing_dir);
    }

    #[test]
    fn find_space_by_root_dir_reuses_space_case_insensitively() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let cwd = std::env::current_dir()
            .expect("cwd")
            .to_string_lossy()
            .into_owned();
        let created = core
            .create_space("arcpi", &cwd, "#4f46e5", None)
            .expect("create space");

        let found = core
            .find_space_by_root_dir(&cwd)
            .expect("find exact")
            .expect("must find space");
        assert_eq!(found.id, created.id);

        let upper = cwd.to_uppercase();
        let found_upper = core
            .find_space_by_root_dir(&upper)
            .expect("find upper")
            .expect("case-insensitive match");
        assert_eq!(found_upper.id, created.id);

        assert!(core
            .find_space_by_root_dir("Z:\\__arcpi_missing_dir__")
            .expect("find missing")
            .is_none());
    }

    #[test]
    fn ac_01_05_delete_space_soft_deletes_sessions() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let cwd = std::env::current_dir()
            .expect("cwd")
            .to_string_lossy()
            .into_owned();

        let space = core
            .create_space("arcpi", &cwd, "#0ea5e9", None)
            .expect("create space");
        let profile = core
            .create_profile(
                AgentKind::Claude,
                "Claude",
                "claude",
                None,
                PermissionMode::Manual,
                vec![],
            )
            .expect("create profile");
        let _s1 = core
            .create_session(&space.id, &profile.id, "s1", &cwd)
            .expect("s1");
        let _s2 = core
            .create_session(&space.id, &profile.id, "s2", &cwd)
            .expect("s2");

        let affected = core.soft_delete_space(&space.id).expect("delete space");
        assert_eq!(affected, 1);
        assert!(core.get_space(&space.id).expect("get").is_none());
        assert!(core
            .list_active_sessions(&space.id, 100)
            .expect("list sessions")
            .is_empty());
    }

    #[test]
    fn space_rename_and_restore_cascade_sessions() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let cwd = std::env::current_dir()
            .expect("cwd")
            .to_string_lossy()
            .into_owned();
        let space = core
            .create_space("arcpi", &cwd, "#0ea5e9", None)
            .expect("create space");
        let profile = core
            .create_profile(
                AgentKind::Claude,
                "Claude",
                "claude",
                None,
                PermissionMode::Manual,
                vec![],
            )
            .expect("create profile");
        let session = core
            .create_session(&space.id, &profile.id, "s1", &cwd)
            .expect("s1");

        core.rename_space(&space.id, "新名称").expect("rename");
        assert_eq!(
            core.get_space(&space.id)
                .expect("get")
                .expect("exists")
                .name,
            "新名称"
        );
        let err = core
            .rename_space(&space.id, "   ")
            .expect_err("blank rename rejected");
        assert_eq!(err.code, AppErrorCode::SpaceNameInvalid);

        core.soft_delete_space(&space.id).expect("delete");
        assert!(core.get_session(&session.id).expect("get").is_none());
        core.restore_space(&space.id).expect("restore");
        assert_eq!(
            core.get_space(&space.id)
                .expect("get")
                .expect("exists")
                .name,
            "新名称"
        );
        assert!(core.get_session(&session.id).expect("get").is_some());
    }
}
