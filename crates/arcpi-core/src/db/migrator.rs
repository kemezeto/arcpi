use std::time::{SystemTime, UNIX_EPOCH};

use arcpi_contract::{
    AppError, AppErrorCode, AppResult, ApprovalDecision, SessionStatus, ToolCallStatus,
};
use rusqlite::{params, Connection};

use crate::state_machine::{
    next_approval_decision, next_session_status, next_tool_call_status, SessionTransitionEvent,
    ToolCallTransitionEvent,
};

const MIGRATIONS: &[(&str, &str)] = &[
    (
        "V001__init",
        include_str!("../../migrations/V001__init.sql"),
    ),
    (
        "V002__remote",
        include_str!("../../migrations/V002__remote.sql"),
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecoverySummary {
    pub cancelled_approvals: usize,
    pub cancelled_tool_calls: usize,
    pub recovered_sessions: usize,
    pub interrupted_messages: usize,
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn apply_migrations(conn: &mut Connection) -> AppResult<usize> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version     TEXT    PRIMARY KEY,
            applied_at  INTEGER NOT NULL
        );",
    )
    .map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("初始化 schema_migrations 失败: {err}"),
        )
    })?;

    let mut applied_count = 0usize;
    for (version, sql) in MIGRATIONS {
        let already_applied: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version = ?1)",
                params![version],
                |row| row.get(0),
            )
            .map_err(|err| {
                AppError::new(
                    AppErrorCode::DbWriteFailed,
                    format!("检查迁移版本 {version} 失败: {err}"),
                )
            })?;

        if already_applied {
            continue;
        }

        let tx = conn.transaction().map_err(|err| {
            AppError::new(
                AppErrorCode::DbWriteFailed,
                format!("开启迁移事务 {version} 失败: {err}"),
            )
        })?;

        tx.execute_batch(sql).map_err(|err| {
            AppError::new(
                AppErrorCode::DbWriteFailed,
                format!("执行迁移脚本 {version} 失败: {err}"),
            )
        })?;

        tx.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
            params![version, now_unix_ms()],
        )
        .map_err(|err| {
            AppError::new(
                AppErrorCode::DbWriteFailed,
                format!("写入迁移记录 {version} 失败: {err}"),
            )
        })?;

        tx.commit().map_err(|err| {
            AppError::new(
                AppErrorCode::DbWriteFailed,
                format!("提交迁移事务 {version} 失败: {err}"),
            )
        })?;

        tracing::info!(migration = version, "applied database migration");
        applied_count += 1;
    }

    Ok(applied_count)
}

