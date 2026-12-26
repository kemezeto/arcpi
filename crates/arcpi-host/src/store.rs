//! 会话运行时编排（原 `arcpi-ui::live_session` 下沉）：事件落库、状态机与审批决议。

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use arcpi_contract::{
    AgentEvent, AgentKind, AppError, AppErrorCode, AppResult, ApprovalDecision, MessageId,
    PermissionMode, ProfileId, SessionId, SessionStatus, SpaceId,
};
use arcpi_core::state_machine::SessionTransitionEvent as Transition;
use arcpi_core::{AppCore, SessionRecord};

/// C10：流式增量按 ≥500ms 批量刷盘，禁止逐 delta 写 SQLite。
const FLUSH_INTERVAL: Duration = Duration::from_millis(500);

struct AssistantDraft {
    message_id: MessageId,
    content: String,
    thinking: String,
    dirty: bool,
    last_flush: Instant,
}

/// 按 Agent 类型返回默认模板名称与可执行文件。
pub fn agent_default_profile(kind: AgentKind) -> (&'static str, &'static str) {
    match kind {
        AgentKind::Claude => ("Claude Code", "claude"),
        AgentKind::Codex => ("Codex", "codex"),
        AgentKind::Pi => ("Pi", "pi"),
    }
}

/// 复用或创建 Space 与指定类型 Agent Profile（供会话启动与侧栏项目添加共用）。
pub fn ensure_space_and_profile_for(
    core: &mut AppCore,
    kind: AgentKind,
    cwd: &str,
    project_name: &str,
) -> AppResult<(SpaceId, ProfileId)> {
    ensure_space_and_profile_with(core, kind, None, cwd, project_name)
}

/// 复用或创建 Space 与指定 Profile；显式 `preferred_profile` 必须存在且类型匹配，否则按类型回退。
pub fn ensure_space_and_profile_with(
    core: &mut AppCore,
    kind: AgentKind,
    preferred_profile: Option<&ProfileId>,
    cwd: &str,
    project_name: &str,
) -> AppResult<(SpaceId, ProfileId)> {
    let explicit = preferred_profile
        .and_then(|id| core.get_profile(id).ok().flatten())
        .filter(|profile| profile.kind == kind)
        .map(|profile| profile.id);
    let profile_id = match explicit {
        Some(id) => id,
        None => match core.list_profiles(50)?.into_iter().find(|p| p.kind == kind) {
            Some(profile) => profile.id,
            None => {
                let (name, executable) = agent_default_profile(kind);
                core.create_profile(
                    kind,
                    name,
                    executable,
                    None,
                    PermissionMode::Manual,
                    Vec::new(),
                )?
                .id
            }
        },
    };

    let space_id = match core.find_space_by_root_dir(cwd)? {
        Some(space) => space.id,
        None => {
            let mut name: String = project_name.trim().chars().take(32).collect();
            if name.is_empty() {
                name = "ArcPi".to_owned();
            }
            core.create_space(&name, cwd, "#638C7D", Some(&profile_id))?
                .id
        }
    };
    Ok((space_id, profile_id))
}

/// 复用或创建 Space 与默认 Claude Profile（供会话启动与侧栏项目添加共用）。
pub fn ensure_space_and_profile(
    core: &mut AppCore,
    cwd: &str,
    project_name: &str,
) -> AppResult<(SpaceId, ProfileId)> {
    ensure_space_and_profile_for(core, AgentKind::Claude, cwd, project_name)
}

/// Claude Code 真实会话的 Core 持久化编排器（UI 层唯一落库入口）。
#[derive(Default)]
pub struct ClaudeLiveStore {
    drafts: HashMap<SessionId, AssistantDraft>,
    /// 回合已收到 TurnCompleted 但仍有未决审批的会话；最后一条审批决议后补完 Running → Done。
    completed_pending: HashSet<SessionId>,
}

