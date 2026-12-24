use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use arcpi_contract::{
    AgentEvent, AgentKind, AppError, AppErrorCode, AppResult, ApprovalDecision, ApprovalKind,
    MessageId, PermissionMode, ProfileId, SessionId, SessionStatus, SpaceId, ToolCallStatus,
};
use arcpi_core::state_machine::SessionTransitionEvent as Transition;
use arcpi_core::{AppCore, MessageRecord, SessionRecord, ToolCallRecord};

use crate::fm_state::{
    map_tool_kind_and_label, refresh_trace_summary, summarize_inline, summarize_tool_input,
    ChatMessageItem, ChatThread, DiffLineKind, LivePhase, PendingApproval, TraceGroup, TraceKind,
    TraceStatus, TraceStep,
};
use crate::input::TextFieldState;

/// C10：流式增量按 ≥500ms 批量刷盘，禁止逐 delta 写 SQLite。
const FLUSH_INTERVAL: Duration = Duration::from_millis(500);
const MESSAGE_PAGE_SIZE: usize = 200;
const MESSAGE_PAGE_LIMIT: usize = 20;
const TOOL_CALL_LIMIT: usize = 5000;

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
            | AgentEvent::ContextCompaction { .. } => {}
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
        let Some(approval) = core.get_approval_by_external_id(session_id, external_request_id)?
        else {
            return Ok(false);
        };
        let changed = core.resolve_approval_once(&approval.id, decision, None)?;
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

fn alloc_ui_id(next_id: &mut u64) -> u64 {
    let id = *next_id;
    *next_id += 1;
    id
}

fn approval_kind_label(kind: ApprovalKind) -> &'static str {
    match kind {
        ApprovalKind::CommandExec => "命令执行",
        ApprovalKind::FileChange => "文件修改",
        ApprovalKind::Permission => "工具调用",
        ApprovalKind::UserInput => "用户输入",
    }
}

fn format_tool_duration(ms: i64) -> String {
    let clamped = ms.max(0);
    if clamped < 1000 {
        format!("{clamped}ms")
    } else {
        format!("{:.1}s", clamped as f64 / 1000.0)
    }
}

fn step_from_tool_call(call: ToolCallRecord, next_id: &mut u64) -> TraceStep {
    let (kind, label) = map_tool_kind_and_label(&call.name);
    let detail = summarize_tool_input(&call.name, &call.input_json);
    let duration = call
        .finished_at
        .map(|end| format_tool_duration(end.saturating_sub(call.started_at)));
    let mut step = TraceStep::simple(
        alloc_ui_id(next_id),
        kind,
        label,
        &detail,
        duration.as_deref(),
    );
    step.command_text = Some(format!("[{}] {detail}", call.call_id));
    step.status = if call.is_error {
        TraceStatus::Failed
    } else if matches!(
        call.status,
        ToolCallStatus::Cancelled | ToolCallStatus::Running
    ) {
        TraceStatus::Cancelled
    } else {
        TraceStatus::Completed
    };
    if call.is_error {
        step.extra_lines_note = Some("执行返回错误".to_owned());
    } else if call.status == ToolCallStatus::Cancelled {
        step.extra_lines_note = Some("已取消".to_owned());
    } else if call.status == ToolCallStatus::Running {
        step.extra_lines_note = Some("上次未完成".to_owned());
    }
    if !call.output_text.trim().is_empty() {
        let truncated = call.output_text.len() > 50 * 1024;
        step.output_text = Some(call.output_text.clone());
        step.output_truncated = truncated;
        if truncated && step.extra_lines_note.is_none() {
            step.extra_lines_note = Some(format!(
                "输出较长（{} 字节），仅展示预览，可复制完整输出",
                call.output_text.len()
            ));
        }
    }
    if let Some(diff) = call.inline_diff.as_deref().filter(|d| !d.trim().is_empty()) {
        for line in diff.lines().take(24) {
            let line_kind = if line.starts_with('+') {
                step.additions += 1;
                DiffLineKind::Added
            } else if line.starts_with('-') {
                step.deletions += 1;
                DiffLineKind::Removed
            } else {
                DiffLineKind::Context
            };
            step.lines.push((None, line.to_owned(), line_kind));
        }
    } else if !call.output_text.trim().is_empty() {
        for line in call.output_text.lines().take(12) {
            step.lines
                .push((None, line.to_owned(), DiffLineKind::Context));
        }
    }
    step
}