pub fn recover_orphans(conn: &mut Connection) -> AppResult<RecoverySummary> {
    let now = now_unix_ms();
    let tx = conn.transaction().map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("开启孤儿状态恢复事务失败: {err}"),
        )
    })?;

    let cancelled_decision = next_approval_decision(None, ApprovalDecision::Cancelled)?;
    let cancelled_approvals = tx
        .execute(
            "UPDATE approvals SET decision = ?1, resolved_at = ?2 WHERE resolved_at IS NULL",
            params![cancelled_decision.as_str(), now],
        )
        .map_err(|err| {
            AppError::new(
                AppErrorCode::DbWriteFailed,
                format!("恢复未决审批失败: {err}"),
            )
        })?;

    let cancelled_tool_status = next_tool_call_status(
        Some(ToolCallStatus::Running),
        ToolCallTransitionEvent::ProcessFailed,
    )?;
    let cancelled_tool_calls = tx
        .execute(
            "UPDATE tool_calls SET status = ?1, finished_at = ?2 WHERE status = 'running'",
            params![cancelled_tool_status.as_str(), now],
        )
        .map_err(|err| {
            AppError::new(
                AppErrorCode::DbWriteFailed,
                format!("恢复未决工具调用失败: {err}"),
            )
        })?;

    let orphan_sessions: Vec<(String, SessionStatus)> = {
        let mut stmt = tx
            .prepare(
                "SELECT id, status FROM sessions
                 WHERE status IN ('running', 'waiting_approval') AND deleted_at IS NULL",
            )
            .map_err(|err| {
                AppError::new(
                    AppErrorCode::DbWriteFailed,
                    format!("准备查询孤儿会话失败: {err}"),
                )
            })?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|err| {
                AppError::new(
                    AppErrorCode::DbWriteFailed,
                    format!("执行查询孤儿会话失败: {err}"),
                )
            })?;
        let mut collected = Vec::new();
        for row in rows {
            let (id, raw) = row.map_err(|err| {
                AppError::new(
                    AppErrorCode::DbWriteFailed,
                    format!("映射孤儿会话失败: {err}"),
                )
            })?;
            let status = SessionStatus::parse(&raw).ok_or_else(|| {
                AppError::new(
                    AppErrorCode::SessionStatusInvalid,
                    format!("孤儿会话 {id} 状态无法解析: {raw}"),
                )
            })?;
            collected.push((id, status));
        }
        collected
    };

    let mut recovered_sessions = 0usize;
    for (session_id, status) in orphan_sessions {
        let next = next_session_status(status, SessionTransitionEvent::StartupRecover)?;
        let changed = tx
            .execute(
                "UPDATE sessions
                 SET status = ?1, last_error = ?2, updated_at = ?3
                 WHERE id = ?4 AND status = ?5",
                params![
                    next.as_str(),
                    "上次运行意外中断",
                    now,
                    session_id,
                    status.as_str()
                ],
            )
            .map_err(|err| {
                AppError::new(
                    AppErrorCode::DbWriteFailed,
                    format!("恢复孤儿会话失败: {err}"),
                )
            })?;
        recovered_sessions += changed;
    }

    let interrupted_messages = tx
        .execute(
            "UPDATE messages SET status = 'interrupted', updated_at = ?1 WHERE status = 'streaming'",
            params![now],
        )
        .map_err(|err| {
            AppError::new(
                AppErrorCode::DbWriteFailed,
                format!("恢复未完成消息失败: {err}"),
            )
        })?;

    tx.commit().map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("提交孤儿状态恢复事务失败: {err}"),
        )
    })?;

    Ok(RecoverySummary {
        cancelled_approvals,
        cancelled_tool_calls,
        recovered_sessions,
        interrupted_messages,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    #[test]
    fn v001_migration_creates_all_9_tables() {
        let mut conn = open_in_memory().expect("open in-memory db");
        let applied = apply_migrations(&mut conn).expect("apply migrations");
        assert_eq!(applied, 2);

        let expected = [
            "agent_profiles",
            "app_settings",
            "approvals",
            "layout_state",
            "messages",
            "paired_devices",
            "remote_identity",
            "schema_migrations",
            "sessions",
            "spaces",
            "tool_calls",
        ];

        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .expect("prepare table query");
        let actual: Vec<String> = stmt
            .query_map([], |row| row.get(0))
            .expect("query tables")
            .collect::<Result<_, _>>()
            .expect("collect table names");

        assert_eq!(actual, expected);
    }

    #[test]
    fn v001_migration_is_idempotent() {
        let mut conn = open_in_memory().expect("open in-memory db");
        assert_eq!(apply_migrations(&mut conn).expect("first run"), 2);
        assert_eq!(apply_migrations(&mut conn).expect("second run"), 0);

        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |row| {
                row.get(0)
            })
            .expect("count migrations");
        assert_eq!(count, 2);
    }

    #[test]
    fn ac_09_02_recover_orphans_resets_running_and_pending_approvals() {
        let mut conn = open_in_memory().expect("open in-memory db");
        apply_migrations(&mut conn).expect("apply migrations");

        conn.execute(
            "INSERT INTO sessions (id, space_id, profile_id, agent_kind, title, cwd, status, created_at, updated_at)
             VALUES ('s1', 'sp1', 'p1', 'claude', 'run', 'e:\\\\repo', 'running', 1, 1),
                    ('s2', 'sp1', 'p1', 'codex', 'wait', 'e:\\\\repo', 'waiting_approval', 1, 1),
                    ('s3', 'sp1', 'p1', 'pi', 'ok', 'e:\\\\repo', 'done', 1, 1)",
            [],
        )
        .expect("insert sessions");

        conn.execute(
            "INSERT INTO approvals (id, session_id, external_request_id, kind, summary, created_at)
             VALUES ('a1', 's2', 'req-1', 'command_exec', 'run test', 1)",
            [],
        )
        .expect("insert pending approval");

        conn.execute(
            "INSERT INTO tool_calls (id, session_id, call_id, name, status, started_at)
             VALUES ('t1', 's1', 'call-1', 'shell', 'running', 1)",
            [],
        )
        .expect("insert running tool call");

        conn.execute(
            "INSERT INTO messages (id, session_id, seq, role, content, status, created_at, updated_at)
             VALUES ('m1', 's1', 1, 'assistant', 'partial', 'streaming', 1, 1),
                    ('m2', 's1', 2, 'assistant', 'done', 'complete', 1, 1)",
            [],
        )
        .expect("insert messages");

        let summary = recover_orphans(&mut conn).expect("recover orphans");
        assert_eq!(summary.recovered_sessions, 2);
        assert_eq!(summary.cancelled_approvals, 1);
        assert_eq!(summary.cancelled_tool_calls, 1);
        assert_eq!(summary.interrupted_messages, 1);

        let m1_status: String = conn
            .query_row("SELECT status FROM messages WHERE id = 'm1'", [], |row| {
                row.get(0)
            })
            .expect("query interrupted message");
        assert_eq!(m1_status, "interrupted");
        let m2_status: String = conn
            .query_row("SELECT status FROM messages WHERE id = 'm2'", [], |row| {
                row.get(0)
            })
            .expect("query complete message");
        assert_eq!(m2_status, "complete");

        let running_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sessions WHERE status IN ('running', 'waiting_approval')",
                [],
                |row| row.get(0),
            )
            .expect("query orphan sessions");
        assert_eq!(running_count, 0);

        let s3_status: String = conn
            .query_row("SELECT status FROM sessions WHERE id = 's3'", [], |row| {
                row.get(0)
            })
            .expect("query s3 status");
        assert_eq!(s3_status, "done");

        let decision: String = conn
            .query_row(
                "SELECT decision FROM approvals WHERE id = 'a1'",
                [],
                |row| row.get(0),
            )
            .expect("query approval decision");
        assert_eq!(decision, "cancelled");

        let tool_status: String = conn
            .query_row("SELECT status FROM tool_calls WHERE id = 't1'", [], |row| {
                row.get(0)
            })
            .expect("query tool status");
        assert_eq!(tool_status, "cancelled");
    }
}
