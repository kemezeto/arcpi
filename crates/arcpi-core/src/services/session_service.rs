use std::path::Path;

use arcpi_contract::{
    AgentKind, AppError, AppErrorCode, AppResult, PinState, ProfileId, SessionId, SessionStatus,
    SpaceId,
};
use rusqlite::{params, OptionalExtension, Row};

use crate::models::SessionRecord;
use crate::services::{db_err, now_unix_ms, AppCore};
use crate::state_machine::{next_session_status, SessionTransitionEvent};

fn map_session_row(row: &Row<'_>) -> rusqlite::Result<SessionRecord> {
    let kind_raw: String = row.get(3)?;
    let pin_raw: String = row.get(7)?;
    let status_raw: String = row.get(8)?;
    let unread_int: i64 = row.get(9)?;
    Ok(SessionRecord {
        id: SessionId::from_raw(row.get::<_, String>(0)?),
        space_id: SpaceId::from_raw(row.get::<_, String>(1)?),
        profile_id: ProfileId::from_raw(row.get::<_, String>(2)?),
        agent_kind: match kind_raw.as_str() {
            "codex" => AgentKind::Codex,
            "pi" => AgentKind::Pi,
            _ => AgentKind::Claude,
        },
        external_session_id: row.get(4)?,
        title: row.get(5)?,
        cwd: row.get(6)?,
        pin_state: if pin_raw == "pinned" {
            PinState::Pinned
        } else {
            PinState::Today
        },
        status: SessionStatus::parse(&status_raw).unwrap_or(SessionStatus::Error),
        unread: unread_int != 0,
        last_error: row.get(10)?,
        archived_at: row.get(11)?,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
    })
}

impl AppCore {
    pub fn create_session(
        &mut self,
        space_id: &SpaceId,
        profile_id: &ProfileId,
        title: &str,
        cwd: &str,
    ) -> AppResult<SessionRecord> {
        let trimmed_cwd = cwd.trim();
        let is_wsl_unc = arcpi_contract::wsl_target_for_path(trimmed_cwd).is_some();
        if trimmed_cwd.is_empty() || (!is_wsl_unc && !Path::new(trimmed_cwd).is_dir()) {
            return Err(AppError::new(
                AppErrorCode::SessionCwdNotFound,
                "工作目录不存在",
            ));
        }

        let agent_kind_raw: String = self
            .conn
            .query_row(
                "SELECT kind FROM agent_profiles WHERE id = ?1",
                params![profile_id.as_str()],
                |row| row.get(0),
            )
            .map_err(|e| db_err("查询关联 AgentProfile 失败", e))?;
        let agent_kind = match agent_kind_raw.as_str() {
            "codex" => AgentKind::Codex,
            "pi" => AgentKind::Pi,
            _ => AgentKind::Claude,
        };

        let now = now_unix_ms();
        let record = SessionRecord {
            id: SessionId::new_v7(),
            space_id: space_id.clone(),
            profile_id: profile_id.clone(),
            agent_kind,
            external_session_id: None,
            title: title.trim().to_owned(),
            cwd: trimmed_cwd.to_owned(),
            pin_state: PinState::Today,
            status: SessionStatus::Idle,
            unread: false,
            last_error: None,
            archived_at: None,
            created_at: now,
            updated_at: now,
        };

        self.conn
            .execute(
                "INSERT INTO sessions (id, space_id, profile_id, agent_kind, external_session_id, title, cwd, pin_state, status, unread, last_error, archived_at, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![
                    record.id.as_str(),
                    record.space_id.as_str(),
                    record.profile_id.as_str(),
                    record.agent_kind.as_str(),
                    record.external_session_id,
                    record.title,
                    record.cwd,
                    record.pin_state.as_str(),
                    record.status.as_str(),
                    i64::from(record.unread),
                    record.last_error,
                    record.archived_at,
                    record.created_at,
                    record.updated_at,
                ],
            )
            .map_err(|e| db_err("写入会话失败", e))?;

