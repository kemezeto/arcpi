use arcpi_contract::{
    AppError, AppErrorCode, AppResult, ApprovalDecision, ApprovalId, ApprovalKind, ApprovalOption,
    MessageId, SessionId,
};
use rusqlite::{params, OptionalExtension};

use crate::models::{ApprovalRecord, MessageRecord};
use crate::services::{db_err, now_unix_ms, AppCore};

fn parse_approval_kind(raw: &str) -> ApprovalKind {
    match raw {
        "file_change" => ApprovalKind::FileChange,
        "permission" => ApprovalKind::Permission,
        "user_input" => ApprovalKind::UserInput,
        _ => ApprovalKind::CommandExec,
    }
}

fn parse_approval_decision(raw: &str) -> Option<ApprovalDecision> {
    match raw {
        "allow_once" => Some(ApprovalDecision::AllowOnce),
        "allow_always" => Some(ApprovalDecision::AllowAlways),
        "deny" => Some(ApprovalDecision::Deny),
        "cancelled" => Some(ApprovalDecision::Cancelled),
        _ => None,
    }
}

impl AppCore {
    /// 幂等插入用户消息（校验非空、检查已归档、按 client_msg_id 去重）。
    pub fn append_user_message(
        &mut self,
        session_id: &SessionId,
        client_msg_id: &str,
        content: &str,
    ) -> AppResult<MessageRecord> {
        let trimmed = content.trim();
        if trimmed.is_empty() {
            return Err(AppError::new(AppErrorCode::InputEmpty, "发送内容不能为空"));
        }

        let session = self
            .get_session(session_id)?
            .ok_or_else(|| AppError::new(AppErrorCode::SessionStatusInvalid, "会话不存在"))?;
        if session.archived_at.is_some() {
            return Err(AppError::new(
                AppErrorCode::SessionArchivedReadonly,
                "会话已归档，请先恢复后再发送",
            ));
        }

        if let Some(existing) = self.find_message_by_client_id(client_msg_id)? {
            return Ok(existing);
        }

        let next_seq: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(seq), 0) + 1 FROM messages WHERE session_id = ?1",
                params![session_id.as_str()],
                |row| row.get(0),
            )
            .map_err(|e| db_err("计算消息 seq 失败", e))?;

        let now = now_unix_ms();
        let record = MessageRecord {
            id: MessageId::new_v7(),
            session_id: session_id.clone(),
            seq: next_seq,
            role: "user".to_owned(),
            content: content.to_owned(),
            thinking: String::new(),
            status: "complete".to_owned(),
            client_msg_id: Some(client_msg_id.to_owned()),
            created_at: now,
            updated_at: now,
        };

        self.conn
            .execute(
                "INSERT INTO messages (id, session_id, seq, role, content, thinking, status, client_msg_id, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    record.id.as_str(),
                    record.session_id.as_str(),
                    record.seq,
                    record.role,
                    record.content,
                    record.thinking,
                    record.status,
                    record.client_msg_id,
                    record.created_at,
                    record.updated_at,
                ],
            )
            .map_err(|e| db_err("写入用户消息失败", e))?;

        Ok(record)
    }

    fn find_message_by_client_id(&self, client_msg_id: &str) -> AppResult<Option<MessageRecord>> {
        self.conn
            .query_row(
                "SELECT id, session_id, seq, role, content, thinking, status, client_msg_id, created_at, updated_at
                 FROM messages
                 WHERE client_msg_id = ?1",
                params![client_msg_id],
                |row| {
                    Ok(MessageRecord {
                        id: MessageId::from_raw(row.get::<_, String>(0)?),
                        session_id: SessionId::from_raw(row.get::<_, String>(1)?),
                        seq: row.get(2)?,
                        role: row.get(3)?,
                        content: row.get(4)?,
                        thinking: row.get(5)?,
                        status: row.get(6)?,
                        client_msg_id: row.get(7)?,
                        created_at: row.get(8)?,
                        updated_at: row.get(9)?,
                    })
                },
            )
            .optional()
            .map_err(|e| db_err("按 client_msg_id 查询消息失败", e))
    }

    /// 游标分页查询历史消息（按 seq 倒序取页后再反转为正序渲染）。
    pub fn list_messages_page(
        &self,
        session_id: &SessionId,
        before_seq: Option<i64>,
        limit: usize,
    ) -> AppResult<Vec<MessageRecord>> {
        let mut stmt = if before_seq.is_some() {
            self.conn.prepare(
                "SELECT id, session_id, seq, role, content, thinking, status, client_msg_id, created_at, updated_at
                 FROM messages
                 WHERE session_id = ?1 AND seq < ?2
                 ORDER BY seq DESC
                 LIMIT ?3",
            )
        } else {
            self.conn.prepare(
                "SELECT id, session_id, seq, role, content, thinking, status, client_msg_id, created_at, updated_at
                 FROM messages
                 WHERE session_id = ?1
                 ORDER BY seq DESC
                 LIMIT ?2",
            )
        }
        .map_err(|e| db_err("准备分页查询消息失败", e))?;

        let map_row = |row: &rusqlite::Row<'_>| {
            Ok(MessageRecord {
                id: MessageId::from_raw(row.get::<_, String>(0)?),
                session_id: SessionId::from_raw(row.get::<_, String>(1)?),
                seq: row.get(2)?,
                role: row.get(3)?,
                content: row.get(4)?,
                thinking: row.get(5)?,
                status: row.get(6)?,
                client_msg_id: row.get(7)?,
                created_at: row.get(8)?,
                updated_at: row.get(9)?,
            })
        };

        let mut records = match before_seq {
            Some(cursor) => stmt
                .query_map(params![session_id.as_str(), cursor, limit as i64], map_row)
                .map_err(|e| db_err("执行游标分页查询消息失败", e))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| db_err("映射消息失败", e))?,
            None => stmt
                .query_map(params![session_id.as_str(), limit as i64], map_row)
                .map_err(|e| db_err("执行首页查询消息失败", e))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| db_err("映射消息失败", e))?,
        };
        records.reverse();
        Ok(records)
    }

    pub fn record_approval_request(
        &mut self,
        session_id: &SessionId,
        external_request_id: &str,
        kind: ApprovalKind,
        summary: &str,
        details_json: &str,
        options: &[ApprovalOption],
    ) -> AppResult<ApprovalRecord> {
        let kind_str = match kind {
            ApprovalKind::CommandExec => "command_exec",
            ApprovalKind::FileChange => "file_change",
            ApprovalKind::Permission => "permission",
            ApprovalKind::UserInput => "user_input",
        };
        let options_json =
            serde_json::to_string(options).map_err(|e| db_err("序列化审批选项失败", e))?;
        let now = now_unix_ms();
        let id = ApprovalId::new_v7();

        self.conn
            .execute(
                "INSERT OR IGNORE INTO approvals (id, session_id, external_request_id, kind, summary, details_json, options_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    id.as_str(),
                    session_id.as_str(),
                    external_request_id,
                    kind_str,
                    summary,
                    details_json,
                    options_json,
                    now,
                ],
            )
            .map_err(|e| db_err("写入审批请求失败", e))?;

        self.conn
            .query_row(
                "SELECT id, session_id, external_request_id, kind, summary, details_json, options_json, decision, feedback, created_at, resolved_at
                 FROM approvals
                 WHERE session_id = ?1 AND external_request_id = ?2",
                params![session_id.as_str(), external_request_id],
                |row| {
                    let kind_raw: String = row.get(3)?;
                    let options_raw: String = row.get(6)?;
                    let decision_raw: Option<String> = row.get(7)?;
                    Ok(ApprovalRecord {
                        id: ApprovalId::from_raw(row.get::<_, String>(0)?),
                        session_id: SessionId::from_raw(row.get::<_, String>(1)?),
                        external_request_id: row.get(2)?,
                        kind: parse_approval_kind(&kind_raw),
                        summary: row.get(4)?,
                        details_json: row.get(5)?,
                        options: serde_json::from_str(&options_raw).unwrap_or_default(),
                        decision: decision_raw.as_deref().and_then(parse_approval_decision),
                        feedback: row.get(8)?,
                        created_at: row.get(9)?,
                        resolved_at: row.get(10)?,
                    })
                },
            )
            .map_err(|e| db_err("回查审批请求失败", e))
    }

    /// 原子审批决议（C3）：仅当受影响行数 == 1 时返回 true，允许调用方写回子进程。
    pub fn resolve_approval_once(
        &mut self,
        approval_id: &ApprovalId,
        decision: ApprovalDecision,
        feedback: Option<&str>,
    ) -> AppResult<bool> {
        let changed = self
            .conn
            .execute(
                "UPDATE approvals
                 SET decision = ?1, feedback = ?2, resolved_at = ?3
                 WHERE id = ?4 AND resolved_at IS NULL",
                params![
                    decision.as_str(),
                    feedback,
                    now_unix_ms(),
                    approval_id.as_str()
                ],
            )
            .map_err(|e| db_err("原子更新审批结果失败", e))?;
        Ok(changed == 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcpi_contract::{AgentKind, PermissionMode};

    fn setup_session() -> (AppCore, SessionId) {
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
            .create_session(&space.id, &profile.id, "chat", &cwd)
            .expect("session");
        (core, session.id)
    }

    #[test]
    fn ac_04_04_empty_message_rejected_and_client_id_idempotent() {
        let (mut core, session_id) = setup_session();
        let err = core
            .append_user_message(&session_id, "c-empty", "  \n\t ")
            .expect_err("blank rejected");
        assert_eq!(err.code, AppErrorCode::InputEmpty);

        let first = core
            .append_user_message(&session_id, "c-1", "hello")
            .expect("first");
        let second = core
            .append_user_message(&session_id, "c-1", "hello")
            .expect("duplicate");
        assert_eq!(first.id, second.id);

        let page = core
            .list_messages_page(&session_id, None, 20)
            .expect("list page");
        assert_eq!(page.len(), 1);
    }

    #[test]
    fn ac_06_03_approval_double_resolve_is_idempotent() {
        let (mut core, session_id) = setup_session();
        let approval = core
            .record_approval_request(
                &session_id,
                "req-42",
                ApprovalKind::CommandExec,
                "cargo test",
                "{}",
                &[],
            )
            .expect("record approval");

        assert!(core
            .resolve_approval_once(&approval.id, ApprovalDecision::AllowOnce, None)
            .expect("first resolve"));
        assert!(!core
            .resolve_approval_once(&approval.id, ApprovalDecision::Deny, Some("late"))
            .expect("second resolve ignored"));

        let stored_decision: String = core
            .conn()
            .query_row(
                "SELECT decision FROM approvals WHERE id = ?1",
                params![approval.id.as_str()],
                |row| row.get(0),
            )
            .expect("requery decision");
        assert_eq!(stored_decision, "allow_once");
    }

    #[test]
    fn ac_09_01_message_pagination_uses_seq_cursor() {
        let (mut core, session_id) = setup_session();
        for i in 1..=5 {
            core.append_user_message(&session_id, &format!("c-{i}"), &format!("msg-{i}"))
                .expect("append");
        }

        let latest = core
            .list_messages_page(&session_id, None, 2)
            .expect("latest page");
        let latest_seqs: Vec<i64> = latest.iter().map(|m| m.seq).collect();
        assert_eq!(latest_seqs, vec![4, 5]);

        let older = core
            .list_messages_page(&session_id, Some(4), 2)
            .expect("older page");
        let older_seqs: Vec<i64> = older.iter().map(|m| m.seq).collect();
        assert_eq!(older_seqs, vec![2, 3]);
    }
}