impl ClaudeLiveStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// 复用或创建 Space 与默认 Claude Profile。
    pub fn ensure_space_and_profile(
        &mut self,
        core: &mut AppCore,
        cwd: &str,
        project_name: &str,
    ) -> AppResult<(SpaceId, ProfileId)> {
        ensure_space_and_profile(core, cwd, project_name)
    }

    /// 创建指定 Agent 类型的真实会话记录（初始状态 Idle）。
    pub fn create_agent_session(
        &mut self,
        core: &mut AppCore,
        kind: AgentKind,
        cwd: &str,
        project_name: &str,
        title: &str,
    ) -> AppResult<SessionRecord> {
        self.create_agent_session_with_profile(core, kind, None, cwd, project_name, title)
    }

    pub fn create_agent_session_with_profile(
        &mut self,
        core: &mut AppCore,
        kind: AgentKind,
        preferred_profile: Option<&ProfileId>,
        cwd: &str,
        project_name: &str,
        title: &str,
    ) -> AppResult<SessionRecord> {
        let (space_id, profile_id) =
            ensure_space_and_profile_with(core, kind, preferred_profile, cwd, project_name)?;
        core.create_session(&space_id, &profile_id, title, cwd)
    }

    /// 创建真实 Claude 会话记录（初始状态 Idle）。
    pub fn create_claude_session(
        &mut self,
        core: &mut AppCore,
        cwd: &str,
        project_name: &str,
        title: &str,
    ) -> AppResult<SessionRecord> {
        self.create_agent_session(core, AgentKind::Claude, cwd, project_name, title)
    }

    /// 发送前持久化用户消息并驱动会话状态机。
    pub fn prepare_turn(
        &mut self,
        core: &mut AppCore,
        session_id: &SessionId,
        client_msg_id: &str,
        text: &str,
    ) -> AppResult<()> {
        if let Some(draft) = self.drafts.remove(session_id) {
            core.flush_assistant_message(
                &draft.message_id,
                &draft.content,
                &draft.thinking,
                "interrupted",
            )?;
        }
        self.completed_pending.remove(session_id);
        core.append_user_message(session_id, client_msg_id, text)?;
        if let Some(session) = core.get_session(session_id)? {
            if matches!(
                session.status,
                SessionStatus::Idle | SessionStatus::Done | SessionStatus::Error
            ) {
                core.transition_session(session_id, Transition::UserSentMessage, None)?;
            }
        }
        Ok(())
    }

    /// 将适配器事件落库（增量批刷 + 状态机 + 工具调用 + 审批）。
    pub fn on_agent_event(
        &mut self,
        core: &mut AppCore,
        session_id: &SessionId,
        event: &AgentEvent,
        now: Instant,
    ) -> AppResult<()> {
        match event {
            AgentEvent::SessionStarted {
                external_session_id,
                ..
            } => {
                core.set_session_external_id(session_id, external_session_id)?;
            }
            AgentEvent::ThinkingDelta { text } => {
                {
                    let draft = self.ensure_draft(core, session_id, now)?;
                    draft.thinking.push_str(text);
                    draft.dirty = true;
                }
                self.maybe_flush(core, session_id, now)?;
            }
            AgentEvent::MessageDelta { text } => {
                {
                    let draft = self.ensure_draft(core, session_id, now)?;
                    draft.content.push_str(text);
                    draft.dirty = true;
                }
                self.maybe_flush(core, session_id, now)?;
            }
            AgentEvent::ToolCallStarted {
                call_id,
                name,
                input_json,
            } => {
                let message_id = {
                    let draft = self.ensure_draft(core, session_id, now)?;
                    draft.message_id.clone()
                };
                core.upsert_tool_call_started(
                    session_id,
                    Some(&message_id),
                    call_id,
                    name,
                    input_json,
                )?;
            }
            AgentEvent::ToolCallFinished {
                call_id,
                output_text,
                is_error,
                inline_diff,
            } => {
                core.finish_tool_call(
                    session_id,
                    call_id,
                    output_text,
                    *is_error,
                    inline_diff.as_deref(),
                )?;
            }
            AgentEvent::ApprovalRequested {
                external_request_id,
                kind,
                summary,
                details_json,
                options,
            } => {
                core.record_approval_request(
                    session_id,
                    external_request_id,
                    *kind,
                    summary,
                    details_json,
                    options,
                )?;
                if let Some(session) = core.get_session(session_id)? {
                    if session.status == SessionStatus::Running {
                        core.transition_session(session_id, Transition::ApprovalRequested, None)?;
                    }
                }
            }
            AgentEvent::ApprovalCancelled {
                external_request_id,
            } => {
                self.resolve_approval(
                    core,
                    session_id,
                    external_request_id,
                    ApprovalDecision::Cancelled,
                )?;
            }
            AgentEvent::TurnCompleted { .. } => {
                self.finalize_draft(core, session_id, "complete")?;
                let has_pending = !core.list_pending_approvals(session_id, 1)?.is_empty();
                if let Some(session) = core.get_session(session_id)? {
                    if session.status == SessionStatus::Running && !has_pending {
                        core.transition_session(
                            session_id,
                            Transition::TurnCompleted {
                                has_remaining_pending: false,
                            },
                            None,
                        )?;
                    } else if has_pending {
                        // 记录“待审批完成后即可结束回合”，避免状态机守卫导致永久停留 Running
                        self.completed_pending.insert(session_id.clone());
                    }
                }
            }
            AgentEvent::TurnFailed { reason } => {
                self.finalize_draft(core, session_id, "error")?;
                self.completed_pending.remove(session_id);
                core.cancel_pending_for_session(session_id)?;
                if let Some(session) = core.get_session(session_id)? {
                    if matches!(
                        session.status,
                        SessionStatus::Running | SessionStatus::WaitingApproval
                    ) {
                        core.transition_session(
                            session_id,
                            Transition::ProcessFailed,
                            Some(reason),
                        )?;
                    }
                }
            }
            AgentEvent::ProtocolWarning { .. } => {}
            AgentEvent::SessionConfig { .. } => {}
            AgentEvent::SubagentStarted { .. }
            | AgentEvent::SubagentActivity { .. }
            | AgentEvent::SubagentFinished { .. }
            | AgentEvent::ContextCompaction { .. }
            | AgentEvent::PromptSuggestion { .. } => {}
            AgentEvent::ProcessExited {
                exit_code,
                stderr_summary,
            } => {
                self.finalize_draft(core, session_id, "interrupted")?;
                self.completed_pending.remove(session_id);
                core.cancel_pending_for_session(session_id)?;
                let raw_err = stderr_summary.as_deref().unwrap_or("").trim().to_owned();
                let has_error = !raw_err.is_empty() || exit_code.is_some_and(|c| c != 0);
                if let Some(session) = core.get_session(session_id)? {
                    let mid_turn = matches!(
                        session.status,
                        SessionStatus::Running | SessionStatus::WaitingApproval
                    );
                    let agent_label = match session.agent_kind {
                        AgentKind::Claude => "Claude Code",
                        AgentKind::Codex => "Codex",
                        AgentKind::Pi => "Pi",
                    };
                    if session.status != SessionStatus::Error && (mid_turn || has_error) {
                        let message = if !raw_err.is_empty() {
                            raw_err.chars().take(300).collect::<String>()
                        } else if let Some(code) = exit_code.filter(|c| *c != 0) {
                            format!("{agent_label} 进程异常退出（退出码：{code}）")
                        } else {
                            format!("{agent_label} 进程在运行中意外退出")
                        };
                        core.transition_session(
                            session_id,
                            Transition::ProcessFailed,
                            Some(&message),
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

    /// 周期刷盘：仅刷新距上次写入 ≥500ms 的脏草稿。
    pub fn flush_due(&mut self, core: &mut AppCore, now: Instant) -> AppResult<()> {
        let due: Vec<SessionId> = self
            .drafts
            .iter()
            .filter(|(_, draft)| {
                draft.dirty && now.saturating_duration_since(draft.last_flush) >= FLUSH_INTERVAL
            })
            .map(|(id, _)| id.clone())
            .collect();
        for session_id in due {
            if let Some(draft) = self.drafts.get_mut(&session_id) {
                core.flush_assistant_message(
                    &draft.message_id,
                    &draft.content,
                    &draft.thinking,
                    "streaming",
                )?;
                draft.dirty = false;
                draft.last_flush = now;
            }
        }
        Ok(())
    }

    /// C3：审批决议先在 SQLite 原子落定，仅当 `changed == 1` 才允许回传子进程。
    pub fn resolve_approval(
        &mut self,
        core: &mut AppCore,
        session_id: &SessionId,
        external_request_id: &str,
        decision: ApprovalDecision,
    ) -> AppResult<bool> {
        self.resolve_approval_with_feedback(core, session_id, external_request_id, decision, None)
    }

    /// 与 [`Self::resolve_approval`] 相同，但把可选的拒绝反馈一并写入 SQLite。
    pub fn resolve_approval_with_feedback(
        &mut self,
        core: &mut AppCore,
        session_id: &SessionId,
        external_request_id: &str,
        decision: ApprovalDecision,
        feedback: Option<&str>,
    ) -> AppResult<bool> {
        let Some(approval) = core.get_approval_by_external_id(session_id, external_request_id)?
        else {
            return Ok(false);
        };
        let changed = core.resolve_approval_once(&approval.id, decision, feedback)?;
        if !changed {
            return Ok(false);
        }
        let has_remaining = !core.list_pending_approvals(session_id, 1)?.is_empty();
        if let Some(session) = core.get_session(session_id)? {
            if session.status == SessionStatus::WaitingApproval {
                core.transition_session(
                    session_id,
                    Transition::ApprovalResolved {
                        has_remaining_pending: has_remaining,
                    },
                    None,
                )?;
                if !has_remaining && self.completed_pending.remove(session_id) {
                    core.transition_session(
                        session_id,
                        Transition::TurnCompleted {
                            has_remaining_pending: false,
                        },
                        None,
                    )?;
                }
            }
        }
        Ok(true)
    }

    /// 用户中断回合：刷盘 interrupted、关闭未决审批/工具、状态回到 Idle。
    pub fn interrupt(&mut self, core: &mut AppCore, session_id: &SessionId) -> AppResult<()> {
        self.finalize_draft(core, session_id, "interrupted")?;
        self.completed_pending.remove(session_id);
        core.cancel_pending_for_session(session_id)?;
        if let Some(session) = core.get_session(session_id)? {
            if matches!(
                session.status,
                SessionStatus::Running | SessionStatus::WaitingApproval
            ) {
                core.transition_session(session_id, Transition::TurnInterrupted, None)?;
            }
        }
        Ok(())
    }

    /// 启动/发送失败：刷盘 interrupted、关闭未决项，并把会话置为 Error。
    pub fn fail_session(
        &mut self,
        core: &mut AppCore,
        session_id: &SessionId,
        message: &str,
    ) -> AppResult<()> {
        self.finalize_draft(core, session_id, "interrupted")?;
        self.completed_pending.remove(session_id);
        core.cancel_pending_for_session(session_id)?;
        if let Some(session) = core.get_session(session_id)? {
            if session.status != SessionStatus::Error {
                core.transition_session(session_id, Transition::ProcessFailed, Some(message))?;
            }
        }
        Ok(())
    }

    fn ensure_draft(
        &mut self,
        core: &mut AppCore,
        session_id: &SessionId,
        now: Instant,
    ) -> AppResult<&mut AssistantDraft> {
        if self.drafts.contains_key(session_id) {
            return self
                .drafts
                .get_mut(session_id)
                .ok_or_else(|| AppError::new(AppErrorCode::DbWriteFailed, "助手消息草稿状态丢失"));
        }
        let record = core.begin_assistant_message(session_id)?;
        self.drafts.insert(
            session_id.clone(),
            AssistantDraft {
                message_id: record.id,
                content: String::new(),
                thinking: String::new(),
                dirty: false,
                last_flush: now,
            },
        );
        self.drafts
            .get_mut(session_id)
            .ok_or_else(|| AppError::new(AppErrorCode::DbWriteFailed, "助手消息草稿写入失败"))
    }

    fn maybe_flush(
        &mut self,
        core: &mut AppCore,
        session_id: &SessionId,
        now: Instant,
    ) -> AppResult<()> {
        let Some(draft) = self.drafts.get_mut(session_id) else {
            return Ok(());
        };
        if draft.dirty && now.saturating_duration_since(draft.last_flush) >= FLUSH_INTERVAL {
            core.flush_assistant_message(
                &draft.message_id,
                &draft.content,
                &draft.thinking,
                "streaming",
            )?;
            draft.dirty = false;
            draft.last_flush = now;
        }
        Ok(())
    }

    fn finalize_draft(
        &mut self,
        core: &mut AppCore,
        session_id: &SessionId,
        status: &str,
    ) -> AppResult<()> {
        if let Some(draft) = self.drafts.remove(session_id) {
            core.flush_assistant_message(
                &draft.message_id,
                &draft.content,
                &draft.thinking,
                status,
            )?;
        }
        Ok(())
    }
}
