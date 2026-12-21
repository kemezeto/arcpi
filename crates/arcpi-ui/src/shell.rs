use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use arcpi_contract::{
    AgentCommand, AgentEvent, AgentKind, AppErrorCode, ApprovalDecision, ApprovalId, MessageId,
    PinState, SessionId, SessionStatus, SpaceId,
};
use arcpi_core::{
    AgentProfileRecord, AppCore, ApprovalRecord, LayoutStateRecord, MessageRecord, SessionRecord,
    SessionTransitionEvent, SpaceRecord, ThemeMode, ToolCallRecord, MAX_SPLIT_PANES,
};
use gpui::{
    actions, div, prelude::*, px, rgb, Context, FocusHandle, Focusable, KeyBinding, KeyDownEvent,
    MouseButton, Rgba, SharedString, Window,
};

use crate::chat::{render_approval_card, render_message_bubble, render_tool_call_card};
use crate::command_palette::{filter_items, PaletteCommand, PaletteItem};
use crate::input::TextFieldState;
use crate::modals::{ActiveOverlay, CreateSpaceModalState, SpaceModalField};
use crate::runtime::SessionRuntime;
use crate::theme::{parse_hex_color, Palette, SPACE_ACCENTS};

actions!(
    arcpi,
    [
        TogglePalette,
        ToggleSidebar,
        ToggleMaximizePane,
        FocusPane1,
        FocusPane2,
        FocusPane3,
        FocusPane4,
        CloseOverlay,
    ]
);

pub fn default_key_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("ctrl-k", TogglePalette, None),
        KeyBinding::new("ctrl-b", ToggleSidebar, None),
        KeyBinding::new("ctrl-shift-m", ToggleMaximizePane, None),
        KeyBinding::new("ctrl-1", FocusPane1, None),
        KeyBinding::new("ctrl-2", FocusPane2, None),
        KeyBinding::new("ctrl-3", FocusPane3, None),
        KeyBinding::new("ctrl-4", FocusPane4, None),
        KeyBinding::new("escape", CloseOverlay, None),
    ]
}

/// ArcPi 主工作台视图（直接持有单写入口 AppCore + 解耦的 SessionRuntime 边界）。
pub struct ArcPiShell {
    core: AppCore,
    runtime: Box<dyn SessionRuntime>,
    focus_handle: FocusHandle,
    theme: ThemeMode,
    spaces: Vec<SpaceRecord>,
    profiles: Vec<AgentProfileRecord>,
    active_sessions: Vec<SessionRecord>,
    archived_sessions: Vec<SessionRecord>,
    layout: LayoutStateRecord,
    focused_pane_idx: usize,
    show_archived: bool,
    overlay: Option<ActiveOverlay>,
    toast_message: Option<String>,
    new_session_seq: usize,
    messages_by_session: HashMap<SessionId, Vec<MessageRecord>>,
    tools_by_session: HashMap<SessionId, Vec<ToolCallRecord>>,
    approvals_by_session: HashMap<SessionId, Vec<ApprovalRecord>>,
    drafts: HashMap<SessionId, TextFieldState>,
    streaming_msg_ids: HashMap<SessionId, MessageId>,
    dirty_streams: HashSet<SessionId>,
    last_flush_at: Instant,
    expanded_thinking: HashSet<String>,
    expanded_tools: HashSet<String>,
}

impl Focusable for ArcPiShell {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ArcPiShell {
    pub fn new(
        core: AppCore,
        runtime: Box<dyn SessionRuntime>,
        focus_handle: FocusHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut shell = Self {
            core,
            runtime,
            focus_handle,
            theme: ThemeMode::Dark,
            spaces: Vec::new(),
            profiles: Vec::new(),
            active_sessions: Vec::new(),
            archived_sessions: Vec::new(),
            layout: LayoutStateRecord::default(),
            focused_pane_idx: 0,
            show_archived: false,
            overlay: None,
            toast_message: None,
            new_session_seq: 1,
            messages_by_session: HashMap::new(),
            tools_by_session: HashMap::new(),
            approvals_by_session: HashMap::new(),
            drafts: HashMap::new(),
            streaming_msg_ids: HashMap::new(),
            dirty_streams: HashSet::new(),
            last_flush_at: Instant::now(),
            expanded_thinking: HashSet::new(),
            expanded_tools: HashSet::new(),
        };
        shell.reload_state();
        shell.start_event_pump(cx);
        shell
    }