fn load_all_messages(core: &AppCore, session_id: &SessionId) -> AppResult<Vec<MessageRecord>> {
    let mut all = Vec::new();
    let mut before_seq: Option<i64> = None;
    for _ in 0..MESSAGE_PAGE_LIMIT {
        let page = core.list_messages_page(session_id, before_seq, MESSAGE_PAGE_SIZE)?;
        if page.is_empty() {
            break;
        }
        let page_len = page.len();
        before_seq = page.first().map(|m| m.seq);
        let mut merged = page;
        merged.extend(all);
        all = merged;
        if page_len < MESSAGE_PAGE_SIZE {
            break;
        }
    }
    Ok(all)
}

/// 从 SQLite 恢复一条真实 Claude 会话的完整对话线程（消息 + 工具调用 + 待审批）。
pub fn restore_thread_from_core(
    core: &AppCore,
    session_id: &SessionId,
    next_id: &mut u64,
) -> AppResult<ChatThread> {
    let session = core
        .get_session(session_id)?
        .ok_or_else(|| AppError::new(AppErrorCode::SessionStatusInvalid, "会话不存在"))?;
    let messages = load_all_messages(core, session_id)?;
    let tools = core.list_tool_calls(session_id, TOOL_CALL_LIMIT)?;

    let mut tools_by_message: HashMap<MessageId, Vec<ToolCallRecord>> = HashMap::new();
    let mut unlinked_tools: Vec<ToolCallRecord> = Vec::new();
    for tool in tools {
        match tool.message_id.clone() {
            Some(message_id) => tools_by_message.entry(message_id).or_default().push(tool),
            None => unlinked_tools.push(tool),
        }
    }

    let mut items: Vec<ChatMessageItem> = Vec::new();
    for message in messages {
        match message.role.as_str() {
            "user" => items.push(ChatMessageItem::User {
                text: message.content,
                source: "本机".to_owned(),
                timestamp: "已保存".to_owned(),
            }),
            "assistant" => {
                let mut tool_list = tools_by_message.remove(&message.id).unwrap_or_default();
                if !unlinked_tools.is_empty() {
                    let mut merged = std::mem::take(&mut unlinked_tools);
                    merged.extend(tool_list);
                    merged.sort_by_key(|t| t.started_at);
                    tool_list = merged;
                }
                let mut steps: Vec<TraceStep> = Vec::new();
                if !message.thinking.trim().is_empty() {
                    let mut step = TraceStep::simple(
                        alloc_ui_id(next_id),
                        TraceKind::Thought,
                        "思考",
                        &summarize_inline(&message.thinking),
                        None,
                    );
                    step.thought_body = vec![message.thinking.clone()];
                    steps.push(step);
                }
                for tool in tool_list {
                    steps.push(step_from_tool_call(tool, next_id));
                }
                if !steps.is_empty() {
                    let mut group = TraceGroup {
                        id: alloc_ui_id(next_id),
                        summary: "执行过程".to_owned(),
                        expanded: false,
                        steps,
                    };
                    refresh_trace_summary(&mut group);
                    items.push(ChatMessageItem::Trace(group));
                }
                if !message.content.is_empty() {
                    let meta = match message.status.as_str() {
                        "streaming" => "上次未完成",
                        "interrupted" => "已中断",
                        "error" => "出错",
                        _ => "历史记录",
                    }
                    .to_owned();
                    items.push(ChatMessageItem::Assistant {
                        parts: vec![(false, message.content)],
                        meta,
                        changes: None,
                    });
                }
            }
            _ => {}
        }
    }

    if !unlinked_tools.is_empty() {
        let steps = unlinked_tools
            .into_iter()
            .map(|tool| step_from_tool_call(tool, next_id))
            .collect();
        let mut group = TraceGroup {
            id: alloc_ui_id(next_id),
            summary: "执行过程".to_owned(),
            expanded: false,
            steps,
        };
        refresh_trace_summary(&mut group);
        items.push(ChatMessageItem::Trace(group));
    }

    // 强杀/意外退出后恢复的会话：在对话末尾明确提示上次运行中断（避免只看到半截回复无感知）
    if session.status == SessionStatus::Error {
        if let Some(err) = session.last_error.clone() {
            items.push(ChatMessageItem::Assistant {
                parts: vec![(false, format!("上次会话异常中断：{err}"))],
                meta: "系统 · 恢复提示".to_owned(),
                changes: None,
            });
        }
    }

    let pending_approvals = core
        .list_pending_approvals(session_id, 50)?
        .into_iter()
        .map(|approval| {
            let safety_warning =
                crate::fm_state::approval_safety_warning(approval.kind, &approval.details_json);
            PendingApproval {
                external_request_id: approval.external_request_id,
                kind_label: approval_kind_label(approval.kind).to_owned(),
                summary: approval.summary,
                details: summarize_inline(&approval.details_json),
                raw_details_json: approval.details_json,
                safety_warning,
                expanded: false,
            }
        })
        .collect();

    let agent_label = match session.agent_kind {
        AgentKind::Claude => "Claude Code",
        AgentKind::Codex => "Codex",
        AgentKind::Pi => "Pi",
    };
    let mut thread = ChatThread {
        agent_label: agent_label.to_owned(),
        items,
        view_revision: 0,
        tok_per_sec: 0,
        context_pct: 0,
        context_used_label: "历史会话".to_owned(),
        speed_bars: vec![1; 12],
        nav_open: false,
        nav_active_idx: 0,
        nav_hover_tick: None,
        nav_items: Vec::new(),
        render_limit: 80,
        expanded_long_messages: std::collections::HashSet::new(),
        git_repo_path: None,
        git_branch: None,
        git_ahead: 0,
        git_behind: 0,
        git_changes: Vec::new(),
        git_branches: Vec::new(),
        git_probed: false,
        git_search: TextFieldState::new("查找或新建分支"),
        git_search_focused: false,
        context_detail_open: false,
        is_live: true,
        is_streaming: false,
        live_phase: LivePhase::Idle,
        live_status_hint: String::new(),
        stream_started_at: None,
        external_session_id: session.external_session_id,
        pending_resume: false,
        pending_approvals,
        queued_prompts: Vec::new(),
        last_error: session.last_error,
        db_session_id: Some(session_id.clone()),
        launch_profile_id: None,
        launch_model: None,
        launch_permission: None,
        launch_effort: None,
        launch_fast_mode: None,
        launch_ultracode: None,
        launch_fork_session: false,
        model_catalog: Vec::new(),
        commands: Vec::new(),
        config_model: None,
        config_permission: None,
        fast_mode_state: None,
        claude_code_version: None,
        telemetry: crate::fm_state::SessionTelemetry::default(),
    };
    thread.sync_nav_items();
    Ok(thread)
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcpi_contract::{ApprovalOption, ToolCallStatus, TurnUsage};

    fn cwd_string() -> String {
        std::env::current_dir()
            .expect("cwd")
            .to_string_lossy()
            .into_owned()
    }

    fn setup_session(store: &mut ClaudeLiveStore, core: &mut AppCore) -> SessionRecord {
        let cwd = cwd_string();
        store
            .create_claude_session(core, &cwd, "arcpi", "主链路测试")
            .expect("create claude session")
    }

    #[test]
    fn create_agent_session_uses_kind_specific_profile() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let cwd = std::env::current_dir()
            .expect("cwd")
            .to_string_lossy()
            .into_owned();
        let mut store = ClaudeLiveStore::new();
        let codex_session = store
            .create_agent_session(&mut core, AgentKind::Codex, &cwd, "arcpi", "Codex 会话")
            .expect("create codex session");
        assert_eq!(codex_session.agent_kind, AgentKind::Codex);
        let codex_profile = core
            .get_profile(&codex_session.profile_id)
            .expect("profile")
            .expect("exists");
        assert_eq!(codex_profile.kind, AgentKind::Codex);

        let pi_session = store
            .create_agent_session(&mut core, AgentKind::Pi, &cwd, "arcpi", "Pi 会话")
            .expect("create pi session");
        assert_eq!(pi_session.agent_kind, AgentKind::Pi);
        let pi_profile = core
            .get_profile(&pi_session.profile_id)
            .expect("profile")
            .expect("exists");
        assert_eq!(pi_profile.kind, AgentKind::Pi);
    }

    #[test]
    fn ac_03_02_claude_session_create_and_user_message_persist() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let mut store = ClaudeLiveStore::new();
        let cwd = cwd_string();

        let session = setup_session(&mut store, &mut core);
        assert_eq!(session.status, SessionStatus::Idle);
        assert_eq!(session.agent_kind, AgentKind::Claude);

        let space = core
            .find_space_by_root_dir(&cwd)
            .expect("find space")
            .expect("space exists");
        assert_eq!(session.space_id, space.id);
        let profiles = core.list_profiles(10).expect("profiles");
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].id, session.profile_id);
        assert_eq!(profiles[0].permission_mode, PermissionMode::Manual);

        store
            .prepare_turn(&mut core, &session.id, "client-1", "你好")
            .expect("prepare turn");
        let messages = core
            .list_messages_page(&session.id, None, 10)
            .expect("messages");
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].role, "user");
        assert_eq!(messages[0].content, "你好");
        let reloaded = core
            .get_session(&session.id)
            .expect("get session")
            .expect("exists");
        assert_eq!(reloaded.status, SessionStatus::Running);

        // 同一会话再次创建时复用 Space 与 Profile
        let second = setup_session(&mut store, &mut core);
        assert_eq!(second.space_id, space.id);
        assert_eq!(second.profile_id, session.profile_id);
        assert_eq!(core.list_spaces(10).expect("spaces").len(), 1);
    }

    #[test]
    fn ac_04_02_stream_flush_tool_calls_and_approval_lifecycle() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let mut store = ClaudeLiveStore::new();
        let session = setup_session(&mut store, &mut core);
        let base = Instant::now();

        store
            .prepare_turn(&mut core, &session.id, "client-stream", "开始")
            .expect("prepare turn");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::SessionStarted {
                    external_session_id: "claude-ext-1".to_owned(),
                    model: Some("sonnet".to_owned()),
                },
                base,
            )
            .expect("session started");
        assert_eq!(
            core.get_session(&session.id)
                .expect("get")
                .expect("exists")
                .external_session_id
                .as_deref(),
            Some("claude-ext-1")
        );

        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::ThinkingDelta {
                    text: "先分析".to_owned(),
                },
                base,
            )
            .expect("thinking");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::MessageDelta {
                    text: "你".to_owned(),
                },
                base,
            )
            .expect("delta 1");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::ToolCallStarted {
                    call_id: "call-1".to_owned(),
                    name: "Edit".to_owned(),
                    input_json: r#"{"file_path":"src/lib.rs"}"#.to_owned(),
                },
                base,
            )
            .expect("tool start");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::ToolCallFinished {
                    call_id: "call-1".to_owned(),
                    output_text: "ok".to_owned(),
                    is_error: false,
                    inline_diff: Some("- a\n+ b".to_owned()),
                },
                base,
            )
            .expect("tool finish");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::MessageDelta {
                    text: "好".to_owned(),
                },
                base,
            )
            .expect("delta 2");

        // 500ms 前不刷盘
        store
            .flush_due(&mut core, base + Duration::from_millis(200))
            .expect("flush early");
        let messages = core
            .list_messages_page(&session.id, None, 10)
            .expect("messages");
        let assistant_id = messages
            .iter()
            .find(|m| m.role == "assistant")
            .expect("assistant placeholder")
            .id
            .clone();
        let early = messages
            .iter()
            .find(|m| m.id == assistant_id)
            .expect("assistant row");
        assert_eq!(early.content, "");

        // 满 500ms 后批刷同一行
        let later = base + Duration::from_millis(600);
        store.flush_due(&mut core, later).expect("flush due");
        let flushed = core
            .list_messages_page(&session.id, None, 10)
            .expect("messages after flush");
        let assistant_rows: Vec<_> = flushed.iter().filter(|m| m.role == "assistant").collect();
        assert_eq!(assistant_rows.len(), 1);
        assert_eq!(assistant_rows[0].content, "你好");
        assert_eq!(assistant_rows[0].thinking, "先分析");
        assert_eq!(assistant_rows[0].status, "streaming");

        let tools = core.list_tool_calls(&session.id, 10).expect("tools");
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].message_id.as_ref(), Some(&assistant_id));
        assert_eq!(tools[0].status, ToolCallStatus::Succeeded);
        assert_eq!(tools[0].inline_diff.as_deref(), Some("- a\n+ b"));

        // 两条未决审批：第一条决议后仍保持 WaitingApproval
        for req in ["req-1", "req-2"] {
            store
                .on_agent_event(
                    &mut core,
                    &session.id,
                    &AgentEvent::ApprovalRequested {
                        external_request_id: req.to_owned(),
                        kind: ApprovalKind::CommandExec,
                        summary: "cargo test".to_owned(),
                        details_json: "{}".to_owned(),
                        options: vec![ApprovalOption {
                            decision: ApprovalDecision::AllowOnce,
                            label: "允许一次".to_owned(),
                        }],
                    },
                    later,
                )
                .expect("approval requested");
        }
        assert_eq!(
            core.get_session(&session.id)
                .expect("get")
                .expect("exists")
                .status,
            SessionStatus::WaitingApproval
        );
        assert!(store
            .resolve_approval(&mut core, &session.id, "req-1", ApprovalDecision::AllowOnce)
            .expect("resolve first"));
        // 重复决议必须返回 false（C3）
        assert!(!store
            .resolve_approval(&mut core, &session.id, "req-1", ApprovalDecision::Deny)
            .expect("repeat resolve"));
        assert_eq!(
            core.get_session(&session.id)
                .expect("get")
                .expect("exists")
                .status,
            SessionStatus::WaitingApproval
        );
        let stored = core
            .get_approval_by_external_id(&session.id, "req-1")
            .expect("lookup")
            .expect("exists");
        assert_eq!(stored.decision, Some(ApprovalDecision::AllowOnce));
        assert!(store
            .resolve_approval(&mut core, &session.id, "req-2", ApprovalDecision::Deny)
            .expect("resolve second"));
        assert_eq!(
            core.get_session(&session.id)
                .expect("get")
                .expect("exists")
                .status,
            SessionStatus::Running
        );

        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::TurnCompleted {
                    usage: Some(TurnUsage {
                        input_tokens: Some(10),
                        output_tokens: Some(20),
                        ..TurnUsage::default()
                    }),
                },
                later,
            )
            .expect("turn completed");
        let done = core.get_session(&session.id).expect("get").expect("exists");
        assert_eq!(done.status, SessionStatus::Done);
        let final_msg = core
            .list_messages_page(&session.id, None, 10)
            .expect("messages")
            .into_iter()
            .find(|m| m.role == "assistant")
            .expect("assistant");
        assert_eq!(final_msg.status, "complete");
        assert_eq!(final_msg.content, "你好");
    }

    #[test]
    fn turn_completed_with_pending_approval_finishes_done_after_last_resolve() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let mut store = ClaudeLiveStore::new();
        let session = setup_session(&mut store, &mut core);
        let now = Instant::now();
        store
            .prepare_turn(&mut core, &session.id, "client-edge", "执行")
            .expect("prepare");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::ApprovalRequested {
                    external_request_id: "req-edge".to_owned(),
                    kind: ApprovalKind::CommandExec,
                    summary: "cargo test".to_owned(),
                    details_json: "{}".to_owned(),
                    options: Vec::new(),
                },
                now,
            )
            .expect("approval");
        assert_eq!(
            core.get_session(&session.id)
                .expect("get")
                .expect("exists")
                .status,
            SessionStatus::WaitingApproval
        );
        // TurnCompleted 在审批未决时到达：保持 WaitingApproval 并记录待完成
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::TurnCompleted { usage: None },
                now,
            )
            .expect("completed with pending");
        assert_eq!(
            core.get_session(&session.id)
                .expect("get")
                .expect("exists")
                .status,
            SessionStatus::WaitingApproval
        );
        // 决议最后一条审批后应直接进入 Done
        assert!(store
            .resolve_approval(
                &mut core,
                &session.id,
                "req-edge",
                ApprovalDecision::AllowOnce
            )
            .expect("resolve"));
        assert_eq!(
            core.get_session(&session.id)
                .expect("get")
                .expect("exists")
                .status,
            SessionStatus::Done
        );
    }

    #[test]
    fn ac_04_05_process_exit_cancels_pending_and_marks_error() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let mut store = ClaudeLiveStore::new();
        let session = setup_session(&mut store, &mut core);
        let now = Instant::now();
        store
            .prepare_turn(&mut core, &session.id, "client-exit", "跑一下")
            .expect("prepare turn");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::ToolCallStarted {
                    call_id: "tc-1".to_owned(),
                    name: "Bash".to_owned(),
                    input_json: r#"{"command":"ls"}"#.to_owned(),
                },
                now,
            )
            .expect("tool start");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::MessageDelta {
                    text: "部分输出".to_owned(),
                },
                now,
            )
            .expect("delta");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::ApprovalRequested {
                    external_request_id: "req-exit".to_owned(),
                    kind: ApprovalKind::CommandExec,
                    summary: "ls".to_owned(),
                    details_json: "{}".to_owned(),
                    options: Vec::new(),
                },
                now,
            )
            .expect("approval");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::ProcessExited {
                    exit_code: Some(1),
                    stderr_summary: Some("boom".to_owned()),
                },
                now,
            )
            .expect("process exited");

        let ended = core.get_session(&session.id).expect("get").expect("exists");
        assert_eq!(ended.status, SessionStatus::Error);
        assert_eq!(ended.last_error.as_deref(), Some("boom"));
        assert!(core
            .list_pending_approvals(&session.id, 10)
            .expect("pending")
            .is_empty());
        let tools = core.list_tool_calls(&session.id, 10).expect("tools");
        assert_eq!(tools[0].status, ToolCallStatus::Cancelled);
        let assistant = core
            .list_messages_page(&session.id, None, 10)
            .expect("messages")
            .into_iter()
            .find(|m| m.role == "assistant")
            .expect("assistant");
        assert_eq!(assistant.status, "interrupted");
        assert_eq!(assistant.content, "部分输出");

        let mut next_id = 20_000;
        let restored =
            restore_thread_from_core(&core, &session.id, &mut next_id).expect("restore error");
        assert!(matches!(
            restored.items.last(),
            Some(ChatMessageItem::Assistant { parts, meta, .. })
                if meta.contains("恢复提示") && parts[0].1.contains("boom")
        ));
    }

    #[test]
    fn ac_04_06_normal_exit_after_done_keeps_done_and_interrupt_resets_idle() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let mut store = ClaudeLiveStore::new();
        let session = setup_session(&mut store, &mut core);
        let now = Instant::now();
        store
            .prepare_turn(&mut core, &session.id, "client-done", "完成")
            .expect("prepare");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::MessageDelta {
                    text: "done".to_owned(),
                },
                now,
            )
            .expect("delta");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::TurnCompleted { usage: None },
                now,
            )
            .expect("completed");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::ProcessExited {
                    exit_code: None,
                    stderr_summary: None,
                },
                now,
            )
            .expect("normal exit");
        assert_eq!(
            core.get_session(&session.id)
                .expect("get")
                .expect("exists")
                .status,
            SessionStatus::Done
        );

        // 新一轮发送后中断 → Idle，草稿标记 interrupted
        store
            .prepare_turn(&mut core, &session.id, "client-int", "继续")
            .expect("prepare second");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::MessageDelta {
                    text: "half".to_owned(),
                },
                now,
            )
            .expect("delta second");
        store.interrupt(&mut core, &session.id).expect("interrupt");
        assert_eq!(
            core.get_session(&session.id)
                .expect("get")
                .expect("exists")
                .status,
            SessionStatus::Idle
        );
        let last = core
            .list_messages_page(&session.id, None, 10)
            .expect("messages")
            .pop()
            .expect("has messages");
        assert_eq!(last.content, "half");
        assert_eq!(last.status, "interrupted");
    }

    #[test]
    fn ac_09_02_restore_claude_session_thread_and_resume_id() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let mut store = ClaudeLiveStore::new();
        let session = setup_session(&mut store, &mut core);
        let now = Instant::now();
        store
            .prepare_turn(&mut core, &session.id, "client-restore", "介绍仓库")
            .expect("prepare");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::SessionStarted {
                    external_session_id: "claude-ext-restore".to_owned(),
                    model: None,
                },
                now,
            )
            .expect("started");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::ThinkingDelta {
                    text: "检查目录".to_owned(),
                },
                now,
            )
            .expect("thinking");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::ToolCallStarted {
                    call_id: "call-r".to_owned(),
                    name: "Read".to_owned(),
                    input_json: r#"{"file_path":"README.md"}"#.to_owned(),
                },
                now,
            )
            .expect("tool start");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::ToolCallFinished {
                    call_id: "call-r".to_owned(),
                    output_text: "line1\nline2".to_owned(),
                    is_error: false,
                    inline_diff: None,
                },
                now,
            )
            .expect("tool finish");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::MessageDelta {
                    text: "这是项目介绍".to_owned(),
                },
                now,
            )
            .expect("delta");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::TurnCompleted { usage: None },
                now,
            )
            .expect("completed");

        let mut next_id = 10_000;
        let thread =
            restore_thread_from_core(&core, &session.id, &mut next_id).expect("restore thread");
        assert_eq!(thread.db_session_id.as_ref(), Some(&session.id));
        assert_eq!(
            thread.external_session_id.as_deref(),
            Some("claude-ext-restore")
        );
        assert!(thread.is_live);
        assert!(!thread.is_streaming);
        assert_eq!(thread.items.len(), 3);
        assert!(matches!(
            &thread.items[0],
            ChatMessageItem::User { text, .. } if text == "介绍仓库"
        ));
        match &thread.items[1] {
            ChatMessageItem::Trace(group) => {
                assert_eq!(group.steps.len(), 2);
                assert_eq!(group.steps[0].kind, TraceKind::Thought);
                assert_eq!(group.steps[1].kind, TraceKind::ReadFile);
                assert_eq!(group.steps[1].lines.len(), 2);
            }
            other => panic!("expected trace group, got {other:?}"),
        }
        assert!(matches!(
            &thread.items[2],
            ChatMessageItem::Assistant { parts, .. }
                if parts == &[(false, "这是项目介绍".to_owned())]
        ));
        assert!(next_id > 10_000);

        // 恢复后的 external_session_id 可用于下一次 --resume
        let reloaded = core.get_session(&session.id).expect("get").expect("exists");
        assert_eq!(
            reloaded.external_session_id.as_deref(),
            Some("claude-ext-restore")
        );
    }

    #[test]
    fn fm_state_restores_sessions_from_core_and_opens_persisted_thread() {
        use crate::fm_state::{FmState, TabKind};

        let mut core = AppCore::open_in_memory().expect("open core");
        let mut store = ClaudeLiveStore::new();
        let session = setup_session(&mut store, &mut core);
        store
            .prepare_turn(&mut core, &session.id, "client-list", "你好")
            .expect("prepare turn");

        let mut state = FmState::new();
        state.restore_sessions_from_core(&core);
        let (project_name, sess_title, sess_agent) = state
            .host_projects
            .iter()
            .find_map(|project| {
                project
                    .sessions
                    .iter()
                    .find(|s| s.db_session_id.as_ref() == Some(&session.id))
                    .map(|s| (project.name.clone(), s.title.clone(), s.agent.clone()))
            })
            .expect("restored session visible in sidebar");
        assert!(!project_name.is_empty());
        assert_eq!(sess_title, "主链路测试");
        assert_eq!(sess_agent, "Claude Code");

        state
            .open_session_tab_with_core(&project_name, &sess_title, &sess_agent, &session.id, &core)
            .expect("open persisted session");
        let key = state.active_tab().chat_key().to_owned();
        let thread = state.chat_threads.get(&key).expect("restored thread");
        assert_eq!(thread.db_session_id.as_ref(), Some(&session.id));
        assert!(matches!(
            thread.items.first(),
            Some(ChatMessageItem::User { text, .. }) if text == "你好"
        ));

        // 重复打开复用同一标签
        state
            .open_session_tab_with_core(&project_name, &sess_title, &sess_agent, &session.id, &core)
            .expect("reopen persisted session");
        let tab_count = state
            .tabs
            .iter()
            .filter(|t| t.kind == TabKind::Workspace && t.chat_key() == key)
            .count();
        assert_eq!(tab_count, 1);
    }

    #[test]
    fn fail_session_records_error_and_flushes_draft() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let mut store = ClaudeLiveStore::new();
        let session = setup_session(&mut store, &mut core);
        store
            .prepare_turn(&mut core, &session.id, "client-fail", "跑")
            .expect("prepare");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::MessageDelta {
                    text: "before crash".to_owned(),
                },
                Instant::now(),
            )
            .expect("delta");
        store
            .fail_session(&mut core, &session.id, "spawn failed")
            .expect("fail");
        let ended = core.get_session(&session.id).expect("get").expect("exists");
        assert_eq!(ended.status, SessionStatus::Error);
        assert_eq!(ended.last_error.as_deref(), Some("spawn failed"));
        let msg = core
            .list_messages_page(&session.id, None, 10)
            .expect("messages")
            .into_iter()
            .find(|m| m.role == "assistant")
            .expect("assistant");
        assert_eq!(msg.status, "interrupted");
        assert_eq!(msg.content, "before crash");
    }

    #[test]
    fn create_agent_session_with_profile_uses_selected_profile() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let cwd = cwd_string();
        let first = core
            .create_profile(
                AgentKind::Claude,
                "默认模板",
                "claude",
                Some("model-a".to_owned()),
                PermissionMode::Manual,
                Vec::new(),
            )
            .expect("profile");
        let second = core
            .create_profile(
                AgentKind::Claude,
                "自定义模板",
                "claude-custom",
                Some("model-b".to_owned()),
                PermissionMode::AcceptEdits,
                vec!["--extra".to_owned()],
            )
            .expect("profile");
        let mut store = ClaudeLiveStore::new();
        let session = store
            .create_agent_session_with_profile(
                &mut core,
                AgentKind::Claude,
                Some(&second.id),
                &cwd,
                "arcpi",
                "指定模板测试",
            )
            .expect("create session");
        assert_eq!(session.profile_id, second.id);
        assert_ne!(session.profile_id, first.id);
        let saved = core
            .get_profile(&session.profile_id)
            .expect("get profile")
            .expect("profile exists");
        assert_eq!(saved.default_model.as_deref(), Some("model-b"));
        assert_eq!(saved.permission_mode, PermissionMode::AcceptEdits);
    }

    #[test]
    fn turn_failed_marks_running_session_error_and_flushes_draft_with_error_status() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let mut store = ClaudeLiveStore::new();
        let session = setup_session(&mut store, &mut core);
        let now = Instant::now();
        store
            .prepare_turn(&mut core, &session.id, "client-turn-failed", "跑一下")
            .expect("prepare turn");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::MessageDelta {
                    text: "半截输出".to_owned(),
                },
                now,
            )
            .expect("delta");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::ApprovalRequested {
                    external_request_id: "req-failed".to_owned(),
                    kind: ApprovalKind::CommandExec,
                    summary: "ls".to_owned(),
                    details_json: "{}".to_owned(),
                    options: Vec::new(),
                },
                now,
            )
            .expect("approval");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::TurnFailed {
                    reason: "额度不足".to_owned(),
                },
                now,
            )
            .expect("turn failed");

        let ended = core.get_session(&session.id).expect("get").expect("exists");
        assert_eq!(ended.status, SessionStatus::Error);
        assert_eq!(ended.last_error.as_deref(), Some("额度不足"));
        assert!(core
            .list_pending_approvals(&session.id, 10)
            .expect("pending")
            .is_empty());
        let assistant = core
            .list_messages_page(&session.id, None, 10)
            .expect("messages")
            .into_iter()
            .find(|m| m.role == "assistant")
            .expect("assistant");
        assert_eq!(assistant.status, "error");
        assert_eq!(assistant.content, "半截输出");
    }

    #[test]
    fn turn_failed_after_user_interrupt_keeps_idle_status() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let mut store = ClaudeLiveStore::new();
        let session = setup_session(&mut store, &mut core);
        let now = Instant::now();
        store
            .prepare_turn(&mut core, &session.id, "client-turn-failed-idle", "跑")
            .expect("prepare turn");
        store.interrupt(&mut core, &session.id).expect("interrupt");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::TurnFailed {
                    reason: "interrupted".to_owned(),
                },
                now,
            )
            .expect("turn failed");

        let ended = core.get_session(&session.id).expect("get").expect("exists");
        assert_eq!(ended.status, SessionStatus::Idle);
    }
}