        Ok(record)
    }

    pub fn get_session(&self, session_id: &SessionId) -> AppResult<Option<SessionRecord>> {
        self.conn
            .query_row(
                "SELECT id, space_id, profile_id, agent_kind, external_session_id, title, cwd, pin_state, status, unread, last_error, archived_at, created_at, updated_at
                 FROM sessions
                 WHERE id = ?1 AND deleted_at IS NULL",
                params![session_id.as_str()],
                map_session_row,
            )
            .optional()
            .map_err(|e| db_err("查询会话失败", e))
    }

    pub fn list_active_sessions(
        &self,
        space_id: &SpaceId,
        limit: usize,
    ) -> AppResult<Vec<SessionRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, space_id, profile_id, agent_kind, external_session_id, title, cwd, pin_state, status, unread, last_error, archived_at, created_at, updated_at
                 FROM sessions
                 WHERE space_id = ?1 AND deleted_at IS NULL AND archived_at IS NULL
                 ORDER BY CASE pin_state WHEN 'pinned' THEN 0 ELSE 1 END, updated_at DESC
                 LIMIT ?2",
            )
            .map_err(|e| db_err("准备查询活跃会话失败", e))?;

        let rows = stmt
            .query_map(params![space_id.as_str(), limit as i64], map_session_row)
            .map_err(|e| db_err("执行查询活跃会话失败", e))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| db_err("映射会话列表失败", e))
    }

    pub fn list_archived_sessions(
        &self,
        space_id: &SpaceId,
        limit: usize,
    ) -> AppResult<Vec<SessionRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, space_id, profile_id, agent_kind, external_session_id, title, cwd, pin_state, status, unread, last_error, archived_at, created_at, updated_at
                 FROM sessions
                 WHERE space_id = ?1 AND deleted_at IS NULL AND archived_at IS NOT NULL
                 ORDER BY archived_at DESC
                 LIMIT ?2",
            )
            .map_err(|e| db_err("准备查询归档会话失败", e))?;

        let rows = stmt
            .query_map(params![space_id.as_str(), limit as i64], map_session_row)
            .map_err(|e| db_err("执行查询归档会话失败", e))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| db_err("映射归档会话列表失败", e))
    }

    pub fn set_session_pin_state(
        &mut self,
        session_id: &SessionId,
        pin_state: PinState,
    ) -> AppResult<()> {
        self.conn
            .execute(
                "UPDATE sessions SET pin_state = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL",
                params![pin_state.as_str(), now_unix_ms(), session_id.as_str()],
            )
            .map_err(|e| db_err("更新会话置顶状态失败", e))?;
        Ok(())
    }

    pub fn archive_session(&mut self, session_id: &SessionId) -> AppResult<()> {
        let now = now_unix_ms();
        self.conn
            .execute(
                "UPDATE sessions SET archived_at = ?1, updated_at = ?1 WHERE id = ?2 AND deleted_at IS NULL",
                params![now, session_id.as_str()],
            )
            .map_err(|e| db_err("归档会话失败", e))?;
        Ok(())
    }

    pub fn restore_session(&mut self, session_id: &SessionId) -> AppResult<()> {
        self.conn
            .execute(
                "UPDATE sessions SET archived_at = NULL, updated_at = ?1 WHERE id = ?2 AND deleted_at IS NULL",
                params![now_unix_ms(), session_id.as_str()],
            )
            .map_err(|e| db_err("恢复归档会话失败", e))?;
        Ok(())
    }

    pub fn rename_session(&mut self, session_id: &SessionId, new_title: &str) -> AppResult<()> {
        self.conn
            .execute(
                "UPDATE sessions SET title = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL",
                params![new_title.trim(), now_unix_ms(), session_id.as_str()],
            )
            .map_err(|e| db_err("重命名会话失败", e))?;
        Ok(())
    }

    /// 软删除会话（保留行以支持撤销恢复）。
    pub fn soft_delete_session(&mut self, session_id: &SessionId) -> AppResult<()> {
        self.conn
            .execute(
                "UPDATE sessions SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2 AND deleted_at IS NULL",
                params![now_unix_ms(), session_id.as_str()],
            )
            .map_err(|e| db_err("软删除会话失败", e))?;
        Ok(())
    }

    /// 恢复被软删除的会话（撤销删除）。
    pub fn restore_deleted_session(&mut self, session_id: &SessionId) -> AppResult<()> {
        self.conn
            .execute(
                "UPDATE sessions SET deleted_at = NULL, updated_at = ?1 WHERE id = ?2 AND deleted_at IS NOT NULL",
                params![now_unix_ms(), session_id.as_str()],
            )
            .map_err(|e| db_err("恢复软删除会话失败", e))?;
        Ok(())
    }

    /// 唯一会话状态变更入口（C2）：必须经 state_machine::next_session_status 校验。
    pub fn transition_session(
        &mut self,
        session_id: &SessionId,
        event: SessionTransitionEvent,
        last_error: Option<&str>,
    ) -> AppResult<SessionStatus> {
        let current = self
            .get_session(session_id)?
            .ok_or_else(|| AppError::new(AppErrorCode::SessionStatusInvalid, "会话不存在"))?;
        let next = next_session_status(current.status, event)?;
        self.conn
            .execute(
                "UPDATE sessions SET status = ?1, last_error = ?2, updated_at = ?3 WHERE id = ?4",
                params![
                    next.as_str(),
                    last_error,
                    now_unix_ms(),
                    session_id.as_str()
                ],
            )
            .map_err(|e| db_err("更新会话状态失败", e))?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcpi_contract::PermissionMode;

    #[test]
    fn ac_03_01_02_03_session_pin_archive_and_restore() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let cwd = std::env::current_dir()
            .expect("cwd")
            .to_string_lossy()
            .into_owned();
        let space = core
            .create_space("arcpi", &cwd, "#6366f1", None)
            .expect("space");
        let profile = core
            .create_profile(
                AgentKind::Claude,
                "Claude",
                "claude",
                None,
                PermissionMode::Manual,
                vec![],
            )
            .expect("profile");

        let s = core
            .create_session(&space.id, &profile.id, "auth-fix", &cwd)
            .expect("create session");
        assert_eq!(s.pin_state, PinState::Today);
        assert_eq!(s.status, SessionStatus::Idle);

        core.set_session_pin_state(&s.id, PinState::Pinned)
            .expect("pin");
        let reloaded = core.get_session(&s.id).expect("get").expect("exists");
        assert_eq!(reloaded.pin_state, PinState::Pinned);

        core.archive_session(&s.id).expect("archive");
        assert!(core
            .list_active_sessions(&space.id, 50)
            .expect("active list")
            .is_empty());
        assert_eq!(
            core.list_archived_sessions(&space.id, 50)
                .expect("archived list")
                .len(),
            1
        );
        assert!(core
            .get_session(&s.id)
            .expect("get archived")
            .expect("exists")
            .archived_at
            .is_some());

        core.restore_session(&s.id).expect("restore");
        let restored = core.get_session(&s.id).expect("get").expect("exists");
        assert!(restored.archived_at.is_none());
        assert_eq!(restored.pin_state, PinState::Pinned);
    }

    #[test]
    fn create_session_accepts_wsl_unc_cwd_and_persists_it() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let wsl_cwd = r"\\wsl.localhost\Ubuntu-24.04\home\dev\arcpi";
        let space = core
            .create_space("wsl-arcpi", wsl_cwd, "#6366f1", None)
            .expect("wsl space");
        let profile = core
            .create_profile(
                AgentKind::Claude,
                "Claude",
                "claude",
                None,
                PermissionMode::Manual,
                vec![],
            )
            .expect("profile");
        let session = core
            .create_session(&space.id, &profile.id, "wsl-session", wsl_cwd)
            .expect("create wsl session");
        assert_eq!(session.cwd, wsl_cwd);
        let reloaded = core
            .get_session(&session.id)
            .expect("get")
            .expect("session persisted");
        assert_eq!(reloaded.cwd, wsl_cwd);
    }

    #[test]
    fn session_soft_delete_and_restore_deleted_roundtrip() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let cwd = std::env::current_dir()
            .expect("cwd")
            .to_string_lossy()
            .into_owned();
        let space = core
            .create_space("arcpi", &cwd, "#6366f1", None)
            .expect("space");
        let profile = core
            .create_profile(
                AgentKind::Claude,
                "Claude",
                "claude",
                None,
                PermissionMode::Manual,
                vec![],
            )
            .expect("profile");
        let session = core
            .create_session(&space.id, &profile.id, "s1", &cwd)
            .expect("session");

        core.soft_delete_session(&session.id).expect("soft delete");
        assert!(core.get_session(&session.id).expect("get").is_none());
        assert!(core
            .list_active_sessions(&space.id, 10)
            .expect("list")
            .is_empty());

        core.restore_deleted_session(&session.id)
            .expect("restore deleted");
        let reloaded = core
            .get_session(&session.id)
            .expect("get")
            .expect("restored");
        assert_eq!(reloaded.title, "s1");
        assert_eq!(
            core.list_active_sessions(&space.id, 10)
                .expect("list")
                .len(),
            1
        );
    }
}