    fn start_event_pump(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(16))
                .await;
            let keep_going = this
                .update(cx, |shell, cx| shell.pump_runtime_events(cx))
                .is_ok();
            if !keep_going {
                break;
            }
        })
        .detach();
    }

    fn load_session_view_data(&mut self, session_id: &SessionId) {
        if let Ok(msgs) = self.core.list_messages_page(session_id, None, 100) {
            self.messages_by_session.insert(session_id.clone(), msgs);
        }
        if let Ok(tools) = self.core.list_tool_calls(session_id, 100) {
            self.tools_by_session.insert(session_id.clone(), tools);
        }
        if let Ok(approvals) = self.core.list_pending_approvals(session_id, 20) {
            self.approvals_by_session
                .insert(session_id.clone(), approvals);
        }
        self.drafts
            .entry(session_id.clone())
            .or_insert_with(|| TextFieldState::new("输入提示词…（Ctrl+Enter 发送）"));
    }

    fn pump_runtime_events(&mut self, cx: &mut Context<Self>) {
        let events = self.runtime.drain_events();
        let mut changed = !events.is_empty();
        for env in events {
            self.handle_agent_event(env.session_id, env.event);
        }
        if !self.dirty_streams.is_empty()
            && self.last_flush_at.elapsed() >= Duration::from_millis(500)
        {
            self.flush_dirty_streams("streaming");
            self.last_flush_at = Instant::now();
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    fn ensure_streaming_message(&mut self, session_id: &SessionId) -> Option<MessageId> {
        if let Some(id) = self.streaming_msg_ids.get(session_id) {
            return Some(id.clone());
        }
        match self.core.begin_assistant_message(session_id) {
            Ok(msg) => {
                let id = msg.id.clone();
                self.messages_by_session
                    .entry(session_id.clone())
                    .or_default()
                    .push(msg);
                self.streaming_msg_ids
                    .insert(session_id.clone(), id.clone());
                Some(id)
            }
            Err(err) => {
                self.toast_message = Some(err.message);
                None
            }
        }
    }

    fn flush_dirty_streams(&mut self, status: &str) {
        let sids: Vec<SessionId> = self.dirty_streams.drain().collect();
        for sid in sids {
            self.flush_session_stream(&sid, status);
        }
    }

    fn flush_session_stream(&mut self, session_id: &SessionId, status: &str) {
        let Some(msg_id) = self.streaming_msg_ids.get(session_id).cloned() else {
            return;
        };
        let Some(msg) = self
            .messages_by_session
            .get_mut(session_id)
            .and_then(|list| list.iter_mut().find(|m| m.id == msg_id))
        else {
            return;
        };
        msg.status = status.to_owned();
        if let Err(err) =
            self.core
                .flush_assistant_message(&msg.id, &msg.content, &msg.thinking, status)
        {
            self.toast_message = Some(err.message);
        }
        if status != "streaming" {
            self.streaming_msg_ids.remove(session_id);
        }
        self.dirty_streams.remove(session_id);
    }

    fn handle_agent_event(&mut self, session_id: SessionId, event: AgentEvent) {
        match event {
            AgentEvent::SessionStarted {
                external_session_id,
                ..
            } => {
                let _ = self
                    .core
                    .set_session_external_id(&session_id, &external_session_id);
            }
            AgentEvent::MessageDelta { text } => {
                if let Some(msg_id) = self.ensure_streaming_message(&session_id) {
                    if let Some(msg) = self
                        .messages_by_session
                        .get_mut(&session_id)
                        .and_then(|list| list.iter_mut().find(|m| m.id == msg_id))
                    {
                        msg.content.push_str(&text);
                        self.dirty_streams.insert(session_id);
                    }
                }
            }
            AgentEvent::ThinkingDelta { text } => {
                if let Some(msg_id) = self.ensure_streaming_message(&session_id) {
                    if let Some(msg) = self
                        .messages_by_session
                        .get_mut(&session_id)
                        .and_then(|list| list.iter_mut().find(|m| m.id == msg_id))
                    {
                        msg.thinking.push_str(&text);
                        self.dirty_streams.insert(session_id);
                    }
                }
            }
            AgentEvent::ToolCallStarted {
                call_id,
                name,
                input_json,
            } => {
                let mid = self.streaming_msg_ids.get(&session_id).cloned();
                let _ = self.core.upsert_tool_call_started(
                    &session_id,
                    mid.as_ref(),
                    &call_id,
                    &name,
                    &input_json,
                );
                if let Ok(tools) = self.core.list_tool_calls(&session_id, 100) {
                    self.tools_by_session.insert(session_id, tools);
                }
            }
            AgentEvent::ToolCallFinished {
                call_id,
                output_text,
                is_error,
                inline_diff,
            } => {
                let _ = self.core.finish_tool_call(
                    &session_id,
                    &call_id,
                    &output_text,
                    is_error,
                    inline_diff.as_deref(),
                );
                if let Ok(tools) = self.core.list_tool_calls(&session_id, 100) {
                    self.tools_by_session.insert(session_id, tools);
                }
            }
            AgentEvent::ApprovalRequested {
                external_request_id,
                kind,
                summary,
                details_json,
                options,
            } => {
                let _ = self.core.record_approval_request(
                    &session_id,
                    &external_request_id,
                    kind,
                    &summary,
                    &details_json,
                    &options,
                );
                let _ = self.core.transition_session(
                    &session_id,
                    SessionTransitionEvent::ApprovalRequested,
                    None,
                );
                self.load_session_view_data(&session_id);
                self.reload_state();
            }
            AgentEvent::TurnCompleted { .. } => {
                self.flush_session_stream(&session_id, "complete");
                let has_pending = !self
                    .core
                    .list_pending_approvals(&session_id, 5)
                    .unwrap_or_default()
                    .is_empty();
                let _ = self.core.transition_session(
                    &session_id,
                    SessionTransitionEvent::TurnCompleted {
                        has_remaining_pending: has_pending,
                    },
                    None,
                );
                self.reload_state();
            }
            AgentEvent::ProtocolWarning { reason, .. } => {
                self.toast_message = Some(format!("协议告警：{reason}"));
            }
            AgentEvent::ProcessExited { stderr_summary, .. } => {
                self.flush_session_stream(&session_id, "error");
                let _ = self.core.cancel_pending_for_session(&session_id);
                self.runtime.stop_session(&session_id);
                let err_msg = stderr_summary.unwrap_or_else(|| "Agent 子进程已退出".to_owned());
                let _ = self.core.transition_session(
                    &session_id,
                    SessionTransitionEvent::ProcessFailed,
                    Some(&err_msg),
                );
                self.load_session_view_data(&session_id);
                self.reload_state();
            }
        }
    }

    fn send_composer_message(&mut self, session_id: SessionId, cx: &mut Context<Self>) {
        let text = self
            .drafts
            .get(&session_id)
            .map(|d| d.value.clone())
            .unwrap_or_default();
        if text.trim().is_empty() {
            return;
        }
        let Some(session) = self
            .active_sessions
            .iter()
            .find(|s| s.id == session_id)
            .cloned()
        else {
            return;
        };
        let Some(profile) = self
            .profiles
            .iter()
            .find(|p| p.id == session.profile_id)
            .cloned()
        else {
            self.toast_message = Some("未找到关联 Agent 模板".to_owned());
            cx.notify();
            return;
        };

        let start_cmd = AgentCommand::StartSession {
            session_id: session.id.clone(),
            cwd: PathBuf::from(&session.cwd),
            executable: profile.executable,
            model: profile.default_model,
            permission_mode: profile.permission_mode,
            extra_args: profile.extra_args,
            resume_external_id: session.external_session_id,
        };
        if let Err(err) = self.runtime.ensure_started(session.agent_kind, &start_cmd) {
            let _ = self.core.transition_session(
                &session.id,
                SessionTransitionEvent::ProcessFailed,
                Some(&err.message),
            );
            self.toast_message = Some(err.message);
            self.reload_state();
            cx.notify();
            return;
        }

        let client_msg_id = MessageId::new_v7().as_str().to_owned();
        if let Err(err) = self
            .core
            .append_user_message(&session.id, &client_msg_id, &text)
        {
            self.toast_message = Some(err.message);
            cx.notify();
            return;
        }
        if let Some(draft) = self.drafts.get_mut(&session.id) {
            draft.value.clear();
        }
        let _ = self.core.transition_session(
            &session.id,
            SessionTransitionEvent::UserSentMessage,
            None,
        );
        let send_cmd = AgentCommand::SendUserMessage {
            session_id: session.id.clone(),
            client_msg_id,
            text,
            streaming_behavior: None,
        };
        if let Err(err) = self.runtime.send_command(&session.id, send_cmd) {
            let _ = self.core.transition_session(
                &session.id,
                SessionTransitionEvent::ProcessFailed,
                Some(&err.message),
            );
            self.toast_message = Some(err.message);
        }
        self.load_session_view_data(&session.id);
        self.reload_state();
        cx.notify();
    }

    fn interrupt_turn(&mut self, session_id: SessionId, cx: &mut Context<Self>) {
        self.flush_session_stream(&session_id, "interrupted");
        let _ = self.core.cancel_pending_for_session(&session_id);
        let _ = self.runtime.send_command(
            &session_id,
            AgentCommand::InterruptTurn {
                session_id: session_id.clone(),
            },
        );
        let _ = self.core.transition_session(
            &session_id,
            SessionTransitionEvent::TurnInterrupted,
            None,
        );
        self.load_session_view_data(&session_id);
        self.reload_state();
        cx.notify();
    }

    fn decide_approval(
        &mut self,
        session_id: SessionId,
        approval_id: ApprovalId,
        external_request_id: String,
        decision: ApprovalDecision,
        cx: &mut Context<Self>,
    ) {
        // C3：先做原子条件更新，仅 changes == 1 时才允许向子进程写回响应
        match self
            .core
            .resolve_approval_once(&approval_id, decision, None)
        {
            Ok(true) => {
                let _ = self.runtime.send_command(
                    &session_id,
                    AgentCommand::RespondApproval {
                        session_id: session_id.clone(),
                        external_request_id,
                        decision,
                        feedback: None,
                    },
                );
                let has_remaining_pending = !self
                    .core
                    .list_pending_approvals(&session_id, 5)
                    .unwrap_or_default()
                    .is_empty();
                let _ = self.core.transition_session(
                    &session_id,
                    SessionTransitionEvent::ApprovalResolved {
                        has_remaining_pending,
                    },
                    None,
                );
                self.load_session_view_data(&session_id);
                self.reload_state();
            }
            Ok(false) => {}
            Err(err) => {
                self.toast_message = Some(err.message);
            }
        }
        cx.notify();
    }

    fn reload_state(&mut self) {
        if let Ok(theme) = self.core.get_theme() {
            self.theme = theme;
        }
        if let Ok(spaces) = self.core.list_spaces(200) {
            self.spaces = spaces;
        }
        if let Ok(profiles) = self.core.list_profiles(50) {
            self.profiles = profiles;
        }
        if let Ok(layout) = self.core.get_layout() {
            self.layout = layout;
        }

        // 确保 active_space_id 有效
        let valid_active = self
            .layout
            .active_space_id
            .as_ref()
            .is_some_and(|id| self.spaces.iter().any(|s| &s.id == id));
        if !valid_active {
            self.layout.active_space_id = self.spaces.first().map(|s| s.id.clone());
        }

        if let Some(space_id) = self.layout.active_space_id.clone() {
            self.active_sessions = self
                .core
                .list_active_sessions(&space_id, 500)
                .unwrap_or_default();
            self.archived_sessions = self
                .core
                .list_archived_sessions(&space_id, 200)
                .unwrap_or_default();
        } else {
            self.active_sessions.clear();
            self.archived_sessions.clear();
        }

        // 清理已不存在/已归档的分屏
        self.layout
            .panes
            .retain(|pid| self.active_sessions.iter().any(|s| &s.id == pid));
        if let Some(max_id) = self.layout.maximized_pane_id.as_ref() {
            if !self.layout.panes.iter().any(|p| p == max_id) {
                self.layout.maximized_pane_id = None;
            }
        }
        if self.focused_pane_idx >= self.layout.panes.len() {
            self.focused_pane_idx = self.layout.panes.len().saturating_sub(1);
        }
        let open_panes = self.layout.panes.clone();
        for pid in open_panes {
            self.load_session_view_data(&pid);
        }
    }

    fn persist_layout(&mut self) {
        if let Err(err) = self.core.save_layout(&self.layout) {
            self.toast_message = Some(err.message);
        }
    }

    fn current_space(&self) -> Option<&SpaceRecord> {
        let id = self.layout.active_space_id.as_ref()?;
        self.spaces.iter().find(|s| &s.id == id)
    }

    fn current_accent(&self) -> Rgba {
        self.current_space()
            .map(|s| parse_hex_color(&s.accent_color))
            .unwrap_or_else(|| rgb(0x5b7cfa))
    }

    fn select_space(&mut self, space_id: SpaceId, cx: &mut Context<Self>) {
        self.layout.active_space_id = Some(space_id);
        self.layout.panes.clear();
        self.layout.maximized_pane_id = None;
        self.show_archived = false;
        self.toast_message = None;
        self.persist_layout();
        self.reload_state();
        cx.notify();
    }

    fn open_create_space(&mut self, cx: &mut Context<Self>) {
        self.toast_message = None;
        self.overlay = Some(ActiveOverlay::CreateSpace(CreateSpaceModalState::default()));
        cx.notify();
    }

    fn submit_create_space(&mut self, cx: &mut Context<Self>) {
        let Some(ActiveOverlay::CreateSpace(mut modal)) = self.overlay.take() else {
            return;
        };
        modal.name_error = None;
        modal.dir_error = None;
        let accent = SPACE_ACCENTS
            .get(modal.accent_index)
            .copied()
            .unwrap_or("#5b7cfa");
        let default_profile = self.profiles.first().map(|p| &p.id);
        match self.core.create_space(
            &modal.name.value,
            &modal.root_dir.value,
            accent,
            default_profile,
        ) {
            Ok(space) => {
                self.layout.active_space_id = Some(space.id);
                self.layout.panes.clear();
                self.layout.maximized_pane_id = None;
                self.persist_layout();
                self.reload_state();
                self.toast_message = Some(format!("已创建 Space「{}」", space.name));
            }
            Err(err) => {
                match err.code {
                    AppErrorCode::SpaceNameInvalid => modal.name_error = Some(err.message),
                    AppErrorCode::SpaceDirNotFound => modal.dir_error = Some(err.message),
                    _ => self.toast_message = Some(err.message),
                }
                self.overlay = Some(ActiveOverlay::CreateSpace(modal));
            }
        }
        cx.notify();
    }

    fn create_session_with_kind(&mut self, kind: AgentKind, cx: &mut Context<Self>) {
        let Some(space) = self.current_space().cloned() else {
            self.open_create_space(cx);
            return;
        };
        let Some(profile) = self
            .profiles
            .iter()
            .find(|p| p.kind == kind)
            .or_else(|| self.profiles.first())
            .cloned()
        else {
            self.toast_message = Some("未找到可用 Agent 模板".to_owned());
            cx.notify();
            return;
        };

        let title = format!("{} #{}", profile.name, self.new_session_seq);
        self.new_session_seq += 1;
        match self
            .core
            .create_session(&space.id, &profile.id, &title, &space.root_dir)
        {
            Ok(session) => {
                self.show_archived = false;
                if self.layout.panes.len() < MAX_SPLIT_PANES {
                    self.layout.panes.push(session.id);
                    self.focused_pane_idx = self.layout.panes.len() - 1;
                    self.persist_layout();
                } else {
                    self.toast_message =
                        Some("已新建会话（当前已满 4 栏并排，请从侧边栏切换）".to_owned());
                }
                self.reload_state();
            }
            Err(err) => self.toast_message = Some(err.message),
        }
        cx.notify();
    }

    fn open_session_in_stage(
        &mut self,
        session_id: SessionId,
        split: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(pos) = self.layout.panes.iter().position(|id| id == &session_id) {
            self.focused_pane_idx = pos;
            self.layout.maximized_pane_id = None;
            self.persist_layout();
            cx.notify();
            return;
        }
        if split {
            if self.layout.panes.len() >= MAX_SPLIT_PANES {
                self.toast_message = Some(format!("最多支持 {MAX_SPLIT_PANES} 栏并排"));
                cx.notify();
                return;
            }
            self.layout.panes.push(session_id);
            self.focused_pane_idx = self.layout.panes.len() - 1;
        } else if self.layout.panes.is_empty() {
            self.layout.panes.push(session_id);
            self.focused_pane_idx = 0;
        } else {
            let idx = self.focused_pane_idx.min(self.layout.panes.len() - 1);
            self.layout.panes[idx] = session_id;
        }
        self.layout.maximized_pane_id = None;
        self.toast_message = None;
        self.persist_layout();
        cx.notify();
    }

    fn close_pane(&mut self, session_id: &SessionId, cx: &mut Context<Self>) {
        self.layout.panes.retain(|id| id != session_id);
        if self.layout.maximized_pane_id.as_ref() == Some(session_id) {
            self.layout.maximized_pane_id = None;
        }
        if self.focused_pane_idx >= self.layout.panes.len() {
            self.focused_pane_idx = self.layout.panes.len().saturating_sub(1);
        }
        self.persist_layout();
        cx.notify();
    }

    fn toggle_pin(&mut self, session_id: &SessionId, current: PinState, cx: &mut Context<Self>) {
        let next = match current {
            PinState::Pinned => PinState::Today,
            PinState::Today => PinState::Pinned,
        };
        if let Err(err) = self.core.set_session_pin_state(session_id, next) {
            self.toast_message = Some(err.message);
        }
        self.reload_state();
        cx.notify();
    }

    fn archive_session(&mut self, session_id: &SessionId, cx: &mut Context<Self>) {
        if let Err(err) = self.core.archive_session(session_id) {
            self.toast_message = Some(err.message);
        }
        self.reload_state();
        cx.notify();
    }

    fn restore_session(&mut self, session_id: &SessionId, cx: &mut Context<Self>) {
        if let Err(err) = self.core.restore_session(session_id) {
            self.toast_message = Some(err.message);
        }
        self.reload_state();
        cx.notify();
    }

    fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        let next = match self.theme {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        };
        if let Err(err) = self.core.set_theme(next) {
            self.toast_message = Some(err.message);
        } else {
            self.theme = next;
        }
        cx.notify();
    }

    fn build_palette_items(&self) -> Vec<PaletteItem> {
        let mut items = vec![
            PaletteItem {
                label: "新建 Claude Code 会话".to_owned(),
                hint: "动作".to_owned(),
                command: PaletteCommand::NewSession(AgentKind::Claude),
            },
            PaletteItem {
                label: "新建 Codex 会话".to_owned(),
                hint: "动作".to_owned(),
                command: PaletteCommand::NewSession(AgentKind::Codex),
            },
            PaletteItem {
                label: "新建 Pi 会话".to_owned(),
                hint: "动作".to_owned(),
                command: PaletteCommand::NewSession(AgentKind::Pi),
            },
            PaletteItem {
                label: "创建新 Space".to_owned(),
                hint: "Space".to_owned(),
                command: PaletteCommand::OpenCreateSpace,
            },
            PaletteItem {
                label: "切换明 / 暗主题".to_owned(),
                hint: "外观".to_owned(),
                command: PaletteCommand::ToggleTheme,
            },
            PaletteItem {
                label: "折叠 / 展开侧边栏".to_owned(),
                hint: "Ctrl+B".to_owned(),
                command: PaletteCommand::ToggleSidebar,
            },
        ];
        for sp in &self.spaces {
            items.push(PaletteItem {
                label: format!("切换 Space：{}", sp.name),
                hint: sp.root_dir.clone(),
                command: PaletteCommand::SwitchSpace(sp.id.clone()),
            });
        }
        for s in &self.active_sessions {
            items.push(PaletteItem {
                label: s.title.clone(),
                hint: format!("{} · {}", s.agent_kind.as_str(), s.status.as_str()),
                command: PaletteCommand::OpenSession(s.id.clone()),
            });
        }
        items
    }

    fn execute_palette_command(&mut self, cmd: PaletteCommand, cx: &mut Context<Self>) {
        self.overlay = None;
        match cmd {
            PaletteCommand::SwitchSpace(id) => self.select_space(id, cx),
            PaletteCommand::OpenSession(id) => self.open_session_in_stage(id, false, cx),
            PaletteCommand::NewSession(kind) => self.create_session_with_kind(kind, cx),
            PaletteCommand::OpenCreateSpace => self.open_create_space(cx),
            PaletteCommand::ToggleTheme => self.toggle_theme(cx),
            PaletteCommand::ToggleSidebar => {
                self.layout.sidebar_collapsed = !self.layout.sidebar_collapsed;
                self.persist_layout();
                cx.notify();
            }
        }
    }

    fn on_toggle_palette(&mut self, _: &TogglePalette, _: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.overlay, Some(ActiveOverlay::CommandPalette { .. })) {
            self.overlay = None;
        } else {
            self.overlay = Some(ActiveOverlay::CommandPalette {
                query: TextFieldState::new("搜索 Space、会话或动作…"),
                selected: 0,
            });
        }
        cx.notify();
    }

    fn on_toggle_sidebar(&mut self, _: &ToggleSidebar, _: &mut Window, cx: &mut Context<Self>) {
        self.layout.sidebar_collapsed = !self.layout.sidebar_collapsed;
        self.persist_layout();
        cx.notify();
    }

    fn on_toggle_maximize(
        &mut self,
        _: &ToggleMaximizePane,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(current_id) = self.layout.panes.get(self.focused_pane_idx).cloned() {
            if self.layout.maximized_pane_id.as_ref() == Some(&current_id) {
                self.layout.maximized_pane_id = None;
            } else {
                self.layout.maximized_pane_id = Some(current_id);
            }
            self.persist_layout();
            cx.notify();
        }
    }

    fn focus_pane_number(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx < self.layout.panes.len() {
            self.focused_pane_idx = idx;
            cx.notify();
        }
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let ctrl = ev.keystroke.modifiers.control;
        let alt = ev.keystroke.modifiers.alt;

        match self.overlay.take() {
            Some(ActiveOverlay::CommandPalette {
                mut query,
                mut selected,
            }) => {
                let items = filter_items(&self.build_palette_items(), &query.value);
                if key == "down" {
                    if !items.is_empty() {
                        selected = (selected + 1) % items.len();
                    }
                    self.overlay = Some(ActiveOverlay::CommandPalette { query, selected });
                    cx.notify();
                    return;
                }
                if key == "up" {
                    if !items.is_empty() {
                        selected = if selected == 0 {
                            items.len() - 1
                        } else {
                            selected - 1
                        };
                    }
                    self.overlay = Some(ActiveOverlay::CommandPalette { query, selected });
                    cx.notify();
                    return;
                }
                if key == "enter" {
                    if let Some(chosen) = items.get(selected).cloned() {
                        self.execute_palette_command(chosen.command, cx);
                    }
                    return;
                }
                query.apply_keystroke(key, ev.keystroke.key_char.as_deref(), ctrl, alt);
                self.overlay = Some(ActiveOverlay::CommandPalette { query, selected: 0 });
                cx.notify();
            }
            Some(ActiveOverlay::CreateSpace(mut modal)) => {
                if key == "tab" {
                    modal.active_field = match modal.active_field {
                        SpaceModalField::Name => SpaceModalField::RootDir,
                        SpaceModalField::RootDir => SpaceModalField::Name,
                    };
                    self.overlay = Some(ActiveOverlay::CreateSpace(modal));
                    cx.notify();
                    return;
                }
                if key == "enter" {
                    self.overlay = Some(ActiveOverlay::CreateSpace(modal));
                    self.submit_create_space(cx);
                    return;
                }
                match modal.active_field {
                    SpaceModalField::Name => {
                        modal.name.apply_keystroke(
                            key,
                            ev.keystroke.key_char.as_deref(),
                            ctrl,
                            alt,
                        );
                        modal.name_error = None;
                    }
                    SpaceModalField::RootDir => {
                        modal.root_dir.apply_keystroke(
                            key,
                            ev.keystroke.key_char.as_deref(),
                            ctrl,
                            alt,
                        );
                        modal.dir_error = None;
                    }
                }
                self.overlay = Some(ActiveOverlay::CreateSpace(modal));
                cx.notify();
            }
            other => {
                self.overlay = other;
                if let Some(sid) = self.layout.panes.get(self.focused_pane_idx).cloned() {
                    if key == "enter" && ctrl {
                        self.send_composer_message(sid, cx);
                        return;
                    }
                    let draft = self
                        .drafts
                        .entry(sid)
                        .or_insert_with(|| TextFieldState::new("输入提示词…（Ctrl+Enter 发送）"));
                    draft.apply_keystroke(key, ev.keystroke.key_char.as_deref(), ctrl, alt);
                    cx.notify();
                }
            }
        }
    }

    fn render_sidebar(
        &self,
        palette: Palette,
        accent: Rgba,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pinned: Vec<&SessionRecord> = self
            .active_sessions
            .iter()
            .filter(|s| s.pin_state == PinState::Pinned)
            .collect();
        let today: Vec<&SessionRecord> = self
            .active_sessions
            .iter()
            .filter(|s| s.pin_state == PinState::Today)
            .collect();

        div()
            .w(px(248.0))
            .h_full()
            .flex()
            .flex_col()
            .justify_between()
            .p(px(12.0))
            .bg(palette.bg_sidebar)
            .border_r_1()
            .border_color(palette.border)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(4.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(div().size(px(8.0)).rounded(px(4.0)).bg(accent))
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(palette.text_primary)
                                            .child("ArcPi"),
                                    ),
                            )
                            .child(
                                div()
                                    .id("collapse-sidebar-btn")
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(6.0))
                                    .text_xs()
                                    .text_color(palette.text_muted)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(palette.bg_surface_hover))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.layout.sidebar_collapsed = true;
                                        this.persist_layout();
                                        cx.notify();
                                    }))
                                    .child("«"),
                            ),
                    )
                    .child(
                        div()
                            .id("open-palette-btn")
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(8.0))
                            .bg(palette.bg_surface)
                            .border_1()
                            .border_color(palette.border)
                            .text_xs()
                            .text_color(palette.text_secondary)
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.bg_surface_hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.overlay = Some(ActiveOverlay::CommandPalette {
                                    query: TextFieldState::new("搜索 Space、会话或动作…"),
                                    selected: 0,
                                });
                                cx.notify();
                            }))
                            .child("Ctrl+K  搜索 / 命令…"),
                    )
                    .when(!self.show_archived, |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .px(px(4.0))
                                        .pt(px(4.0))
                                        .text_xs()
                                        .text_color(palette.text_muted)
                                        .child("Pinned"),
                                )
                                .children(pinned.iter().map(|s| {
                                    self.render_session_row(s, palette, accent, false, cx)
                                }))
                                .when(pinned.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .px(px(8.0))
                                            .text_xs()
                                            .text_color(palette.text_muted)
                                            .child("暂无置顶会话"),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .px(px(4.0))
                                        .pt(px(6.0))
                                        .text_xs()
                                        .text_color(palette.text_muted)
                                        .child("Today"),
                                )
                                .children(today.iter().map(|s| {
                                    self.render_session_row(s, palette, accent, false, cx)
                                }))
                                .when(today.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .px(px(8.0))
                                            .text_xs()
                                            .text_color(palette.text_muted)
                                            .child("暂无临时会话"),
                                    )
                                }),
                        )
                    })
                    .when(self.show_archived, |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .px(px(4.0))
                                        .pt(px(4.0))
                                        .text_xs()
                                        .text_color(palette.text_muted)
                                        .child("已归档会话"),
                                )
                                .children(
                                    self.archived_sessions.iter().map(|s| {
                                        self.render_session_row(s, palette, accent, true, cx)
                                    }),
                                )
                                .when(self.archived_sessions.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .px(px(8.0))
                                            .text_xs()
                                            .text_color(palette.text_muted)
                                            .child("归档列表为空"),
                                    )
                                }),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .gap(px(6.0))
                            .pt(px(6.0))
                            .child(
                                div()
                                    .id("new-claude-btn")
                                    .flex_1()
                                    .px(px(8.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .bg(accent)
                                    .text_xs()
                                    .text_color(rgb(0xffffff))
                                    .text_center()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.create_session_with_kind(AgentKind::Claude, cx);
                                    }))
                                    .child("+ 新建会话"),
                            )
                            .child(
                                div()
                                    .id("toggle-archived-btn")
                                    .px(px(8.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .bg(palette.bg_surface)
                                    .border_1()
                                    .border_color(palette.border)
                                    .text_xs()
                                    .text_color(palette.text_secondary)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_archived = !this.show_archived;
                                        cx.notify();
                                    }))
                                    .child(if self.show_archived {
                                        "返回"
                                    } else {
                                        "归档"
                                    }),
                            ),
                    ),
            )
            .child(self.render_space_switcher(palette, cx))
    }

    fn render_session_row(
        &self,
        session: &SessionRecord,
        palette: Palette,
        accent: Rgba,
        is_archived: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_open = self.layout.panes.iter().any(|p| p == &session.id);
        let sid_open = session.id.clone();
        let sid_split = session.id.clone();
        let sid_pin = session.id.clone();
        let sid_arch = session.id.clone();
        let pin_state = session.pin_state;

        div()
            .id(SharedString::from(format!("sess-{}", session.id.as_str())))
            .flex()
            .items_center()
            .justify_between()
            .px(px(8.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .bg(if is_open {
                palette.bg_surface_active
            } else {
                palette.bg_sidebar
            })
            .border_1()
            .border_color(if is_open { accent } else { palette.bg_sidebar })
            .hover(|s| s.bg(palette.bg_surface_hover))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if !is_archived {
                    this.open_session_in_stage(sid_open.clone(), false, cx);
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .overflow_hidden()
                    .child(
                        div()
                            .size(px(7.0))
                            .rounded(px(4.0))
                            .bg(palette.status_color(session.status)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(palette.text_primary)
                            .child(session.title.clone()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .when(!is_archived, |el| {
                        el.child(
                            div()
                                .id(SharedString::from(format!("split-{}", session.id.as_str())))
                                .px(px(4.0))
                                .text_xs()
                                .text_color(palette.text_muted)
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.open_session_in_stage(sid_split.clone(), true, cx);
                                }))
                                .child("⊞"),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("pin-{}", session.id.as_str())))
                                .px(px(4.0))
                                .text_xs()
                                .text_color(if pin_state == PinState::Pinned {
                                    accent
                                } else {
                                    palette.text_muted
                                })
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.toggle_pin(&sid_pin, pin_state, cx);
                                }))
                                .child("✦"),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("arch-{}", session.id.as_str())))
                                .px(px(4.0))
                                .text_xs()
                                .text_color(palette.text_muted)
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.archive_session(&sid_arch, cx);
                                }))
                                .child("×"),
                        )
                    })
                    .when(is_archived, |el| {
                        let sid_restore = session.id.clone();
                        el.child(
                            div()
                                .id(SharedString::from(format!("res-{}", session.id.as_str())))
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .bg(palette.bg_surface)
                                .text_xs()
                                .text_color(accent)
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.restore_session(&sid_restore, cx);
                                }))
                                .child("恢复"),
                        )
                    }),
            )
    }

    fn render_space_switcher(&self, palette: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .pt(px(8.0))
            .border_t_1()
            .border_color(palette.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .children(self.spaces.iter().map(|sp| {
                                let is_active =
                                    self.layout.active_space_id.as_ref() == Some(&sp.id);
                                let sp_id = sp.id.clone();
                                let initial: String = sp
                                    .name
                                    .chars()
                                    .next()
                                    .map(|c| c.to_uppercase().to_string())
                                    .unwrap_or_else(|| "S".to_owned());
                                let sp_accent = parse_hex_color(&sp.accent_color);
                                div()
                                    .id(SharedString::from(format!("space-{}", sp.id.as_str())))
                                    .size(px(28.0))
                                    .rounded(px(8.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .bg(if is_active {
                                        sp_accent
                                    } else {
                                        palette.bg_surface
                                    })
                                    .border_1()
                                    .border_color(if is_active {
                                        sp_accent
                                    } else {
                                        palette.border
                                    })
                                    .text_xs()
                                    .text_color(if is_active {
                                        rgb(0xffffff)
                                    } else {
                                        palette.text_secondary
                                    })
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.select_space(sp_id.clone(), cx);
                                    }))
                                    .child(initial)
                            }))
                            .child(
                                div()
                                    .id("add-space-btn")
                                    .size(px(28.0))
                                    .rounded(px(8.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .bg(palette.bg_surface)
                                    .border_1()
                                    .border_color(palette.border)
                                    .text_sm()
                                    .text_color(palette.text_secondary)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_create_space(cx);
                                    }))
                                    .child("+"),
                            ),
                    )
                    .when_some(self.current_space().cloned(), |el, sp| {
                        el.child(
                            div()
                                .id("del-space-btn")
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(6.0))
                                .text_xs()
                                .text_color(palette.text_muted)
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.overlay = Some(ActiveOverlay::ConfirmDeleteSpace {
                                        space_id: sp.id.clone(),
                                        space_name: sp.name.clone(),
                                    });
                                    cx.notify();
                                }))
                                .child("删"),
                        )
                    }),
            )
    }

    fn render_topbar(
        &self,
        palette: Palette,
        accent: Rgba,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let space_name = self
            .current_space()
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "未选择 Space".to_owned());
        let pending_count = self
            .active_sessions
            .iter()
            .filter(|s| s.status == SessionStatus::WaitingApproval)
            .count();

        div()
            .h(px(42.0))
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .px(px(14.0))
            .bg(palette.bg_sidebar)
            .border_b_1()
            .border_color(palette.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .when(self.layout.sidebar_collapsed, |el| {
                        el.child(
                            div()
                                .id("expand-sidebar-btn")
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(6.0))
                                .bg(palette.bg_surface)
                                .border_1()
                                .border_color(palette.border)
                                .text_xs()
                                .text_color(palette.text_secondary)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.layout.sidebar_collapsed = false;
                                    this.persist_layout();
                                    cx.notify();
                                }))
                                .child("»"),
                        )
                    })
                    .child(div().size(px(8.0)).rounded(px(4.0)).bg(accent))
                    .child(
                        div()
                            .text_sm()
                            .text_color(palette.text_primary)
                            .child(space_name),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(palette.text_muted)
                            .child(format!(
                                "{} / {} 分屏",
                                self.layout.panes.len(),
                                MAX_SPLIT_PANES
                            )),
                    )
                    .when(pending_count > 0, |el| {
                        el.child(
                            div()
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(10.0))
                                .bg(palette.status_waiting)
                                .text_xs()
                                .text_color(rgb(0xffffff))
                                .child(format!("{pending_count} 待审批")),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .when_some(self.toast_message.clone(), |el, msg| {
                        el.child(
                            div()
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(6.0))
                                .bg(palette.bg_surface)
                                .text_xs()
                                .text_color(palette.text_secondary)
                                .child(msg),
                        )
                    })
                    .child(
                        div()
                            .id("theme-toggle-btn")
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(palette.bg_surface)
                            .border_1()
                            .border_color(palette.border)
                            .text_xs()
                            .text_color(palette.text_secondary)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_theme(cx)))
                            .child(match self.theme {
                                ThemeMode::Dark => "浅色",
                                ThemeMode::Light => "深色",
                            }),
                    ),
            )
    }

    fn render_stage(
        &self,
        palette: Palette,
        accent: Rgba,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if self.spaces.is_empty() {
            return div()
                .flex_1()
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.0))
                .child(
                    div()
                        .text_lg()
                        .text_color(palette.text_primary)
                        .child("欢迎使用 ArcPi"),
                )
                .child(
                    div().text_sm().text_color(palette.text_secondary).child(
                        "先创建一个 Space 绑定项目目录，再并排运行 Claude Code / Codex / Pi",
                    ),
                )
                .child(
                    div()
                        .id("empty-create-space")
                        .px(px(14.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
                        .bg(accent)
                        .text_sm()
                        .text_color(rgb(0xffffff))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.open_create_space(cx)))
                        .child("创建第一个 Space"),
                )
                .into_any_element();
        }

        if self.layout.panes.is_empty() {
            return div()
                .flex_1()
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .child(
                    div()
                        .text_base()
                        .text_color(palette.text_primary)
                        .child("当前 Space 暂无打开的分屏"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(palette.text_muted)
                        .child("点击左侧「+ 新建会话」或按 Ctrl+K 快速启动（最多 4 栏并排）"),
                )
                .into_any_element();
        }

        let visible_panes: Vec<(usize, &SessionId)> =
            if let Some(max_id) = self.layout.maximized_pane_id.as_ref() {
                self.layout
                    .panes
                    .iter()
                    .enumerate()
                    .filter(|(_, id)| *id == max_id)
                    .collect()
            } else {
                self.layout.panes.iter().enumerate().collect()
            };

        div()
            .flex_1()
            .h_full()
            .flex()
            .gap(px(10.0))
            .p(px(10.0))
            .bg(palette.bg_canvas)
            .children(
                visible_panes
                    .into_iter()
                    .map(|(idx, sid)| self.render_pane(idx, sid, palette, accent, cx)),
            )
            .into_any_element()
    }

    fn render_pane(
        &self,
        idx: usize,
        sid: &SessionId,
        palette: Palette,
        accent: Rgba,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let session = self.active_sessions.iter().find(|s| &s.id == sid);
        let title = session
            .map(|s| s.title.clone())
            .unwrap_or_else(|| "会话".to_owned());
        let kind_label = session
            .map(|s| s.agent_kind.as_str().to_owned())
            .unwrap_or_default();
        let cwd = session.map(|s| s.cwd.clone()).unwrap_or_default();
        let status = session.map(|s| s.status).unwrap_or(SessionStatus::Idle);
        let is_focused = idx == self.focused_pane_idx;
        let is_max = self.layout.maximized_pane_id.as_ref() == Some(sid);
        let sid_max = sid.clone();
        let sid_close = sid.clone();

        div()
            .id(SharedString::from(format!("pane-{}", sid.as_str())))
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .rounded(px(12.0))
            .bg(palette.bg_surface)
            .border_1()
            .border_color(if is_focused { accent } else { palette.border })
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.focused_pane_idx = idx;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .h(px(36.0))
                    .px(px(12.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(palette.border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .size(px(8.0))
                                    .rounded(px(4.0))
                                    .bg(palette.status_color(status)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(palette.text_primary)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(palette.bg_canvas)
                                    .text_xs()
                                    .text_color(palette.text_muted)
                                    .child(kind_label),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .id(SharedString::from(format!("max-{}", sid.as_str())))
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(palette.text_muted)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        if this.layout.maximized_pane_id.as_ref() == Some(&sid_max)
                                        {
                                            this.layout.maximized_pane_id = None;
                                        } else {
                                            this.layout.maximized_pane_id = Some(sid_max.clone());
                                        }
                                        this.persist_layout();
                                        cx.notify();
                                    }))
                                    .child(if is_max { "还原" } else { "放大" }),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("close-{}", sid.as_str())))
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .text_color(palette.text_muted)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.close_pane(&sid_close, cx);
                                    }))
                                    .child("×"),
                            ),
                    ),
            )
            .child({
                let messages = self
                    .messages_by_session
                    .get(sid)
                    .cloned()
                    .unwrap_or_default();
                let tools = self.tools_by_session.get(sid).cloned().unwrap_or_default();
                let approvals = self
                    .approvals_by_session
                    .get(sid)
                    .cloned()
                    .unwrap_or_default();
                let draft = self
                    .drafts
                    .get(sid)
                    .cloned()
                    .unwrap_or_else(|| TextFieldState::new("输入提示词…（Ctrl+Enter 发送）"));
                let is_busy = matches!(
                    status,
                    SessionStatus::Running | SessionStatus::WaitingApproval
                );
                let sid_send = sid.clone();
                let sid_stop = sid.clone();
                let can_send = !draft.value.trim().is_empty();
                let last_error = session.and_then(|s| s.last_error.clone());

                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .justify_between()
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .p(px(12.0))
                            .overflow_hidden()
                            .when(messages.is_empty() && tools.is_empty(), |el| {
                                el.child(
                                    div()
                                        .py(px(24.0))
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_color(palette.text_secondary)
                                                .child("输入提示词开始对话（Ctrl+Enter 发送）"),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(palette.text_muted)
                                                .child(format!("工作目录：{cwd}")),
                                        ),
                                )
                            })
                            .children(messages.iter().map(|msg| {
                                let mid = msg.id.as_str().to_owned();
                                let expanded = self.expanded_thinking.contains(&mid);
                                let entity = cx.entity().clone();
                                render_message_bubble(
                                    msg,
                                    &palette,
                                    accent,
                                    expanded,
                                    move |_, cx| {
                                        let key = mid.clone();
                                        entity.update(cx, |this, cx| {
                                            if !this.expanded_thinking.remove(&key) {
                                                this.expanded_thinking.insert(key);
                                            }
                                            cx.notify();
                                        });
                                    },
                                )
                            }))
                            .children(tools.iter().map(|tool| {
                                let tid = tool.id.as_str().to_owned();
                                let expanded = self.expanded_tools.contains(&tid);
                                let entity = cx.entity().clone();
                                render_tool_call_card(tool, &palette, expanded, move |_, cx| {
                                    let key = tid.clone();
                                    entity.update(cx, |this, cx| {
                                        if !this.expanded_tools.remove(&key) {
                                            this.expanded_tools.insert(key);
                                        }
                                        cx.notify();
                                    });
                                })
                            }))
                            .when_some(last_error, |el, err_text| {
                                el.child(
                                    div()
                                        .p(px(8.0))
                                        .rounded(px(8.0))
                                        .bg(palette.bg_canvas)
                                        .border_1()
                                        .border_color(palette.status_error)
                                        .text_xs()
                                        .text_color(palette.status_error)
                                        .child(err_text),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .p(px(10.0))
                            .border_t_1()
                            .border_color(palette.border)
                            .children(approvals.into_iter().map(|ap| {
                                let ap_sid = sid.clone();
                                let ap_id = ap.id.clone();
                                let ext_id = ap.external_request_id.clone();
                                let entity = cx.entity().clone();
                                render_approval_card(&ap, &palette, move |decision, _, cx| {
                                    entity.update(cx, |this, cx| {
                                        this.decide_approval(
                                            ap_sid.clone(),
                                            ap_id.clone(),
                                            ext_id.clone(),
                                            decision,
                                            cx,
                                        );
                                    });
                                })
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(div().flex_1().child(
                                        draft.render_box(&palette, is_focused, accent, None),
                                    ))
                                    .when(is_busy, |el| {
                                        el.child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "stop-{}",
                                                    sid.as_str()
                                                )))
                                                .px(px(10.0))
                                                .py(px(7.0))
                                                .rounded(px(8.0))
                                                .bg(palette.status_error)
                                                .text_xs()
                                                .text_color(rgb(0xffffff))
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.interrupt_turn(sid_stop.clone(), cx);
                                                }))
                                                .child("停止"),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "send-{}",
                                                sid.as_str()
                                            )))
                                            .px(px(12.0))
                                            .py(px(7.0))
                                            .rounded(px(8.0))
                                            .bg(if can_send {
                                                accent
                                            } else {
                                                palette.bg_surface_hover
                                            })
                                            .text_xs()
                                            .text_color(if can_send {
                                                rgb(0xffffff)
                                            } else {
                                                palette.text_muted
                                            })
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.send_composer_message(sid_send.clone(), cx);
                                            }))
                                            .child("发送"),
                                    ),
                            ),
                    )
            })
    }

    fn render_overlay(
        &self,
        palette: Palette,
        accent: Rgba,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let overlay = self.overlay.as_ref()?;
        let body = match overlay {
            ActiveOverlay::CommandPalette { query, selected } => {
                let items = filter_items(&self.build_palette_items(), &query.value);
                div()
                    .w(px(520.0))
                    .rounded(px(12.0))
                    .bg(palette.bg_overlay)
                    .border_1()
                    .border_color(palette.border)
                    .p(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(query.render_box(&palette, true, accent, None))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .children(items.iter().enumerate().take(8).map(|(i, it)| {
                                let cmd = it.command.clone();
                                let is_sel = i == *selected;
                                div()
                                    .id(SharedString::from(format!("pal-item-{i}")))
                                    .px(px(10.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .bg(if is_sel {
                                        palette.bg_surface_active
                                    } else {
                                        palette.bg_overlay
                                    })
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.execute_palette_command(cmd.clone(), cx);
                                    }))
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(palette.text_primary)
                                            .child(it.label.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(palette.text_muted)
                                            .child(it.hint.clone()),
                                    )
                            }))
                            .when(items.is_empty(), |el| {
                                el.child(
                                    div()
                                        .py(px(12.0))
                                        .text_xs()
                                        .text_color(palette.text_muted)
                                        .text_center()
                                        .child("无匹配结果"),
                                )
                            }),
                    )
                    .into_any_element()
            }
            ActiveOverlay::CreateSpace(modal) => div()
                .w(px(440.0))
                .rounded(px(12.0))
                .bg(palette.bg_overlay)
                .border_1()
                .border_color(palette.border)
                .p(px(18.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .text_base()
                        .text_color(palette.text_primary)
                        .child("创建 Space"),
                )
                .child(
                    div()
                        .id("field-space-name")
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(ActiveOverlay::CreateSpace(m)) = this.overlay.as_mut() {
                                m.active_field = SpaceModalField::Name;
                                cx.notify();
                            }
                        }))
                        .child(
                            div()
                                .text_xs()
                                .text_color(palette.text_secondary)
                                .child("名称（Tab 切换字段）"),
                        )
                        .child(modal.name.render_box(
                            &palette,
                            modal.active_field == SpaceModalField::Name,
                            accent,
                            modal.name_error.as_deref(),
                        )),
                )
                .child(
                    div()
                        .id("field-space-dir")
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(ActiveOverlay::CreateSpace(m)) = this.overlay.as_mut() {
                                m.active_field = SpaceModalField::RootDir;
                                cx.notify();
                            }
                        }))
                        .child(
                            div()
                                .text_xs()
                                .text_color(palette.text_secondary)
                                .child("绑定目录（本机已存在路径）"),
                        )
                        .child(modal.root_dir.render_box(
                            &palette,
                            modal.active_field == SpaceModalField::RootDir,
                            accent,
                            modal.dir_error.as_deref(),
                        )),
                )
                .child(div().flex().items_center().gap(px(8.0)).children(
                    SPACE_ACCENTS.iter().enumerate().map(|(i, hex)| {
                        let c = parse_hex_color(hex);
                        let selected = i == modal.accent_index;
                        div()
                            .id(SharedString::from(format!("accent-{i}")))
                            .size(px(22.0))
                            .rounded(px(11.0))
                            .bg(c)
                            .border_2()
                            .border_color(if selected { palette.text_primary } else { c })
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(ActiveOverlay::CreateSpace(m)) = this.overlay.as_mut() {
                                    m.accent_index = i;
                                    cx.notify();
                                }
                            }))
                    }),
                ))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("cancel-space-btn")
                                .px(px(12.0))
                                .py(px(6.0))
                                .rounded(px(8.0))
                                .bg(palette.bg_surface)
                                .text_xs()
                                .text_color(palette.text_secondary)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.overlay = None;
                                    cx.notify();
                                }))
                                .child("取消"),
                        )
                        .child(
                            div()
                                .id("confirm-space-btn")
                                .px(px(12.0))
                                .py(px(6.0))
                                .rounded(px(8.0))
                                .bg(accent)
                                .text_xs()
                                .text_color(rgb(0xffffff))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.submit_create_space(cx);
                                }))
                                .child("创建"),
                        ),
                )
                .into_any_element(),
            ActiveOverlay::ConfirmDeleteSpace {
                space_id,
                space_name,
            } => {
                let target_id = space_id.clone();
                div()
                    .w(px(380.0))
                    .rounded(px(12.0))
                    .bg(palette.bg_overlay)
                    .border_1()
                    .border_color(palette.border)
                    .p(px(18.0))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_base()
                            .text_color(palette.text_primary)
                            .child(format!("删除 Space「{space_name}」？")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(palette.text_secondary)
                            .child("将软删除该 Space 及其下属会话记录。"),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("cancel-del-space")
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .bg(palette.bg_surface)
                                    .text_xs()
                                    .text_color(palette.text_secondary)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.overlay = None;
                                        cx.notify();
                                    }))
                                    .child("取消"),
                            )
                            .child(
                                div()
                                    .id("confirm-del-space")
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .bg(palette.status_error)
                                    .text_xs()
                                    .text_color(rgb(0xffffff))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let _ = this.core.soft_delete_space(&target_id);
                                        this.overlay = None;
                                        this.reload_state();
                                        this.persist_layout();
                                        cx.notify();
                                    }))
                                    .child("确认删除"),
                            ),
                    )
                    .into_any_element()
            }
        };

        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::rgba(0x00000088))
                .child(body),
        )
    }
}

