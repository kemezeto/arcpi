use arcpi_contract::{AgentKind, AppResult, PermissionMode, ProfileId};
use rusqlite::params;

use crate::models::AgentProfileRecord;
use crate::services::{db_err, now_unix_ms, AppCore};

fn parse_agent_kind(raw: &str) -> AgentKind {
    match raw {
        "codex" => AgentKind::Codex,
        "pi" => AgentKind::Pi,
        _ => AgentKind::Claude,
    }
}

fn parse_permission_mode(raw: &str) -> PermissionMode {
    match raw {
        "accept_edits" => PermissionMode::AcceptEdits,
        "read_only" => PermissionMode::ReadOnly,
        _ => PermissionMode::Manual,
    }
}

impl AppCore {
    pub fn create_profile(
        &mut self,
        kind: AgentKind,
        name: &str,
        executable: &str,
        default_model: Option<String>,
        permission_mode: PermissionMode,
        extra_args: Vec<String>,
    ) -> AppResult<AgentProfileRecord> {
        let filtered_args: Vec<String> = extra_args
            .into_iter()
            .map(|a| a.trim().to_owned())
            .filter(|a| !a.is_empty())
            .collect();
        let args_json = serde_json::to_string(&filtered_args)
            .map_err(|e| db_err("序列化 extra_args 失败", e))?;

        let now = now_unix_ms();
        let record = AgentProfileRecord {
            id: ProfileId::new_v7(),
            kind,
            name: name.trim().to_owned(),
            executable: executable.trim().to_owned(),
            default_model: default_model
                .map(|m| m.trim().to_owned())
                .filter(|m| !m.is_empty()),
            permission_mode,
            extra_args: filtered_args,
            detected_version: None,
            last_verified_at: None,
            created_at: now,
            updated_at: now,
        };

        self.conn
            .execute(
                "INSERT INTO agent_profiles (id, kind, name, executable, default_model, permission_mode, extra_args_json, detected_version, last_verified_at, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    record.id.as_str(),
                    record.kind.as_str(),
                    record.name,
                    record.executable,
                    record.default_model,
                    record.permission_mode.as_str(),
                    args_json,
                    record.detected_version,
                    record.last_verified_at,
                    record.created_at,
                    record.updated_at,
                ],
            )
            .map_err(|e| db_err("写入 AgentProfile 失败", e))?;

        Ok(record)
    }

    pub fn list_profiles(&self, limit: usize) -> AppResult<Vec<AgentProfileRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, kind, name, executable, default_model, permission_mode, extra_args_json, detected_version, last_verified_at, created_at, updated_at
                 FROM agent_profiles
                 ORDER BY created_at ASC
                 LIMIT ?1",
            )
            .map_err(|e| db_err("准备查询 AgentProfile 列表失败", e))?;

        let rows = stmt
            .query_map(params![limit as i64], |row| {
                let kind_raw: String = row.get(1)?;
                let mode_raw: String = row.get(5)?;
                let args_json: String = row.get(6)?;
                let extra_args: Vec<String> = serde_json::from_str(&args_json).unwrap_or_default();
                Ok(AgentProfileRecord {
                    id: ProfileId::from_raw(row.get::<_, String>(0)?),
                    kind: parse_agent_kind(&kind_raw),
                    name: row.get(2)?,
                    executable: row.get(3)?,
                    default_model: row.get(4)?,
                    permission_mode: parse_permission_mode(&mode_raw),
                    extra_args,
                    detected_version: row.get(7)?,
                    last_verified_at: row.get(8)?,
                    created_at: row.get(9)?,
                    updated_at: row.get(10)?,
                })
            })
            .map_err(|e| db_err("执行查询 AgentProfile 列表失败", e))?;

        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| db_err("映射 AgentProfile 记录失败", e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ac_02_03_04_profile_filters_blank_args_and_defaults_manual() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let created = core
            .create_profile(
                AgentKind::Claude,
                "Claude Default",
                "claude",
                None,
                PermissionMode::default(),
                vec!["  ".into(), "--effort".into(), "".into(), "high".into()],
            )
            .expect("create profile");

        assert_eq!(created.permission_mode, PermissionMode::Manual);
        assert_eq!(created.extra_args, vec!["--effort", "high"]);

        let list = core.list_profiles(20).expect("list profiles");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].permission_mode, PermissionMode::Manual);
        assert_eq!(list[0].extra_args, vec!["--effort", "high"]);
    }
}
