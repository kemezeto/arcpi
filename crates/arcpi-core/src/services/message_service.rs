use arcpi_contract::{
    AppError, AppErrorCode, AppResult, ApprovalDecision, ApprovalId, ApprovalKind, ApprovalOption,
    MessageId, SessionId, ToolCallId, ToolCallStatus,
};
use rusqlite::{params, OptionalExtension};

use crate::models::{ApprovalRecord, MessageRecord, ToolCallRecord};
use crate::services::{db_err, now_unix_ms, AppCore};
use crate::state_machine::{
    next_approval_decision, next_tool_call_status, ToolCallTransitionEvent,
};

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

    /// 按会话 + 外部请求 ID 查询审批记录（含已决议），用于 UI 取得 `ApprovalId` 走原子决议。
    pub fn get_approval_by_external_id(
        &self,
        session_id: &SessionId,
        external_request_id: &str,
    ) -> AppResult<Option<ApprovalRecord>> {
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
            .optional()
            .map_err(|e| db_err("按外部请求 ID 查询审批失败", e))
    }

    /// 原子审批决议（C2/C3）：仅当受影响行数 == 1 时返回 true，允许调用方写回子进程。
    pub fn resolve_approval_once(
        &mut self,
        approval_id: &ApprovalId,
        decision: ApprovalDecision,
        feedback: Option<&str>,
    ) -> AppResult<bool> {
        let current: Option<Option<String>> = self
            .conn
            .query_row(
                "SELECT decision FROM approvals WHERE id = ?1",
                params![approval_id.as_str()],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| db_err("查询审批当前决议失败", e))?;
        let Some(current_raw) = current else {
            return Ok(false);
        };
        let current_decision = current_raw.as_deref().and_then(parse_approval_decision);
        if current_decision.is_some() {
            // 已决议：按幂等语义返回 false，不覆盖首次决策
            return Ok(false);
        }
        let next_decision = next_approval_decision(current_decision, decision)?;
        let changed = self
            .conn
            .execute(
                "UPDATE approvals
                 SET decision = ?1, feedback = ?2, resolved_at = ?3
                 WHERE id = ?4 AND resolved_at IS NULL",
                params![
                    next_decision.as_str(),
                    feedback,
                    now_unix_ms(),
                    approval_id.as_str()
                ],
            )
            .map_err(|e| db_err("原子更新审批结果失败", e))?;
        Ok(changed == 1)
    }

    pub fn set_session_external_id(
        &mut self,
        session_id: &SessionId,
        external_session_id: &str,
    ) -> AppResult<()> {
        self.conn
            .execute(
                "UPDATE sessions SET external_session_id = ?1, updated_at = ?2 WHERE id = ?3",
                params![external_session_id, now_unix_ms(), session_id.as_str()],
            )
            .map_err(|e| db_err("更新外部会话 ID 失败", e))?;
        Ok(())
    }

    /// 清除会话的外部会话 ID（恢复点失效后降级重启使用）。
    pub fn clear_session_external_id(&mut self, session_id: &SessionId) -> AppResult<()> {
        self.conn
            .execute(
                "UPDATE sessions SET external_session_id = NULL, updated_at = ?1 WHERE id = ?2",
                params![now_unix_ms(), session_id.as_str()],
            )
            .map_err(|e| db_err("清除外部会话 ID 失败", e))?;
        Ok(())
    }

    /// 创建一条流式助手消息占位，后续通过 flush_assistant_message 批量更新同一行（C10）。
    pub fn begin_assistant_message(&mut self, session_id: &SessionId) -> AppResult<MessageRecord> {
        let next_seq: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(seq), 0) + 1 FROM messages WHERE session_id = ?1",
                params![session_id.as_str()],
                |row| row.get(0),
            )
            .map_err(|e| db_err("计算助手消息 seq 失败", e))?;
        let now = now_unix_ms();
        let record = MessageRecord {
            id: MessageId::new_v7(),
            session_id: session_id.clone(),
            seq: next_seq,
            role: "assistant".to_owned(),
            content: String::new(),
            thinking: String::new(),
            status: "streaming".to_owned(),
            client_msg_id: None,
            created_at: now,
            updated_at: now,
        };
        self.conn
            .execute(
                "INSERT INTO messages (id, session_id, seq, role, content, thinking, status, client_msg_id, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8, ?9)",
                params![
                    record.id.as_str(),
                    record.session_id.as_str(),
                    record.seq,
                    record.role,
                    record.content,
                    record.thinking,
                    record.status,
                    record.created_at,
                    record.updated_at,
                ],
            )
            .map_err(|e| db_err("创建流式助手消息失败", e))?;
        Ok(record)
    }

    pub fn flush_assistant_message(
        &mut self,
        message_id: &MessageId,
        content: &str,
        thinking: &str,
        status: &str,
    ) -> AppResult<()> {
        self.conn
            .execute(
                "UPDATE messages SET content = ?1, thinking = ?2, status = ?3, updated_at = ?4 WHERE id = ?5",
                params![content, thinking, status, now_unix_ms(), message_id.as_str()],
            )
            .map_err(|e| db_err("刷盘助手消息失败", e))?;
        Ok(())
    }

    pub fn upsert_tool_call_started(
        &mut self,
        session_id: &SessionId,
        message_id: Option<&MessageId>,
        call_id: &str,
        name: &str,
        input_json: &str,
    ) -> AppResult<()> {
        let started = next_tool_call_status(None, ToolCallTransitionEvent::Started)?;
        self.conn
            .execute(
                "INSERT OR IGNORE INTO tool_calls (id, session_id, message_id, call_id, name, input_json, status, started_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    ToolCallId::new_v7().as_str(),
                    session_id.as_str(),
                    message_id.map(MessageId::as_str),
                    call_id,
                    name,
                    input_json,
                    started.as_str(),
                    now_unix_ms(),
                ],
            )
            .map_err(|e| db_err("写入工具调用开始失败", e))?;
        Ok(())
    }

    pub fn finish_tool_call(
        &mut self,
        session_id: &SessionId,
        call_id: &str,
        output_text: &str,
        is_error: bool,
        inline_diff: Option<&str>,
    ) -> AppResult<()> {
        let current_raw: Option<String> = self
            .conn
            .query_row(
                "SELECT status FROM tool_calls WHERE session_id = ?1 AND call_id = ?2",
                params![session_id.as_str(), call_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| db_err("查询当前工具调用状态失败", e))?;
        let Some(current_raw) = current_raw else {
            return Ok(());
        };
        let current = match current_raw.as_str() {
            "succeeded" => ToolCallStatus::Succeeded,
            "failed" => ToolCallStatus::Failed,
            "cancelled" => ToolCallStatus::Cancelled,
            _ => ToolCallStatus::Running,
        };
        if current != ToolCallStatus::Running {
            // 终态不可回退：重复结束事件幂等忽略
            return Ok(());
        }
        let status = next_tool_call_status(
            Some(current),
            ToolCallTransitionEvent::Finished { is_error },
        )?;
        let bytes = output_text.len() as i64;
        self.conn
            .execute(
                "UPDATE tool_calls
                 SET output_text = ?1, output_bytes = ?2, inline_diff = ?3, status = ?4, is_error = ?5, finished_at = ?6
                 WHERE session_id = ?7 AND call_id = ?8 AND status = 'running'",
                params![
                    output_text,
                    bytes,
                    inline_diff,
                    status.as_str(),
                    i64::from(is_error),
                    now_unix_ms(),
                    session_id.as_str(),
                    call_id,
                ],
            )
            .map_err(|e| db_err("更新工具调用结束失败", e))?;
        Ok(())
    }

    pub fn list_tool_calls(
        &self,
        session_id: &SessionId,
        limit: usize,
    ) -> AppResult<Vec<ToolCallRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, session_id, message_id, call_id, name, input_json, output_text, output_bytes, inline_diff, status, is_error, started_at, finished_at
                 FROM tool_calls
                 WHERE session_id = ?1
                 ORDER BY started_at ASC
                 LIMIT ?2",
            )
            .map_err(|e| db_err("准备查询工具调用列表失败", e))?;

        let rows = stmt
            .query_map(params![session_id.as_str(), limit as i64], |row| {
                let status_raw: String = row.get(9)?;
                let status = match status_raw.as_str() {
                    "succeeded" => ToolCallStatus::Succeeded,
                    "failed" => ToolCallStatus::Failed,
                    "cancelled" => ToolCallStatus::Cancelled,
                    _ => ToolCallStatus::Running,
                };
                Ok(ToolCallRecord {
                    id: ToolCallId::from_raw(row.get::<_, String>(0)?),
                    session_id: SessionId::from_raw(row.get::<_, String>(1)?),
                    message_id: row.get::<_, Option<String>>(2)?.map(MessageId::from_raw),
                    call_id: row.get(3)?,
                    name: row.get(4)?,
                    input_json: row.get(5)?,
                    output_text: row.get(6)?,
                    output_bytes: row.get(7)?,
                    inline_diff: row.get(8)?,
                    status,
                    is_error: row.get::<_, i64>(10)? != 0,
                    started_at: row.get(11)?,
                    finished_at: row.get(12)?,
                })
            })
            .map_err(|e| db_err("执行查询工具调用列表失败", e))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| db_err("映射工具调用失败", e))
    }

    /// 查询最近 N 条工具调用（按开始时间倒序取最新，结果按时间正序返回）。
    pub fn list_recent_tool_calls(
        &self,
        session_id: &SessionId,
        limit: usize,
    ) -> AppResult<Vec<ToolCallRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, session_id, message_id, call_id, name, input_json, output_text, output_bytes, inline_diff, status, is_error, started_at, finished_at
                 FROM tool_calls
                 WHERE session_id = ?1
                 ORDER BY started_at DESC, id DESC
                 LIMIT ?2",
            )
            .map_err(|e| db_err("准备查询最近工具调用失败", e))?;
        let rows = stmt
            .query_map(params![session_id.as_str(), limit as i64], |row| {
                let status_raw: String = row.get(9)?;
                let status = match status_raw.as_str() {
                    "succeeded" => ToolCallStatus::Succeeded,
                    "failed" => ToolCallStatus::Failed,
                    "cancelled" => ToolCallStatus::Cancelled,
                    _ => ToolCallStatus::Running,
                };
                Ok(ToolCallRecord {
                    id: ToolCallId::from_raw(row.get::<_, String>(0)?),
                    session_id: SessionId::from_raw(row.get::<_, String>(1)?),
                    message_id: row.get::<_, Option<String>>(2)?.map(MessageId::from_raw),
                    call_id: row.get(3)?,
                    name: row.get(4)?,
                    input_json: row.get(5)?,
                    output_text: row.get(6)?,
                    output_bytes: row.get(7)?,
                    inline_diff: row.get(8)?,
                    status,
                    is_error: row.get::<_, i64>(10)? != 0,
                    started_at: row.get(11)?,
                    finished_at: row.get(12)?,
                })
            })
            .map_err(|e| db_err("执行查询最近工具调用失败", e))?;
        let mut records = rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| db_err("映射最近工具调用失败", e))?;
        records.reverse();
        Ok(records)
    }

    pub fn list_pending_approvals(
        &self,
        session_id: &SessionId,
        limit: usize,
    ) -> AppResult<Vec<ApprovalRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, session_id, external_request_id, kind, summary, details_json, options_json, decision, feedback, created_at, resolved_at
                 FROM approvals
                 WHERE session_id = ?1 AND resolved_at IS NULL
                 ORDER BY created_at ASC
                 LIMIT ?2",
            )
            .map_err(|e| db_err("准备查询待审批列表失败", e))?;

        let rows = stmt
            .query_map(params![session_id.as_str(), limit as i64], |row| {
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
            })
            .map_err(|e| db_err("执行查询待审批列表失败", e))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| db_err("映射待审批列表失败", e))
    }

    /// 进程退出或中断回合时同步关闭未决审批与运行中工具调用（门禁 2 走查问题 ③）。
    pub fn cancel_pending_for_session(
        &mut self,
        session_id: &SessionId,
    ) -> AppResult<(usize, usize)> {
        let now = now_unix_ms();
        let cancelled_decision = next_approval_decision(None, ApprovalDecision::Cancelled)?;
        let cancelled_tool_status = next_tool_call_status(
            Some(ToolCallStatus::Running),
            ToolCallTransitionEvent::Interrupted,
        )?;
        let tx = self
            .conn
            .transaction()
            .map_err(|e| db_err("开启清理未决项事务失败", e))?;
        let cancelled_approvals = tx
            .execute(
                "UPDATE approvals SET decision = ?1, resolved_at = ?2
                 WHERE session_id = ?3 AND resolved_at IS NULL",
                params![cancelled_decision.as_str(), now, session_id.as_str()],
            )
            .map_err(|e| db_err("取消会话未决审批失败", e))?;
        let cancelled_tools = tx
            .execute(
                "UPDATE tool_calls SET status = ?1, finished_at = ?2
                 WHERE session_id = ?3 AND status = 'running'",
                params![cancelled_tool_status.as_str(), now, session_id.as_str()],
            )
            .map_err(|e| db_err("取消会话运行中工具调用失败", e))?;
        tx.commit().map_err(|e| db_err("提交清理事务失败", e))?;
        Ok((cancelled_approvals, cancelled_tools))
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

    #[test]
    fn assistant_stream_flush_updates_single_message_row() {
        let (mut core, session_id) = setup_session();
        let msg = core
            .begin_assistant_message(&session_id)
            .expect("begin assistant");
        core.flush_assistant_message(&msg.id, "hi ", "think ", "streaming")
            .expect("flush 1");
        core.flush_assistant_message(&msg.id, "hi world", "think done", "complete")
            .expect("flush 2");

        let page = core
            .list_messages_page(&session_id, None, 10)
            .expect("list page");
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].content, "hi world");
        assert_eq!(page[0].thinking, "think done");
        assert_eq!(page[0].status, "complete");
    }

    #[test]
    fn tool_call_lifecycle_records_inline_diff_and_error_flag() {
        let (mut core, session_id) = setup_session();
        core.upsert_tool_call_started(&session_id, None, "c1", "Edit", r#"{"file":"a.rs"}"#)
            .expect("start tool");
        core.finish_tool_call(&session_id, "c1", "applied", false, Some("- a\n+ b"))
            .expect("finish tool");

        core.upsert_tool_call_started(&session_id, None, "c2", "Bash", r#"{"cmd":"bad"}"#)
            .expect("start err tool");
        core.finish_tool_call(&session_id, "c2", "boom", true, None)
            .expect("finish err tool");

        let tools = core.list_tool_calls(&session_id, 20).expect("list tools");
        assert_eq!(tools.len(), 2);
        assert_eq!(tools[0].status, ToolCallStatus::Succeeded);
        assert_eq!(tools[0].inline_diff.as_deref(), Some("- a\n+ b"));
        assert!(!tools[0].is_error);
        assert_eq!(tools[1].status, ToolCallStatus::Failed);
        assert!(tools[1].is_error);
    }

    #[test]
    fn recent_tool_calls_returns_latest_chronological_subset() {
        let (mut core, session_id) = setup_session();
        for idx in 1..=3 {
            core.upsert_tool_call_started(
                &session_id,
                None,
                &format!("c{idx}"),
                &format!("Tool{idx}"),
                "{}",
            )
            .expect("start tool");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let recent = core
            .list_recent_tool_calls(&session_id, 2)
            .expect("recent tools");
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].call_id, "c2");
        assert_eq!(recent[1].call_id, "c3");
    }

    #[test]
    fn cancel_pending_on_exit_clears_approvals_and_running_tools() {
        let (mut core, session_id) = setup_session();
        core.record_approval_request(
            &session_id,
            "req-x",
            ApprovalKind::CommandExec,
            "run",
            "{}",
            &[],
        )
        .expect("record approval");
        core.upsert_tool_call_started(&session_id, None, "tc-x", "Bash", "{}")
            .expect("start tool");

        let (ap, tc) = core
            .cancel_pending_for_session(&session_id)
            .expect("cancel pending");
        assert_eq!(ap, 1);
        assert_eq!(tc, 1);
        assert!(core
            .list_pending_approvals(&session_id, 10)
            .expect("pending")
            .is_empty());
        let tools = core.list_tool_calls(&session_id, 10).expect("tools");
        assert_eq!(tools[0].status, ToolCallStatus::Cancelled);
    }

    #[test]
    fn clear_session_external_id_removes_resume_point() {
        let (mut core, session_id) = setup_session();
        core.set_session_external_id(&session_id, "ext-resume-point")
            .expect("set external id");
        let saved = core.get_session(&session_id).expect("get").expect("exists");
        assert_eq!(
            saved.external_session_id.as_deref(),
            Some("ext-resume-point")
        );

        core.clear_session_external_id(&session_id)
            .expect("clear external id");
        let cleared = core.get_session(&session_id).expect("get").expect("exists");
        assert!(cleared.external_session_id.is_none());
    }

    #[test]
    fn get_approval_by_external_id_returns_record_and_resolved_decision() {
        let (mut core, session_id) = setup_session();
        let created = core
            .record_approval_request(
                &session_id,
                "req-lookup",
                ApprovalKind::Permission,
                "Read file",
                "{}",
                &[],
            )
            .expect("record approval");
        let found = core
            .get_approval_by_external_id(&session_id, "req-lookup")
            .expect("lookup")
            .expect("exists");
        assert_eq!(found.id, created.id);
        assert!(found.decision.is_none());

        assert!(core
            .resolve_approval_once(&found.id, ApprovalDecision::AllowOnce, None)
            .expect("resolve"));
        let resolved = core
            .get_approval_by_external_id(&session_id, "req-lookup")
            .expect("lookup resolved")
            .expect("exists");
        assert_eq!(resolved.decision, Some(ApprovalDecision::AllowOnce));
        assert!(core
            .get_approval_by_external_id(&session_id, "req-missing")
            .expect("lookup missing")
            .is_none());
    }
}