impl Render for ArcPiShell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::for_theme(self.theme);
        let accent = self.current_accent();

        div()
            .relative()
            .flex()
            .size_full()
            .bg(palette.bg_canvas)
            .text_color(palette.text_primary)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::on_toggle_palette))
            .on_action(cx.listener(Self::on_toggle_sidebar))
            .on_action(cx.listener(Self::on_toggle_maximize))
            .on_action(cx.listener(|this, _: &FocusPane1, _, cx| this.focus_pane_number(0, cx)))
            .on_action(cx.listener(|this, _: &FocusPane2, _, cx| this.focus_pane_number(1, cx)))
            .on_action(cx.listener(|this, _: &FocusPane3, _, cx| this.focus_pane_number(2, cx)))
            .on_action(cx.listener(|this, _: &FocusPane4, _, cx| this.focus_pane_number(3, cx)))
            .on_action(cx.listener(|this, _: &CloseOverlay, _, cx| {
                this.overlay = None;
                cx.notify();
            }))
            .on_key_down(cx.listener(Self::on_key_down))
            .when(!self.layout.sidebar_collapsed, |el| {
                el.child(self.render_sidebar(palette, accent, cx))
            })
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(self.render_topbar(palette, accent, cx))
                    .child(self.render_stage(palette, accent, cx)),
            )
            .when_some(self.render_overlay(palette, accent, cx), |el, ov| {
                el.child(ov)
            })
    }
}
