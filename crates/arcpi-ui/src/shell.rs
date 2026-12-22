use arcpi_contract::{
    AgentCommand, AgentKind, ApprovalDecision, MessageId, PermissionMode, ProfileId, SessionId,
    SessionStatus,
};
use arcpi_core::{AppCore, ThemeMode};
use gpui::{
    actions, canvas, div, img, point, prelude::*, px, rgb, size, svg, AnyElement, Bounds,
    ClipboardItem, Context, ElementInputHandler, EntityInputHandler, FocusHandle, Focusable,
    KeyBinding, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, PathPromptOptions,
    Pixels, Point, Rgba, ScrollEvent, ScrollHandle, SharedString, UTF16Selection, Window,
    WindowControlArea,
};
use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::time::Duration;

use crate::active_chat_page::{render_active_chat_page, ChatAnimFrame};
use crate::active_chat_popovers::{render_context_menu, render_git_menu, render_speed_menu};
use crate::components::{
    blinking_caret, button, dialog_surface, icon, icon_button, keycap, menu_row, menu_surface,
    segment_item, segmented_track, side_rule, ButtonSize, ButtonVariant, IconButtonSize,
};
use crate::file_changes_view::ChangeAnimState;
use crate::fm_state::{
    clamp_menu_pos, clamp_menu_pos_above, clamp_menu_pos_above_right, composer_popover_pos,
    ApprovalMode, AuxiliaryPanel, ChatMessageItem, ComposerProbes, FmOverlay, FmState, HostKind,
    MentionTarget, MockEntry, PaletteTarget, PopoverAlign, PopoverBaseline, ProfileEditorState,
    ProjectSortMode, RightPanelMode, SessionConfirmAction, SessionSortMode, SidebarSectionConfig,
    SidebarSectionId, SortDir, SortField, TabKind, TabStripPlace, ToastNotice, ViewMode,
};
use crate::fm_views::{
    render_alt_view, render_details_view, render_entry_icon, render_folder_icon,
    render_folder_open_icon, render_home_view, render_operations_panel, render_preview_panel,
};
use crate::icons::{agent_icon_path, LucideIcon};
use crate::input::{render_field_text_content, utf8_to_utf16_offset, TextFieldState};
use crate::live_session::ClaudeLiveStore;
use crate::motion::{fade_in, SpringSpec, SpringValue, MENU};
use crate::new_chat_page::render_new_chat_page;
use crate::new_chat_popovers::{
    render_approval_menu, render_attach_menu, render_host_menu, render_model_menu,
    render_profile_menu, render_project_menu,
};
use crate::right_panel::{
    clamp_right_panel_width, render_new_tab_menu, render_right_panel, MAIN_MIN_WIDTH,
    RIGHT_PANEL_MIN_WIDTH, RIGHT_PANEL_WIDTH, RIGHT_PANEL_WIDTH_WIDE, SPLITTER_W,
};
use crate::runtime::{PlatformEvent, PlatformSettings, SessionRuntime, SystemNotification};
use crate::settings_page::{render_settings_page, render_tab_strip_layout_choices};
use crate::terminal_text::{normalize_terminal_output, resolve_cd_command};
use crate::theme::{
    ArkeTheme, FmPalette, UiFont as _, DIALOG_W, DIALOG_W_WIDE, FS_12, FS_13, FS_14, FS_15,
    FW_STRONG, H_BAR, H_CTL, H_CTL_SM, H_ROW_SIDE, PAPER_GAP, RAIL_W, R_12, R_8, R_FULL, R_PAPER,
    R_ROW, SIDEBAR_W, S_12, S_16, S_2, S_20, S_4, S_6, S_8, TILE_H, TILE_ICON,
};
use crate::trace_view::TraceAnimState;
use crate::ui_store;

actions!(
    arcpi_fm,
    [
        FocusSearch,
        ToggleHidden,
        ToggleSidebar,
        NewTab,
        OpenPalette,
        OpenCommandPalette,
        CloseTab,
        UndoActionCmd,
        QuickPreviewCmd,
        DeleteSelectedCmd,
        RefreshFiles,
        FocusPane1,
        FocusPane2,
        FocusPane3,
        FocusPane4,
        CloseOverlay,
    ]
);

#[derive(Clone, Copy)]
enum TextMenuAction {
    Cut,
    Copy,
    Paste,
    SelectAll,
}

#[derive(Clone, Debug)]
pub(crate) struct PaneDrag {
    splitter_idx: usize,
    start_x: f32,
    start_ratios: Vec<f32>,
    stage_w: f32,
}

#[derive(Clone, Debug)]
struct DraggedHostProject {
    host: HostKind,
    id: u64,
    name: SharedString,
}

struct DragProjectGhost {
    label: SharedString,
}

#[derive(Clone)]
struct DraggedSession {
    project_name: String,
    title: String,
    agent: String,
    db_session_id: Option<SessionId>,
}

struct DragSessionGhost {
    label: SharedString,
}

impl Render for DragSessionGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(S_8))
            .py(px(S_4))
            .rounded(px(R_8))
            .bg(rgb(0x222326))
            .border_1()
            .border_color(palette_signal_fallback())
            .text_size(px(FS_12))
            .text_color(rgb(0xcdd0d5))
            .child(self.label.clone())
    }
}

fn palette_signal_fallback() -> Rgba {
    rgb(0xfb923c)
}

impl Render for DragProjectGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(S_8))
            .py(px(S_4))
            .rounded(px(R_8))
            .bg(rgb(0x222326))
            .border_1()
            .border_color(rgb(0xfb923c))
            .text_size(px(FS_12))
            .text_color(rgb(0xcdd0d5))
            .child(self.label.clone())
    }
}

pub fn default_key_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("ctrl-f", FocusSearch, None),
        KeyBinding::new("ctrl-h", ToggleHidden, None),
        KeyBinding::new("ctrl-b", ToggleSidebar, None),
        KeyBinding::new("ctrl-t", OpenPalette, None),
        KeyBinding::new("ctrl-k", OpenPalette, None),
        KeyBinding::new("ctrl-shift-p", OpenCommandPalette, None),
        KeyBinding::new("ctrl-w", CloseTab, None),
        KeyBinding::new("ctrl-z", UndoActionCmd, None),
        KeyBinding::new("space", QuickPreviewCmd, None),
        KeyBinding::new("delete", DeleteSelectedCmd, None),
        KeyBinding::new("f5", RefreshFiles, None),
        KeyBinding::new("ctrl-1", FocusPane1, None),
        KeyBinding::new("ctrl-2", FocusPane2, None),
        KeyBinding::new("ctrl-3", FocusPane3, None),
        KeyBinding::new("ctrl-4", FocusPane4, None),
        KeyBinding::new("escape", CloseOverlay, None),
    ]
}

fn enter_sends_message(enter_to_send: bool, shift: bool, ctrl: bool, alt: bool) -> bool {
    if alt || (shift && !ctrl) {
        false
    } else {
        ctrl || enter_to_send
    }
}

const SIDEBAR_MIN_W: f32 = 196.0;
const SIDEBAR_MAX_W: f32 = 420.0;
const SIDEBAR_COLLAPSE_THRESHOLD: f32 = 148.0;
const SIDEBAR_SPLITTER_W: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum SidebarDragResult {
    Collapsed,
    Width(f32),
}

fn sidebar_max_width(viewport_w: f32, right_panel_open: bool) -> f32 {
    let rp_reserve = if right_panel_open {
        RIGHT_PANEL_MIN_WIDTH + SPLITTER_W
    } else {
        0.0
    };
    (viewport_w - MAIN_MIN_WIDTH - rp_reserve - PAPER_GAP).clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W)
}

fn resolve_sidebar_drag(
    desired_w: f32,
    viewport_w: f32,
    right_panel_open: bool,
) -> SidebarDragResult {
    if desired_w < SIDEBAR_COLLAPSE_THRESHOLD {
        return SidebarDragResult::Collapsed;
    }
    let max_w = sidebar_max_width(viewport_w, right_panel_open);
    SidebarDragResult::Width(desired_w.clamp(SIDEBAR_MIN_W, max_w))
}

fn map_approval_to_permission(mode: ApprovalMode) -> PermissionMode {
    match mode {
        ApprovalMode::AskBeforeEdit => PermissionMode::Manual,
        ApprovalMode::AcceptEdits => PermissionMode::AcceptEdits,
        ApprovalMode::PlanOnly => PermissionMode::ReadOnly,
        // 安全护栏：Auto / FullAccess 不静默越权，仍走 Manual 由宿主显式审批
        ApprovalMode::Auto | ApprovalMode::FullAccess => PermissionMode::Manual,
    }
}

fn real_claude_model_arg(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "claude-opus-5.5" {
        return None;
    }
    Some(trimmed.to_owned())
}

fn agent_kind_from_label(agent: &str) -> AgentKind {
    let lower = agent.to_lowercase();
    if lower.contains("codex") {
        AgentKind::Codex
    } else if lower.contains("pi") {
        AgentKind::Pi
    } else {
        AgentKind::Claude
    }
}

fn agent_executable_default(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Claude => "claude",
        AgentKind::Codex => "codex",
        AgentKind::Pi => "pi",
    }
}

fn agent_display_label(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Claude => "Claude",
        AgentKind::Codex => "Codex",
        AgentKind::Pi => "Pi",
    }
}

/// 1:1 复刻 Arke 设计系统与「框架 + 圆角纸面」布局壳（保留用户定制的标题栏精简与侧栏命名）。
pub struct ArcPiShell {
    core: AppCore,
    runtime: Box<dyn SessionRuntime>,
    live_store: ClaudeLiveStore,
    live_sessions: HashMap<String, SessionId>,
    session_to_tab: HashMap<SessionId, String>,
    runtime_poll_active: bool,
    focus_handle: FocusHandle,
    theme: ArkeTheme,
    pub(crate) fm: FmState,
    pub(crate) chat_scroll: ScrollHandle,
    pub(crate) chat_scroll_spring: SpringValue,
    pub(crate) chat_scroll_tab_key: String,
    /// 非聚焦分屏会话各自的滚动句柄与弹簧状态。
    pub(crate) pane_scroll_handles: HashMap<String, ScrollHandle>,
    pub(crate) pane_scroll_springs: HashMap<String, SpringValue>,
    pub(crate) nav_wave_spring: SpringValue,
    pub(crate) nav_open_spring: SpringValue,
    pub(crate) changes_springs: HashMap<String, SpringValue>,
    pub(crate) trace_springs: HashMap<String, SpringValue>,
    pub(crate) right_panel_spring: SpringValue,
    pub(crate) right_panel_drag: Option<(f32, f32)>,
    pub(crate) pane_drag: Option<PaneDrag>,
    pub(crate) sidebar_width: f32,
    pub(crate) sidebar_drag: Option<(f32, f32)>,
    pub(crate) composer_probes: ComposerProbes,
    last_persisted_snapshot: String,
    /// 文本输入框右键菜单锚点（窗口坐标）。
    pub(crate) text_menu: Option<(f32, f32)>,
    close_hook_registered: bool,
    activate_requested: bool,
}

fn ui_snapshot_key(fm: &FmState, sidebar_width: f32) -> String {
    let ui = ui_store::snapshot_ui_state(fm, sidebar_width);
    let layout = ui_store::build_layout_record(fm, sidebar_width);
    let ui_json = serde_json::to_string(&ui).unwrap_or_default();
    let layout_json = serde_json::to_string(&layout).unwrap_or_default();
    format!("{ui_json}|{layout_json}")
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
        let mode = core.get_theme().unwrap_or(ThemeMode::Dark);
        let mut fm = FmState::new();
        fm.restore_sessions_from_core(&core);
        fm.open_new_chat_tab(None);
        let restored_ui = ui_store::restore_ui_state(&core, &mut fm);
        let sidebar_width = restored_ui
            .sidebar_width
            .unwrap_or(SIDEBAR_W)
            .clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W);
        let last_persisted_snapshot = ui_snapshot_key(&fm, sidebar_width);
        let mut shell = Self {
            core,
            runtime,
            live_store: ClaudeLiveStore::new(),
            live_sessions: HashMap::new(),
            session_to_tab: HashMap::new(),
            runtime_poll_active: false,
            focus_handle,
            theme: ArkeTheme::from_mode(mode),
            fm,
            chat_scroll: ScrollHandle::new(),
            chat_scroll_spring: SpringValue::new(0.0, SpringSpec::SCROLL),
            chat_scroll_tab_key: String::new(),
            pane_scroll_handles: HashMap::new(),
            pane_scroll_springs: HashMap::new(),
            nav_wave_spring: SpringValue::new(0.0, SpringSpec::SNAPPY),
            nav_open_spring: SpringValue::new(0.0, SpringSpec::SMOOTH),
            changes_springs: HashMap::new(),
            trace_springs: HashMap::new(),
            right_panel_spring: SpringValue::new(0.0, SpringSpec::SMOOTH),
            right_panel_drag: None,
            pane_drag: None,
            sidebar_width,
            sidebar_drag: None,
            composer_probes: ComposerProbes::default(),
            last_persisted_snapshot,
            text_menu: None,
            close_hook_registered: false,
            activate_requested: false,
        };
        shell.sync_platform_settings();
        shell.ensure_runtime_poller(cx);
        shell
    }

    fn sync_platform_settings(&mut self) {
        let settings = PlatformSettings {
            launch_on_startup: self.fm.settings.launch_on_startup,
            show_tray_icon: self.fm.settings.show_tray_icon,
            keep_running_in_bg: self.fm.settings.keep_running_in_bg,
            notify_on_approval: self.fm.settings.notify_on_approval,
            notify_on_complete: self.fm.settings.notify_on_complete,
        };
        self.runtime.sync_platform_settings(&settings);
    }

    fn open_chat_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if let Some(idx) = self.fm.tabs.iter().position(|tab| tab.chat_key() == key) {
            self.fm.select_tab(idx);
            self.fm.overlay = None;
            cx.notify();
            return true;
        }
        let mut target = None;
        'outer: for project in &self.fm.host_projects {
            for session in &project.sessions {
                let session_key = FmState::session_chat_key(
                    &project.name,
                    &session.title,
                    session.db_session_id.as_ref(),
                );
                if session_key == key {
                    target = Some((
                        project.name.clone(),
                        session.title.clone(),
                        session.agent.clone(),
                        session.db_session_id.clone(),
                    ));
                    break 'outer;
                }
            }
        }
        if let Some((project_name, title, agent, Some(db_id))) = target {
            self.open_persisted_session(&project_name, &title, &agent, &db_id, cx);
            true
        } else {
            false
        }
    }

    fn quit_application(&mut self, cx: &mut Context<Self>) {
        self.stop_all_right_terminals();
        let active_keys: Vec<String> = self.live_sessions.keys().cloned().collect();
        for key in active_keys {
            if let Some(sid) = self.live_sessions.remove(&key) {
                self.session_to_tab.remove(&sid);
                if let Err(err) = self.live_store.interrupt(&mut self.core, &sid) {
                    tracing::warn!(error = %err.message, "persist interrupt on quit failed");
                }
                self.runtime.stop_session(&sid);
            }
        }
        self.persist_ui_state_if_dirty();
        cx.quit();
    }

    fn handle_platform_events(&mut self, events: Vec<PlatformEvent>, cx: &mut Context<Self>) {
        let mut changed = false;
        for event in events {
            match event {
                PlatformEvent::ShowMainWindow => {
                    self.activate_requested = true;
                    changed = true;
                }
                PlatformEvent::ShowSettings => {
                    self.fm.open_settings_page();
                    self.activate_requested = true;
                    changed = true;
                }
                PlatformEvent::OpenSession(key) => {
                    if !self.open_chat_key(&key, cx) {
                        self.fm.toast = Some(ToastNotice {
                            message: "目标会话不存在或已删除".to_owned(),
                            can_undo: false,
                        });
                    }
                    self.activate_requested = true;
                    changed = true;
                }
                PlatformEvent::QuitRequested => {
                    self.quit_application(cx);
                    return;
                }
                PlatformEvent::Error(message) => {
                    self.fm.toast = Some(ToastNotice {
                        message,
                        can_undo: false,
                    });
                    changed = true;
                }
            }
        }
        if changed {
            cx.notify();
        }
    }

    fn persist_ui_state_if_dirty(&mut self) {
        if self.sidebar_drag.is_some() || self.right_panel_drag.is_some() {
            return;
        }
        let key = ui_snapshot_key(&self.fm, self.sidebar_width);
        if key == self.last_persisted_snapshot {
            return;
        }
        let ui = ui_store::snapshot_ui_state(&self.fm, self.sidebar_width);
        let layout = ui_store::build_layout_record(&self.fm, self.sidebar_width);
        match ui_store::persist_ui_state(&mut self.core, &ui, &layout) {
            Ok(()) => self.last_persisted_snapshot = key,
            Err(err) => {
                tracing::warn!(error = %err.message, "persist ui state failed");
            }
        }
    }

    fn add_project_persisted(&mut self, host: HostKind, input: String) -> Option<u64> {
        ui_store::add_project(&mut self.core, &mut self.fm, host, input)
    }

    fn rename_project_persisted(&mut self, project_id: u64, new_name: String) -> bool {
        ui_store::rename_project(&mut self.core, &mut self.fm, project_id, new_name)
    }

    fn delete_project_persisted(&mut self, project_id: u64) {
        ui_store::delete_project(&mut self.core, &mut self.fm, project_id);
    }

    fn rename_session_persisted(
        &mut self,
        project_id: u64,
        session_id: u64,
        new_title: String,
    ) -> bool {
        ui_store::rename_session(
            &mut self.core,
            &mut self.fm,
            project_id,
            session_id,
            new_title,
        )
    }

    fn toggle_session_pin_persisted(&mut self, project_id: u64, session_id: u64) {
        ui_store::toggle_session_pin(&mut self.core, &mut self.fm, project_id, session_id);
    }

    fn toggle_session_archive_persisted(&mut self, project_id: u64, session_id: u64) {
        ui_store::toggle_session_archive(&mut self.core, &mut self.fm, project_id, session_id);
    }

    fn delete_session_persisted(&mut self, project_id: u64, session_id: u64) {
        ui_store::delete_session(&mut self.core, &mut self.fm, project_id, session_id);
    }

    fn undo_last_persisted(&mut self) {
        if let Some(action) = self.fm.undo_last() {
            ui_store::apply_undo(&mut self.core, &self.fm, &action);
        }
    }

    /// 推进当前会话所有文件修改卡片（L2 文件列表与 L3 Diff 抽屉）的双向弹簧动画。
    fn tick_changes_animations(
        &mut self,
        tab_key: &str,
        window: &mut Window,
    ) -> Vec<(usize, ChangeAnimState)> {
        struct ChangeSpec {
            msg_idx: usize,
            group_open: bool,
            files: Vec<(u64, bool)>,
        }
        let specs: Vec<ChangeSpec> = self
            .fm
            .chat_threads
            .get(tab_key)
            .map(|thread| {
                thread
                    .items
                    .iter()
                    .enumerate()
                    .filter_map(|(mi, item)| match item {
                        ChatMessageItem::Assistant {
                            changes: Some(set), ..
                        } if !set.files.is_empty() => Some(ChangeSpec {
                            msg_idx: mi,
                            group_open: set.expanded,
                            files: set.files.iter().map(|f| (f.id, f.expanded)).collect(),
                        }),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();

        let mut out = Vec::with_capacity(specs.len());
        for ChangeSpec {
            msg_idx: mi,
            group_open,
            files,
        } in specs
        {
            let gkey = format!("{tab_key}#chg-{mi}");
            let g_target = if group_open { 1.0 } else { 0.0 };
            let g_spring = self
                .changes_springs
                .entry(gkey)
                .or_insert_with(|| SpringValue::new(g_target, SpringSpec::SMOOTH));
            g_spring.set_target(g_target);
            let group_t = g_spring.tick(window);

            let mut file_ts = Vec::with_capacity(files.len());
            for (fid, open) in files {
                let fkey = format!("{tab_key}#chg-{mi}-f-{fid}");
                let f_target = if open { 1.0 } else { 0.0 };
                let f_spring = self
                    .changes_springs
                    .entry(fkey)
                    .or_insert_with(|| SpringValue::new(f_target, SpringSpec::SMOOTH));
                f_spring.set_target(f_target);
                file_ts.push((fid, f_spring.tick(window)));
            }
            out.push((mi, ChangeAnimState { group_t, file_ts }));
        }
        out
    }

    /// 推进当前会话所有「执行过程」容器及各步骤的双向弹簧动画。
    fn tick_trace_animations(
        &mut self,
        tab_key: &str,
        window: &mut Window,
    ) -> Vec<(u64, TraceAnimState)> {
        struct TraceSpec {
            gid: u64,
            group_open: bool,
            steps: Vec<(u64, bool)>,
        }
        let specs: Vec<TraceSpec> = self
            .fm
            .chat_threads
            .get(tab_key)
            .map(|thread| {
                thread
                    .items
                    .iter()
                    .filter_map(|item| match item {
                        ChatMessageItem::Trace(group) => Some(TraceSpec {
                            gid: group.id,
                            group_open: group.expanded,
                            steps: group.steps.iter().map(|s| (s.id, s.expanded)).collect(),
                        }),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();

        let mut out = Vec::with_capacity(specs.len());
        for TraceSpec {
            gid,
            group_open,
            steps,
        } in specs
        {
            let gkey = format!("{tab_key}#trc-{gid}");
            let g_target = if group_open { 1.0 } else { 0.0 };
            let g_spring = self
                .trace_springs
                .entry(gkey)
                .or_insert_with(|| SpringValue::new(g_target, SpringSpec::SMOOTH));
            g_spring.set_target(g_target);
            let group_t = g_spring.tick(window);

            let mut step_ts = Vec::with_capacity(steps.len());
            for (sid, open) in steps {
                let skey = format!("{tab_key}#trc-{gid}-s-{sid}");
                let s_target = if open { 1.0 } else { 0.0 };
                let s_spring = self
                    .trace_springs
                    .entry(skey)
                    .or_insert_with(|| SpringValue::new(s_target, SpringSpec::SMOOTH));
                s_spring.set_target(s_target);
                step_ts.push((sid, s_spring.tick(window)));
            }
            out.push((gid, TraceAnimState { group_t, step_ts }));
        }
        out
    }

    /// 接管正文滚轮事件：触控板保持 1:1 跟手，鼠标阶梯滚轮通过 `SpringValue` 临界阻尼平滑滑行。
    pub(crate) fn on_chat_scroll(
        &mut self,
        ev: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let delta = ev.delta.pixel_delta(window.line_height());
        let dy = f32::from(delta.y);
        let dx = f32::from(delta.x);
        // 仅在纵向主导滚动时接管，横向滚动（如宽代码块）交给原生逻辑
        if dy.abs() < 0.01 || dx.abs() > dy.abs() {
            return;
        }
        let max_y = f32::from(self.chat_scroll.max_offset().y).max(0.0);
        if max_y <= 0.0 {
            return;
        }

        if ev.delta.precise() {
            // 高精度触控板：直接 1:1 跟手并保持弹簧状态同步
            let cur_y = f32::from(self.chat_scroll.offset().y);
            let next_y = (cur_y + dy).clamp(-max_y, 0.0);
            self.chat_scroll_spring.snap_to(next_y);
            self.chat_scroll.set_offset(point(px(0.0), px(next_y)));
            cx.stop_propagation();
            cx.notify();
            return;
        }

        // 普通鼠标滚轮：阻止 GPUI 默认整格跳变，改由弹簧驱动顺滑惯性滚动
        cx.stop_propagation();
        if !self.chat_scroll_spring.is_animating() {
            let cur_y = f32::from(self.chat_scroll.offset().y).clamp(-max_y, 0.0);
            self.chat_scroll_spring.snap_to(cur_y);
        }
        let next_target = (self.chat_scroll_spring.target + dy * 1.15).clamp(-max_y, 0.0);
        self.chat_scroll_spring.set_target(next_target);
        cx.notify();
    }

    fn set_arke_theme(&mut self, next: ArkeTheme, cx: &mut Context<Self>) {
        self.theme = next;
        let _ = self.core.set_theme(next.to_mode());
        cx.notify();
    }

    pub(crate) fn set_arke_theme_pub(&mut self, next: ArkeTheme, cx: &mut Context<Self>) {
        self.set_arke_theme(next, cx);
    }

    /// 提交新对话：本机真实目录 + Claude 自动接入 `claude` CLI 流式进程，其余平滑走 Mock。
    pub(crate) fn submit_new_chat_and_dispatch(&mut self, cx: &mut Context<Self>) {
        if matches!(self.fm.overlay, Some(FmOverlay::PathMentionMenu { .. })) {
            self.fm.overlay = None;
        }
        let prompt = self.fm.new_chat.input.value.trim().to_owned();
        if prompt.is_empty() {
            return;
        }
        let Some(pid) = self.fm.new_chat.project_id else {
            self.fm.toast = Some(ToastNotice {
                message: "请先选择项目后再输入".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        };
        let agent = self.fm.new_chat.agent.clone();
        let kind = agent_kind_from_label(&agent);
        let project_opt = self.fm.host_project_by_id(pid).cloned();
        let can_run_live = project_opt.as_ref().is_some_and(|p| {
            p.host == HostKind::ThisPc && !p.archived && PathBuf::from(&p.path).is_dir()
        });

        if can_run_live {
            let Some(proj) = project_opt else {
                return;
            };
            let title: String = prompt.chars().take(24).collect();
            let preferred_profile = self.fm.new_chat.profile_id.clone().filter(|id| {
                self.core
                    .get_profile(id)
                    .ok()
                    .flatten()
                    .is_some_and(|profile| profile.kind == kind)
            });
            let record = match self.live_store.create_agent_session_with_profile(
                &mut self.core,
                kind,
                preferred_profile.as_ref(),
                &proj.path,
                &proj.name,
                &title,
            ) {
                Ok(record) => record,
                Err(err) => {
                    self.fm.record_live_error(
                        &format!("{}/{}", proj.name, title),
                        format!("创建本地会话失败：{}", err.message),
                    );
                    cx.notify();
                    return;
                }
            };
            let Some((_, _, tab_key)) =
                self.fm
                    .create_live_chat_session(pid, &agent, &prompt, record.id.clone())
            else {
                let _ = self.live_store.fail_session(
                    &mut self.core,
                    &record.id,
                    "创建 UI 会话标签失败",
                );
                return;
            };
            // 启动快照：用户本次选择 > Profile 默认模型 > 内置默认；权限以 Profile 为准。
            let profile_for_new = self.core.get_profile(&record.profile_id).ok().flatten();
            let explicit_model = if self.fm.new_chat.model_explicit {
                match kind {
                    AgentKind::Claude => real_claude_model_arg(&self.fm.new_chat.model_name),
                    _ => {
                        let trimmed = self.fm.new_chat.model_name.trim();
                        (!trimmed.is_empty()).then(|| trimmed.to_owned())
                    }
                }
            } else {
                None
            };
            let launch_model = explicit_model.or_else(|| {
                profile_for_new
                    .as_ref()
                    .and_then(|profile| profile.default_model.clone())
                    .filter(|model| !model.trim().is_empty())
            });
            let launch_permission = profile_for_new
                .as_ref()
                .map(|profile| profile.permission_mode)
                .unwrap_or_else(|| map_approval_to_permission(self.fm.new_chat.approval));
            self.fm.set_session_launch_snapshot(
                &tab_key,
                crate::fm_state::SessionLaunchSnapshot {
                    profile_id: Some(record.profile_id.clone()),
                    model: launch_model,
                    permission: Some(launch_permission),
                },
            );
            self.nav_open_spring.snap_to(0.0);
            self.spawn_git_probe_if_needed(cx);
            self.dispatch_live_agent_message(tab_key, PathBuf::from(&proj.path), prompt, cx);
            cx.notify();
            return;
        }

        self.fm.toast = Some(ToastNotice {
            message: "无法启动会话：当前仅支持本机存在的真实项目目录，请检查项目路径或重新添加项目"
                .to_owned(),
            can_undo: false,
        });
        cx.notify();
    }

    fn submit_live_prompt_for_tab(&mut self, tab_key: &str, prompt: &str, cx: &mut Context<Self>) {
        let Some(session_id) = self.fm.active_thread_db_session(tab_key) else {
            return;
        };
        self.fm.start_live_user_turn(tab_key, prompt);
        let proj_dir = self
            .core
            .get_session(&session_id)
            .ok()
            .flatten()
            .map(|session| PathBuf::from(session.cwd))
            .or_else(|| {
                self.fm
                    .project_path_for_chat_key(tab_key)
                    .map(PathBuf::from)
            })
            .or_else(|| self.fm.active_project_path().map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));
        self.dispatch_live_agent_message(tab_key.to_owned(), proj_dir, prompt.to_owned(), cx);
    }

    /// 提交当前对话页追加回复；`broadcast` 为真且处于分屏时，将同一指令分发到所有分屏会话。
    pub(crate) fn submit_active_chat_reply(&mut self, cx: &mut Context<Self>) {
        self.submit_active_chat_reply_with_broadcast(false, cx);
    }

    pub(crate) fn submit_active_chat_reply_with_broadcast(
        &mut self,
        broadcast: bool,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.fm.overlay, Some(FmOverlay::PathMentionMenu { .. })) {
            self.fm.overlay = None;
        }
        let tab_key = self.fm.active_tab().chat_key().to_owned();
        let prompt = self.fm.chat_reply_input.value.trim().to_owned();
        if prompt.is_empty() {
            return;
        }
        if broadcast && self.fm.is_split_active() {
            let keys: Vec<String> = self
                .fm
                .tiled_pane_indices()
                .into_iter()
                .filter_map(|(idx, _)| {
                    self.fm
                        .tabs
                        .get(idx)
                        .and_then(|tab| tab.agent.as_ref().map(|_| tab.chat_key().to_owned()))
                })
                .collect();
            let mut sent = 0usize;
            for key in keys {
                if self.fm.active_thread_db_session(&key).is_some() {
                    self.submit_live_prompt_for_tab(&key, &prompt, cx);
                    sent += 1;
                }
            }
            if sent > 0 {
                self.fm.chat_reply_input.clear();
                self.fm.toast = Some(ToastNotice {
                    message: format!("已将指令广播到 {sent} 个分屏会话"),
                    can_undo: false,
                });
                cx.notify();
                return;
            }
        }
        if self.fm.active_thread_db_session(&tab_key).is_none() {
            if self.fm.submit_chat_reply() {
                cx.notify();
            }
            return;
        }
        self.fm.chat_reply_input.clear();
        self.submit_live_prompt_for_tab(&tab_key, &prompt, cx);
        cx.notify();
    }

    fn dispatch_live_agent_message(
        &mut self,
        tab_key: String,
        project_dir: PathBuf,
        prompt: String,
        cx: &mut Context<Self>,
    ) {
        let Some(session_id) = self.fm.active_thread_db_session(&tab_key) else {
            self.fm
                .record_live_error(&tab_key, "缺少本地会话记录，无法发送".to_owned());
            return;
        };

        // 先落库用户消息并推进状态机（client_msg_id 用 UUIDv7，避免重启后计数冲突）
        let client_msg_id = MessageId::new_v7().to_string();
        if let Err(err) =
            self.live_store
                .prepare_turn(&mut self.core, &session_id, &client_msg_id, &prompt)
        {
            self.fm
                .record_live_error(&tab_key, format!("写入会话消息失败：{}", err.message));
            return;
        }

        if !self.live_sessions.contains_key(&tab_key) {
            let session_record = self.core.get_session(&session_id).ok().flatten();
            let kind = session_record
                .as_ref()
                .map(|session| session.agent_kind)
                .unwrap_or_else(|| {
                    agent_kind_from_label(self.fm.active_tab().agent.as_deref().unwrap_or("Claude"))
                });
            let launch = self.fm.chat_threads.get(&tab_key).map(|thread| {
                (
                    thread.launch_profile_id.clone(),
                    thread.launch_model.clone(),
                    thread.launch_permission,
                )
            });
            let persisted_snapshot = self.fm.launch_snapshots.get(&tab_key).cloned();
            let launch_profile_id = launch
                .as_ref()
                .and_then(|(id, _, _)| id.clone())
                .or_else(|| {
                    persisted_snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.profile_id.clone())
                })
                .or_else(|| {
                    session_record
                        .as_ref()
                        .map(|session| session.profile_id.clone())
                });
            let profile = launch_profile_id
                .as_ref()
                .and_then(|id| self.core.get_profile(id).ok().flatten());
            let resume_id = self
                .fm
                .chat_threads
                .get(&tab_key)
                .and_then(|t| t.external_session_id.clone())
                .or_else(|| {
                    session_record
                        .as_ref()
                        .and_then(|session| session.external_session_id.clone())
                });
            let executable = profile
                .as_ref()
                .map(|p| p.executable.trim().to_owned())
                .filter(|executable| !executable.is_empty())
                .unwrap_or_else(|| agent_executable_default(kind).to_owned());
            let snapshot_model = launch
                .as_ref()
                .and_then(|(_, model, _)| model.clone())
                .or_else(|| {
                    persisted_snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.model.clone())
                });
            let model = snapshot_model
                .filter(|model| !model.trim().is_empty())
                .or_else(|| {
                    profile
                        .as_ref()
                        .and_then(|p| p.default_model.clone())
                        .filter(|model| !model.trim().is_empty())
                })
                .or_else(|| {
                    if self.fm.new_chat.model_explicit {
                        match kind {
                            AgentKind::Claude => {
                                real_claude_model_arg(&self.fm.new_chat.model_name)
                            }
                            _ => {
                                let trimmed = self.fm.new_chat.model_name.trim();
                                (!trimmed.is_empty()).then(|| trimmed.to_owned())
                            }
                        }
                    } else {
                        None
                    }
                });
            let permission_mode = launch
                .as_ref()
                .and_then(|(_, _, permission)| *permission)
                .or_else(|| persisted_snapshot.as_ref().and_then(|s| s.permission))
                .or_else(|| profile.as_ref().map(|p| p.permission_mode))
                .unwrap_or_else(|| map_approval_to_permission(self.fm.new_chat.approval));
            let extra_args = profile
                .as_ref()
                .map(|p| p.extra_args.clone())
                .unwrap_or_default();
            let start_cmd = AgentCommand::StartSession {
                session_id: session_id.clone(),
                cwd: project_dir,
                executable,
                model,
                permission_mode,
                extra_args,
                resume_external_id: resume_id,
            };
            let label = agent_display_label(kind);
            if let Err(err) = self.runtime.ensure_started(kind, &start_cmd) {
                let message = format!("启动 {label} 失败：{}", err.message);
                self.fm.record_live_error(&tab_key, message.clone());
                if let Err(persist_err) =
                    self.live_store
                        .fail_session(&mut self.core, &session_id, &message)
                {
                    tracing::warn!(
                        error = %persist_err.message,
                        "persist agent start failure failed"
                    );
                }
                return;
            }
            self.live_sessions
                .insert(tab_key.clone(), session_id.clone());
            self.session_to_tab
                .insert(session_id.clone(), tab_key.clone());
        }

        let msg_cmd = AgentCommand::SendUserMessage {
            session_id: session_id.clone(),
            client_msg_id,
            text: prompt,
            streaming_behavior: None,
        };
        if let Err(err) = self.runtime.send_command(&session_id, msg_cmd) {
            let message = format!("发送消息给 Agent 失败：{}", err.message);
            self.fm.record_live_error(&tab_key, message.clone());
            self.runtime.stop_session(&session_id);
            self.live_sessions.remove(&tab_key);
            self.session_to_tab.remove(&session_id);
            if let Err(persist_err) =
                self.live_store
                    .fail_session(&mut self.core, &session_id, &message)
            {
                tracing::warn!(
                    error = %persist_err.message,
                    "persist claude send failure failed"
                );
            }
            return;
        }
        self.ensure_runtime_poller(cx);
    }

    pub(crate) fn respond_to_approval(
        &mut self,
        tab_key: &str,
        external_request_id: &str,
        allow: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(session_id) = self
            .live_sessions
            .get(tab_key)
            .cloned()
            .or_else(|| self.fm.active_thread_db_session(tab_key))
        else {
            return;
        };
        let decision = if allow {
            ApprovalDecision::AllowOnce
        } else {
            ApprovalDecision::Deny
        };
        // C3：先在 SQLite 原子落定，仅 changed == 1 才允许回传子进程
        match self.live_store.resolve_approval(
            &mut self.core,
            &session_id,
            external_request_id,
            decision,
        ) {
            Ok(true) => {
                self.fm
                    .resolve_pending_approval(tab_key, external_request_id);
                let cmd = AgentCommand::RespondApproval {
                    session_id: session_id.clone(),
                    external_request_id: external_request_id.to_owned(),
                    decision,
                    feedback: None,
                };
                if let Err(err) = self.runtime.send_command(&session_id, cmd) {
                    self.fm
                        .record_live_error(tab_key, format!("回传审批失败：{}", err.message));
                }
            }
            Ok(false) => {
                // 已决议/不存在：只清理 UI，防止重复回传
                self.fm
                    .resolve_pending_approval(tab_key, external_request_id);
            }
            Err(err) => {
                self.fm
                    .resolve_pending_approval(tab_key, external_request_id);
                self.fm
                    .record_live_error(tab_key, format!("记录审批决议失败：{}", err.message));
            }
        }
        cx.notify();
    }

    /// 当前会话是否正在运行真实 Agent 进程（含等待审批或仍在流式输出）。
    fn is_db_session_running(&self, db_id: &SessionId) -> bool {
        let key = db_id.as_str();
        if self.live_sessions.contains_key(key) {
            return true;
        }
        if self
            .fm
            .chat_threads
            .get(key)
            .is_some_and(|t| t.is_streaming || !t.pending_approvals.is_empty())
        {
            return true;
        }
        self.core
            .get_session(db_id)
            .ok()
            .flatten()
            .is_some_and(|s| {
                matches!(
                    s.status,
                    SessionStatus::Running | SessionStatus::WaitingApproval
                )
            })
    }

    /// 停止并清理某本地会话的实时进程与 UI 流式状态；`remove_tab` 为真时同时关闭对应标签。
    fn stop_live_session_for_db(&mut self, db_id: &SessionId, remove_tab: bool) {
        let key = db_id.as_str().to_owned();
        let has_process = self.live_sessions.contains_key(&key);
        if has_process {
            let _ = self.runtime.send_command(
                db_id,
                AgentCommand::InterruptTurn {
                    session_id: db_id.clone(),
                },
            );
            self.runtime.stop_session(db_id);
            if let Err(err) = self.live_store.interrupt(&mut self.core, db_id) {
                tracing::warn!(error = %err.message, "persist session interrupt on stop failed");
            }
            self.live_sessions.remove(&key);
            self.session_to_tab.remove(db_id);
        } else if self.is_db_session_running(db_id) {
            if let Err(err) = self.live_store.interrupt(&mut self.core, db_id) {
                tracing::warn!(error = %err.message, "persist session interrupt failed");
            }
        }
        if let Some(thread) = self.fm.chat_threads.get_mut(&key) {
            thread.is_streaming = false;
            thread.live_phase = crate::fm_state::LivePhase::Idle;
            thread.live_status_hint.clear();
            thread.stream_started_at = None;
            thread.pending_approvals.clear();
        }
        if remove_tab {
            self.fm.chat_threads.remove(&key);
            while let Some(pos) = self
                .fm
                .tabs
                .iter()
                .position(|t| t.kind == TabKind::Workspace && t.chat_key() == key)
            {
                self.fm.tabs.remove(pos);
                if pos < self.fm.active_tab_idx {
                    self.fm.active_tab_idx = self.fm.active_tab_idx.saturating_sub(1);
                }
            }
            if self.fm.tabs.is_empty() {
                self.fm.open_new_chat_tab(None);
            } else if self.fm.active_tab_idx >= self.fm.tabs.len() {
                self.fm.active_tab_idx = self.fm.tabs.len() - 1;
            }
        }
    }

    pub(crate) fn stop_right_terminal_tab(&mut self, tab_id: u64) {
        let term_id = format!("right-term-{tab_id}");
        self.runtime.terminal_stop(&term_id);
        if let Some(tab) = self.fm.right_panel.tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.term_running = false;
            tab.term_started = false;
        }
    }

    pub(crate) fn stop_all_right_terminals(&mut self) {
        let ids: Vec<u64> = self
            .fm
            .right_panel
            .tabs
            .iter()
            .filter(|tab| tab.mode == RightPanelMode::Terminal)
            .map(|tab| tab.id)
            .collect();
        for id in ids {
            self.stop_right_terminal_tab(id);
        }
        self.fm.right_terminal_focused = false;
    }

    pub(crate) fn stop_active_right_terminal(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.fm.right_panel.active_tab_mut() {
            if tab.mode != RightPanelMode::Terminal {
                return;
            }
            let term_id = format!("right-term-{}", tab.id);
            self.runtime.terminal_stop(&term_id);
            tab.term_running = false;
            tab.term_started = false;
            tab.term_exit_code = None;
            tab.term_output.push_str("\n[终端已停止]\n");
        }
        cx.notify();
    }

    pub(crate) fn restart_active_right_terminal(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.fm.right_panel.active_tab_mut() {
            if tab.mode != RightPanelMode::Terminal {
                return;
            }
            let term_id = format!("right-term-{}", tab.id);
            self.runtime.terminal_stop(&term_id);
            tab.term_running = false;
            tab.term_started = false;
            tab.term_exit_code = None;
            tab.term_history_idx = None;
            tab.term_output
                .push_str("\n[终端已重启，下一次命令将启动新会话]\n");
        }
        cx.notify();
    }

    pub(crate) fn clear_active_right_terminal(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.fm.right_panel.active_tab_mut() {
            if tab.mode == RightPanelMode::Terminal {
                tab.term_output.clear();
                tab.term_input.clear();
                tab.term_search.clear();
                tab.term_search_focused = false;
            }
        }
        self.fm.toast = Some(ToastNotice {
            message: "已清空终端输出（不影响正在运行的命令）".to_owned(),
            can_undo: false,
        });
        cx.notify();
    }

    pub(crate) fn copy_active_right_terminal_output(&mut self, cx: &mut Context<Self>) {
        let output = self
            .fm
            .right_panel
            .active_tab()
            .filter(|tab| tab.mode == RightPanelMode::Terminal)
            .map(|tab| tab.term_output.clone())
            .unwrap_or_default();
        if output.trim().is_empty() {
            self.fm.toast = Some(ToastNotice {
                message: "终端暂无输出可复制".to_owned(),
                can_undo: false,
            });
        } else {
            let len = output.len();
            cx.write_to_clipboard(ClipboardItem::new_string(output));
            self.fm.toast = Some(ToastNotice {
                message: format!("已复制终端输出（{len} 字节）"),
                can_undo: false,
            });
        }
        cx.notify();
    }

    pub(crate) fn run_right_terminal_command(&mut self, cx: &mut Context<Self>) {
        let Some((tab_id, line)) = self
            .fm
            .right_panel
            .active_tab()
            .filter(|tab| tab.mode == RightPanelMode::Terminal)
            .map(|tab| (tab.id, tab.term_input.value.trim().to_owned()))
        else {
            return;
        };
        if line.is_empty() {
            return;
        }
        let term_id = format!("right-term-{tab_id}");
        let shell_name = self.fm.settings.terminal_shell.clone();
        let cwd = self
            .fm
            .right_panel
            .active_tab()
            .and_then(|tab| tab.term_cwd.clone())
            .or_else(|| self.fm.active_project_path());
        let started = self
            .fm
            .right_panel
            .active_tab()
            .is_some_and(|tab| tab.term_started);
        if !started {
            match self
                .runtime
                .terminal_start_with_shell(&term_id, cwd.as_deref(), &shell_name)
            {
                Ok(()) => {
                    let shell_label = if shell_name == "powershell" {
                        "PowerShell"
                    } else {
                        "cmd"
                    };
                    if let Some(tab) = self
                        .fm
                        .right_panel
                        .tabs
                        .iter_mut()
                        .find(|tab| tab.id == tab_id)
                    {
                        tab.term_started = true;
                        tab.term_running = true;
                        tab.term_exit_code = None;
                        tab.term_cwd = cwd.clone();
                        tab.term_output.push_str(&format!(
                            "ArcPi 终端（{shell_label}） · 工作目录：{}\n",
                            cwd.as_deref().unwrap_or("默认")
                        ));
                    }
                }
                Err(err) => {
                    if let Some(tab) = self
                        .fm
                        .right_panel
                        .tabs
                        .iter_mut()
                        .find(|tab| tab.id == tab_id)
                    {
                        tab.term_output
                            .push_str(&format!("启动终端失败：{}\n", err.message));
                    }
                    cx.notify();
                    return;
                }
            }
        }
        if let Some(tab) = self
            .fm
            .right_panel
            .tabs
            .iter_mut()
            .find(|tab| tab.id == tab_id)
        {
            tab.term_input.clear();
            if tab.term_history.last().map(String::as_str) != Some(line.as_str()) {
                tab.term_history.push(line.clone());
                if tab.term_history.len() > 200 {
                    tab.term_history.remove(0);
                }
            }
            tab.term_history_idx = None;
            tab.term_output.push_str(&format!("> {line}\n"));
            if tab.term_output.len() > 200_000 {
                let mut cut = tab.term_output.len() - 200_000;
                while cut < tab.term_output.len() && !tab.term_output.is_char_boundary(cut) {
                    cut += 1;
                }
                tab.term_output.drain(..cut);
            }
        }
        if let Err(err) = self.runtime.terminal_send_line(&term_id, &line) {
            if let Some(tab) = self
                .fm
                .right_panel
                .tabs
                .iter_mut()
                .find(|tab| tab.id == tab_id)
            {
                tab.term_output
                    .push_str(&format!("发送命令失败：{}\n", err.message));
                tab.term_running = false;
            }
        } else {
            let current = self
                .fm
                .right_panel
                .tabs
                .iter()
                .find(|tab| tab.id == tab_id)
                .and_then(|tab| tab.term_cwd.clone())
                .or_else(|| self.fm.active_project_path());
            if let Some(next_cwd) = resolve_cd_command(current.as_deref(), &line) {
                if let Some(tab) = self
                    .fm
                    .right_panel
                    .tabs
                    .iter_mut()
                    .find(|tab| tab.id == tab_id)
                {
                    tab.term_cwd = Some(next_cwd);
                }
            }
        }
        self.ensure_runtime_poller(cx);
        cx.notify();
    }

    fn update_mention_overlay(&mut self, target: MentionTarget) {
        let (value, focused) = match target {
            MentionTarget::NewChat => (
                self.fm.new_chat.input.value.clone(),
                self.fm.new_chat.focused && self.fm.new_chat.project_id.is_some(),
            ),
            MentionTarget::Chat => (
                self.fm.chat_reply_input.value.clone(),
                self.fm.chat_reply_focused,
            ),
        };
        if !focused {
            if matches!(self.fm.overlay, Some(FmOverlay::PathMentionMenu { .. })) {
                self.fm.overlay = None;
            }
            return;
        }
        let Some(at) = value.rfind('@') else {
            if matches!(self.fm.overlay, Some(FmOverlay::PathMentionMenu { .. })) {
                self.fm.overlay = None;
            }
            return;
        };
        let before_ok = at == 0 || value[..at].chars().last().is_some_and(char::is_whitespace);
        let query = &value[at + 1..];
        if !before_ok || query.chars().any(char::is_whitespace) || query.len() > 160 {
            if matches!(self.fm.overlay, Some(FmOverlay::PathMentionMenu { .. })) {
                self.fm.overlay = None;
            }
            return;
        }
        let entries = self.fm.mention_candidates(query, 40);
        if entries.is_empty() {
            if matches!(self.fm.overlay, Some(FmOverlay::PathMentionMenu { .. })) {
                self.fm.overlay = None;
            }
            return;
        }
        self.fm.overlay = Some(FmOverlay::PathMentionMenu {
            target,
            query: query.to_owned(),
            entries,
            selected: 0,
            start_byte: at,
        });
    }

    fn apply_mention(&mut self, target: MentionTarget, start_byte: usize, entry: &str) {
        let field = match target {
            MentionTarget::NewChat => &mut self.fm.new_chat.input,
            MentionTarget::Chat => &mut self.fm.chat_reply_input,
        };
        let value = field.value.clone();
        let at = start_byte.min(value.len());
        if !value.is_char_boundary(at) {
            return;
        }
        let mut new_value = String::with_capacity(value.len() + entry.len() + 2);
        new_value.push_str(&value[..at]);
        new_value.push('@');
        new_value.push_str(entry);
        new_value.push(' ');
        field.set_value(new_value);
    }

    fn forward_text_to_session(
        &mut self,
        project_id: u64,
        session_id: u64,
        text: String,
        cx: &mut Context<Self>,
    ) {
        let info = self.fm.host_project_by_id(project_id).and_then(|project| {
            project
                .sessions
                .iter()
                .find(|session| session.id == session_id)
                .map(|session| {
                    (
                        project.name.clone(),
                        session.title.clone(),
                        session.agent.clone(),
                        session.db_session_id.clone(),
                    )
                })
        });
        let Some((project_name, title, agent, db_session_id)) = info else {
            return;
        };
        if let Some(db_id) = db_session_id {
            self.open_persisted_session(&project_name, &title, &agent, &db_id, cx);
        } else {
            self.fm.open_session_tab(&project_name, &title, &agent);
            self.nav_open_spring.snap_to(0.0);
            self.spawn_git_probe_if_needed(cx);
        }
        self.fm.chat_reply_input.append_text(text.trim());
        self.fm.chat_reply_input.append_text(" ");
        self.fm.chat_reply_focused = true;
        self.fm.new_chat.focused = false;
        self.fm.overlay = None;
        self.fm.toast = Some(ToastNotice {
            message: "已转发文本到目标会话输入框（未自动发送）".to_owned(),
            can_undo: false,
        });
        cx.notify();
    }

    pub(crate) fn focus_profile_field(&mut self, idx: usize) {
        if let Some(FmOverlay::ProfileEditorModal(state)) = &mut self.fm.overlay {
            state.focus = idx.min(3);
        }
    }

    fn refresh_profiles(&mut self) {
        self.fm.profiles = self.core.list_profiles(50).unwrap_or_default();
    }

    fn save_profile_editor(&mut self, cx: &mut Context<Self>) {
        let Some(FmOverlay::ProfileEditorModal(state)) = self.fm.overlay.take() else {
            return;
        };
        let ProfileEditorState {
            profile_id,
            kind,
            name,
            executable,
            model,
            extra_args,
            permission_mode,
            focus,
            error: _,
        } = *state;
        let model_value = {
            let trimmed = model.value.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            }
        };
        let args: Vec<String> = extra_args
            .value
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let result = match &profile_id {
            Some(id) => self.core.update_profile(
                id,
                kind,
                &name.value,
                &executable.value,
                model_value,
                permission_mode,
                args,
            ),
            None => self.core.create_profile(
                kind,
                &name.value,
                &executable.value,
                model_value,
                permission_mode,
                args,
            ),
        };
        match result {
            Ok(_) => {
                self.refresh_profiles();
                self.fm.overlay = None;
                self.fm.toast = Some(ToastNotice {
                    message: "已保存 Agent 模板".to_owned(),
                    can_undo: false,
                });
            }
            Err(err) => {
                self.fm.overlay = Some(FmOverlay::ProfileEditorModal(Box::new(
                    ProfileEditorState {
                        profile_id,
                        kind,
                        name,
                        executable,
                        model,
                        extra_args,
                        permission_mode,
                        focus,
                        error: Some(err.message),
                    },
                )));
            }
        }
        cx.notify();
    }

    pub(crate) fn probe_profile(&mut self, profile_id: ProfileId, cx: &mut Context<Self>) {
        let Some(profile) = self
            .fm
            .profiles
            .iter()
            .find(|profile| profile.id == profile_id)
            .cloned()
        else {
            return;
        };
        if self.fm.probing_profile.as_ref() == Some(&profile_id) {
            return;
        }
        self.fm.probing_profile = Some(profile_id.clone());
        self.fm.toast = Some(ToastNotice {
            message: format!("正在检测 {}…", profile.name),
            can_undo: false,
        });
        self.runtime
            .probe_executable_async(profile_id.as_str(), &profile.executable);
        self.ensure_runtime_poller(cx);
        cx.notify();
    }

    pub(crate) fn delete_profile_persisted(
        &mut self,
        profile_id: ProfileId,
        cx: &mut Context<Self>,
    ) {
        match self.core.delete_profile(&profile_id) {
            Ok(deleted) => {
                self.refresh_profiles();
                self.fm.toast = Some(ToastNotice {
                    message: if deleted {
                        "已删除 Agent 模板".to_owned()
                    } else {
                        "Agent 模板不存在".to_owned()
                    },
                    can_undo: false,
                });
            }
            Err(err) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("删除模板失败：{}", err.message),
                    can_undo: false,
                });
            }
        }
        cx.notify();
    }

    fn request_session_archive(
        &mut self,
        project_id: u64,
        session_id: u64,
        cx: &mut Context<Self>,
    ) {
        let currently_archived = self
            .fm
            .host_project_by_id(project_id)
            .and_then(|p| p.sessions.iter().find(|s| s.id == session_id))
            .is_some_and(|s| s.archived);
        let running = !currently_archived
            && self
                .fm
                .session_db_id_in_project(project_id, session_id)
                .is_some_and(|db_id| self.is_db_session_running(&db_id));
        self.fm.overlay = None;
        self.fm.menu_anchor = None;
        if running {
            self.fm.overlay = Some(FmOverlay::ConfirmSessionAction {
                project_id,
                session_id,
                action: SessionConfirmAction::Archive,
            });
        } else {
            self.apply_session_archive(project_id, session_id);
        }
        cx.notify();
    }

    fn apply_session_archive(&mut self, project_id: u64, session_id: u64) {
        if let Some(db_id) = self.fm.session_db_id_in_project(project_id, session_id) {
            self.stop_live_session_for_db(&db_id, false);
        }
        self.toggle_session_archive_persisted(project_id, session_id);
    }

    fn request_session_delete(&mut self, project_id: u64, session_id: u64, cx: &mut Context<Self>) {
        let running = self
            .fm
            .session_db_id_in_project(project_id, session_id)
            .is_some_and(|db_id| self.is_db_session_running(&db_id));
        self.fm.overlay = None;
        self.fm.menu_anchor = None;
        if running {
            self.fm.overlay = Some(FmOverlay::ConfirmSessionAction {
                project_id,
                session_id,
                action: SessionConfirmAction::Delete,
            });
        } else {
            self.apply_session_delete(project_id, session_id);
        }
        cx.notify();
    }

    fn apply_session_delete(&mut self, project_id: u64, session_id: u64) {
        if let Some(db_id) = self.fm.session_db_id_in_project(project_id, session_id) {
            self.stop_live_session_for_db(&db_id, true);
        }
        self.delete_session_persisted(project_id, session_id);
    }

    pub(crate) fn interrupt_active_chat(&mut self, tab_key: &str, cx: &mut Context<Self>) {
        let session_id = self
            .live_sessions
            .get(tab_key)
            .cloned()
            .or_else(|| self.fm.active_thread_db_session(tab_key));
        if let Some(session_id) = session_id {
            if let Err(err) = self.live_store.interrupt(&mut self.core, &session_id) {
                tracing::warn!(error = %err.message, "persist claude interrupt failed");
            }
            if self.live_sessions.contains_key(tab_key) {
                let _ = self.runtime.send_command(
                    &session_id,
                    AgentCommand::InterruptTurn {
                        session_id: session_id.clone(),
                    },
                );
            }
        }
        if let Some(thread) = self.fm.chat_threads.get_mut(tab_key) {
            thread.is_streaming = false;
            thread.live_phase = crate::fm_state::LivePhase::Idle;
            thread.live_status_hint.clear();
            thread.stream_started_at = None;
            thread.pending_approvals.clear();
        }
        cx.notify();
    }

    fn ensure_runtime_poller(&mut self, cx: &mut Context<Self>) {
        if self.runtime_poll_active {
            return;
        }
        self.runtime_poll_active = true;
        cx.spawn(async move |this, cx| {
            let mut last_tick_notify = std::time::Instant::now();
            loop {
                // 流式生成期 16ms 批刷新（对齐 C10），空闲等待期降频至 120ms
                let (delay_ms, any_streaming) = this
                    .read_with(cx, |shell, _| {
                        let streaming = shell.fm.chat_threads.values().any(|t| t.is_streaming);
                        let terminal_active = shell
                            .fm
                            .right_panel
                            .tabs
                            .iter()
                            .any(|t| t.mode == RightPanelMode::Terminal && t.term_started);
                        let active = streaming || terminal_active;
                        (
                            if streaming {
                                16
                            } else if terminal_active {
                                80
                            } else {
                                180
                            },
                            active,
                        )
                    })
                    .unwrap_or((120, false));
                cx.background_executor()
                    .timer(Duration::from_millis(delay_ms))
                    .await;
                let keep_polling = this
                    .update(cx, |shell, cx| {
                        let events = shell.runtime.drain_events();
                        let had_events = !events.is_empty();
                        let active_key = shell.fm.active_tab().chat_key().to_owned();
                        let mut active_updated = false;
                        let now = std::time::Instant::now();
                        for env in events {
                            if let Some(tab_key) =
                                shell.session_to_tab.get(&env.session_id).cloned()
                            {
                                if tab_key == active_key {
                                    active_updated = true;
                                }
                                let exited = matches!(
                                    env.event,
                                    arcpi_contract::AgentEvent::ProcessExited { .. }
                                );
                                if let Err(err) = shell.live_store.on_agent_event(
                                    &mut shell.core,
                                    &env.session_id,
                                    &env.event,
                                    now,
                                ) {
                                    tracing::warn!(
                                        error = %err.message,
                                        session = %env.session_id,
                                        "persist claude agent event failed"
                                    );
                                }
                                shell.fm.apply_agent_event(&tab_key, &env.event);
                                if tab_key != active_key {
                                    match &env.event {
                                        arcpi_contract::AgentEvent::ApprovalRequested {
                                            summary,
                                            ..
                                        } if shell.fm.settings.notify_on_approval => {
                                            shell.fm.toast = Some(ToastNotice {
                                                message: format!("会话等待审批：{summary}"),
                                                can_undo: false,
                                            });
                                            shell.runtime.show_system_notification(
                                                &SystemNotification {
                                                    title: "ArcPi · 等待审批".to_owned(),
                                                    body: summary.clone(),
                                                    session_key: tab_key.clone(),
                                                },
                                            );
                                        }
                                        arcpi_contract::AgentEvent::TurnCompleted { .. }
                                            if shell.fm.settings.notify_on_complete =>
                                        {
                                            shell.fm.toast = Some(ToastNotice {
                                                message: "后台会话已完成回复".to_owned(),
                                                can_undo: false,
                                            });
                                            shell.runtime.show_system_notification(
                                                &SystemNotification {
                                                    title: "ArcPi · 回复完成".to_owned(),
                                                    body: "后台会话已完成回复".to_owned(),
                                                    session_key: tab_key.clone(),
                                                },
                                            );
                                        }
                                        _ => {}
                                    }
                                }
                                if exited {
                                    shell.live_sessions.remove(&tab_key);
                                    shell.session_to_tab.remove(&env.session_id);
                                }
                            }
                        }
                        if let Err(err) = shell.live_store.flush_due(&mut shell.core, now) {
                            tracing::warn!(
                                error = %err.message,
                                "flush claude assistant draft failed"
                            );
                        }
                        let probe_results = shell.runtime.take_probe_results();
                        let mut probe_updated = false;
                        for (profile_id, result) in probe_results {
                            let target_id = ProfileId::from_raw(profile_id);
                            match result {
                                Ok(version) => match shell
                                    .core
                                    .mark_profile_verified(&target_id, &version)
                                {
                                    Ok(profile) => {
                                        shell.fm.toast = Some(ToastNotice {
                                            message: format!(
                                                "{} 检测通过：{}",
                                                profile.name, version
                                            ),
                                            can_undo: false,
                                        });
                                    }
                                    Err(err) => {
                                        shell.fm.toast = Some(ToastNotice {
                                            message: format!("保存检测结果失败：{}", err.message),
                                            can_undo: false,
                                        });
                                    }
                                },
                                Err(err) => {
                                    shell.fm.toast = Some(ToastNotice {
                                        message: err.message,
                                        can_undo: false,
                                    });
                                }
                            }
                            shell.refresh_profiles();
                            if shell.fm.probing_profile.as_ref() == Some(&target_id) {
                                shell.fm.probing_profile = None;
                            }
                            probe_updated = true;
                        }
                        if probe_updated {
                            cx.notify();
                        }
                        let mut terminal_updated = false;
                        for tab in &mut shell.fm.right_panel.tabs {
                            if tab.mode != RightPanelMode::Terminal || !tab.term_started {
                                continue;
                            }
                            let term_id = format!("right-term-{}", tab.id);
                            let chunk = shell.runtime.terminal_drain(&term_id);
                            if !chunk.is_empty() {
                                tab.term_output.push_str(&normalize_terminal_output(&chunk));
                                if tab.term_output.len() > 200_000 {
                                    let mut cut = tab.term_output.len() - 200_000;
                                    while cut < tab.term_output.len()
                                        && !tab.term_output.is_char_boundary(cut)
                                    {
                                        cut += 1;
                                    }
                                    tab.term_output.drain(..cut);
                                }
                                terminal_updated = true;
                            }
                            let running = shell.runtime.terminal_is_running(&term_id);
                            if tab.term_running != running {
                                tab.term_running = running;
                                terminal_updated = true;
                            }
                            let exit_code = if running {
                                None
                            } else {
                                shell.runtime.terminal_exit_code(&term_id)
                            };
                            if tab.term_exit_code != exit_code {
                                tab.term_exit_code = exit_code;
                                terminal_updated = true;
                            }
                            if !running && !tab.term_running && tab.term_started {
                                tab.term_started = false;
                                terminal_updated = true;
                            }
                        }
                        if terminal_updated {
                            cx.notify();
                        }
                        // 若用户停留在当前流式会话底部附近（160px 内），平滑自动跟随最新输出
                        if active_updated {
                            let max_y = f32::from(shell.chat_scroll.max_offset().y).max(0.0);
                            let cur_y = f32::from(shell.chat_scroll.offset().y);
                            if max_y > 0.0 && (cur_y - (-max_y)).abs() <= 160.0 {
                                shell.chat_scroll_spring.set_target(-max_y);
                            }
                        }
                        let platform_events = shell.runtime.take_platform_events();
                        if !platform_events.is_empty() {
                            shell.handle_platform_events(platform_events, cx);
                        }
                        let tick_due = any_streaming
                            && last_tick_notify.elapsed() >= Duration::from_millis(100);
                        if had_events || tick_due {
                            last_tick_notify = std::time::Instant::now();
                            cx.notify();
                        }
                        // 轮询器常驻以消费托盘/通知点击等平台事件；无活动任务时已降频到 180ms。
                        let _ = (&shell.live_sessions, &shell.fm.probing_profile);
                        true
                    })
                    .unwrap_or(false);
                if !keep_polling {
                    break;
                }
            }
        })
        .detach();
    }

    /// 唤起系统原生文件夹选择弹窗（`此电脑`）；WSL 保留手动输入路径弹窗。
    pub(crate) fn open_project_picker(&mut self, host: HostKind, cx: &mut Context<Self>) {
        if host == HostKind::Wsl {
            self.fm.overlay = Some(FmOverlay::AddProjectModal {
                host,
                input: TextFieldState::new("输入 WSL 路径或项目名，如 /home/dev/app"),
            });
            cx.notify();
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择本地项目文件夹".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let path_str = path.to_string_lossy().into_owned();
            let _ = this.update(cx, |shell, cx| {
                if let Some(pid) = shell.add_project_persisted(HostKind::ThisPc, path_str) {
                    if shell.fm.active_tab().kind == TabKind::NewChat {
                        shell.fm.new_chat.host = HostKind::ThisPc;
                        shell.fm.new_chat.project_id = Some(pid);
                        if !shell.fm.new_chat.focused {
                            shell.fm.new_chat.input.focus_end();
                        }
                        shell.fm.new_chat.focused = true;
                    }
                }
                shell.fm.overlay = None;
                shell.fm.menu_anchor = None;
                cx.notify();
            });
        })
        .detach();
    }

    /// 打开持久化 Claude 会话：必要时从 SQLite 恢复历史消息与工具调用。
    fn open_persisted_session(
        &mut self,
        project_name: &str,
        session_title: &str,
        agent: &str,
        db_session_id: &SessionId,
        cx: &mut Context<Self>,
    ) {
        if let Err(err) = self.fm.open_session_tab_with_core(
            project_name,
            session_title,
            agent,
            db_session_id,
            &self.core,
        ) {
            tracing::warn!(
                error = %err.message,
                session = %db_session_id,
                "restore persisted claude session failed"
            );
        }
        self.nav_open_spring.snap_to(0.0);
        self.spawn_git_probe_if_needed(cx);
        cx.notify();
    }

    pub(crate) fn refresh_active_git_panel(&mut self, cx: &mut Context<Self>) {
        let key = self.fm.active_tab().chat_key().to_owned();
        if let Some(thread) = self.fm.chat_threads.get_mut(&key) {
            thread.git_probed = false;
        }
        self.spawn_git_probe_if_needed(cx);
        self.fm.toast = Some(ToastNotice {
            message: "正在刷新 Git 状态…".to_owned(),
            can_undo: false,
        });
        cx.notify();
    }

    pub(crate) fn open_external_url(&mut self, url: &str, cx: &mut Context<Self>) {
        if !self.fm.settings.browser_open_external {
            self.fm.toast = Some(ToastNotice {
                message: "已在设置中关闭外部链接打开".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        }
        match self.runtime.open_external_url(url) {
            Ok(()) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("已在系统浏览器打开：{url}"),
                    can_undo: false,
                });
            }
            Err(err) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("打开链接失败：{}", err.message),
                    can_undo: false,
                });
            }
        }
        cx.notify();
    }

    /// 异步探测当前会话关联项目的本地 Git 状态，彻底消除主线程 spawn `git.exe` 导致的打开会话卡顿。
    pub(crate) fn spawn_git_probe_if_needed(&mut self, cx: &mut Context<Self>) {
        let Some((thread_key, dir_str)) = self.fm.pending_git_probe_for_active() else {
            return;
        };
        if let Some(t) = self.fm.chat_threads.get_mut(&thread_key) {
            // 先标记已发起探测，避免连续点击或渲染重复触发
            t.git_probed = true;
        }
        let dir_for_worker = dir_str.clone();
        cx.spawn(async move |this, cx| {
            let info =
                cx.background_executor()
                    .spawn(async move {
                        arcpi_core::detect_git_repo(std::path::Path::new(&dir_for_worker))
                    })
                    .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(t) = this.fm.chat_threads.get_mut(&thread_key) {
                    t.apply_git_info(&dir_str, info);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// 异步切换或新建真实本地 Git 分支，避免阻塞 UI 渲染线程。
    pub(crate) fn spawn_git_checkout(
        &mut self,
        thread_key: String,
        raw_name: String,
        create: bool,
        cx: &mut Context<Self>,
    ) {
        let repo_path = self
            .fm
            .chat_threads
            .get(&thread_key)
            .and_then(|t| t.git_repo_path.clone());
        let Some(dir_str) = repo_path else {
            self.fm
                .set_chat_git_branch(&thread_key, raw_name.trim().to_owned());
            cx.notify();
            return;
        };
        let dir_for_worker = dir_str.clone();
        let name_for_worker = raw_name.clone();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let dir = std::path::Path::new(&dir_for_worker);
                    let res = arcpi_core::checkout_or_create_branch(dir, &name_for_worker, create);
                    let info = res
                        .is_ok()
                        .then(|| arcpi_core::detect_git_repo(dir))
                        .flatten();
                    (res, info)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match outcome {
                    (Ok(()), info) => {
                        if let Some(t) = this.fm.chat_threads.get_mut(&thread_key) {
                            t.apply_git_info(&dir_str, info);
                            t.git_search.clear();
                            t.git_search_focused = false;
                        }
                        let action = if create {
                            "已创建并切换分支"
                        } else {
                            "已切换分支"
                        };
                        this.fm.toast = Some(crate::fm_state::ToastNotice {
                            message: format!("{action}「{}」", raw_name.trim()),
                            can_undo: false,
                        });
                    }
                    (Err(err), _) => {
                        this.fm.toast = Some(crate::fm_state::ToastNotice {
                            message: err.message,
                            can_undo: false,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_sort(&mut self, field: SortField, cx: &mut Context<Self>) {
        let path = self.fm.current_path();
        let prefs = self.fm.prefs_mut(&path);
        if prefs.sort_field == field {
            prefs.sort_dir = match prefs.sort_dir {
                SortDir::Asc => SortDir::Desc,
                SortDir::Desc => SortDir::Asc,
            };
        } else {
            prefs.sort_field = field;
            prefs.sort_dir = SortDir::Asc;
        }
        cx.notify();
    }

    fn set_view(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        let path = self.fm.current_path();
        self.fm.prefs_mut(&path).view = mode;
        cx.notify();
    }

    fn toggle_aux_panel(&mut self, target: AuxiliaryPanel, cx: &mut Context<Self>) {
        self.fm.aux_panel = if self.fm.aux_panel == target {
            AuxiliaryPanel::None
        } else {
            target
        };
        cx.notify();
    }

    fn open_entry(&mut self, entry: MockEntry, cx: &mut Context<Self>) {
        if entry.is_dir {
            self.fm.navigate_current(entry.full_path());
        } else {
            let preview = if entry.is_dir {
                None
            } else {
                crate::fm_state::read_text_preview(&entry.full_path(), 64 * 1024)
            };
            self.fm.overlay = Some(FmOverlay::QuickPreview { entry, preview });
        }
        cx.notify();
    }

    pub(crate) fn backup_database_now(&mut self, cx: &mut Context<Self>) {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join("ArcPi").join("backups");
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let dest = dir.join(format!("arcpi-backup-{stamp}.db"));
        match self.core.backup_database(&dest) {
            Ok(()) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("已备份数据库：{}", dest.display()),
                    can_undo: false,
                });
            }
            Err(err) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("数据库备份失败：{}", err.message),
                    can_undo: false,
                });
            }
        }
        cx.notify();
    }

    pub(crate) fn check_database_integrity_now(&mut self, cx: &mut Context<Self>) {
        match self.core.integrity_check() {
            Ok(result) => {
                let _ = self.core.checkpoint_wal();
                self.fm.toast = Some(ToastNotice {
                    message: if result == "ok" {
                        "数据库完整性检查通过（ok），已完成 WAL checkpoint".to_owned()
                    } else {
                        format!("数据库完整性检查异常：{result}")
                    },
                    can_undo: false,
                });
            }
            Err(err) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("数据库完整性检查失败：{}", err.message),
                    can_undo: false,
                });
            }
        }
        cx.notify();
    }

    pub(crate) fn refresh_active_file_workspace(&mut self, cx: &mut Context<Self>) {
        let path = self.fm.current_path();
        self.fm.invalidate_dir_cache(Some(&path));
        self.fm.toast = Some(ToastNotice {
            message: "已刷新当前目录".to_owned(),
            can_undo: false,
        });
        cx.notify();
    }

    pub(crate) fn copy_path_to_clipboard(&mut self, path: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
        self.fm.toast = Some(ToastNotice {
            message: format!("已复制路径：{path}"),
            can_undo: false,
        });
        cx.notify();
    }

    pub(crate) fn open_path_in_right_files(&mut self, path: String, cx: &mut Context<Self>) {
        let path_buf = PathBuf::from(&path);
        let dir = if path_buf.is_dir() {
            path
        } else {
            path_buf
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or(path)
        };
        self.fm.set_right_panel_mode(RightPanelMode::Files);
        self.fm.refresh_right_panel_files(Some(dir.clone()));
        self.fm.toast = Some(ToastNotice {
            message: format!("已在右侧文件面板打开：{dir}"),
            can_undo: false,
        });
        cx.notify();
    }

    pub(crate) fn open_path_in_right_terminal(&mut self, dir: String, cx: &mut Context<Self>) {
        self.fm.set_right_panel_mode(RightPanelMode::Terminal);
        let target = if PathBuf::from(&dir).is_dir() {
            dir
        } else {
            PathBuf::from(&dir)
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or(dir)
        };
        let tab_id = self.fm.right_panel.active_tab().map(|tab| tab.id);
        if let Some(id) = tab_id {
            let started = self
                .fm
                .right_panel
                .tabs
                .iter()
                .find(|tab| tab.id == id)
                .is_some_and(|tab| tab.term_started);
            if started {
                self.stop_right_terminal_tab(id);
            }
            if let Some(tab) = self.fm.right_panel.tabs.iter_mut().find(|tab| tab.id == id) {
                tab.term_cwd = Some(target.clone());
                tab.term_exit_code = None;
                tab.term_output
                    .push_str(&format!("[工作目录已切换到 {target}]\n"));
            }
        }
        self.fm.right_terminal_focused = true;
        self.fm.toast = Some(ToastNotice {
            message: format!("右侧终端工作目录：{target}"),
            can_undo: false,
        });
        cx.notify();
    }

    fn open_palette(&mut self, command_mode: bool, cx: &mut Context<Self>) {
        let mut input = TextFieldState::new(if command_mode {
            "输入命令…"
        } else {
            "前往位置，或输入 > 搜索命令…"
        });
        if command_mode {
            input.set_value(">");
        }
        self.fm.search_focused = false;
        self.fm.overlay = Some(FmOverlay::CommandPalette { input, selected: 0 });
        cx.notify();
    }

    fn run_palette_target(&mut self, target: PaletteTarget, cx: &mut Context<Self>) {
        self.fm.overlay = None;
        match target {
            PaletteTarget::Navigate(path) => self.fm.navigate_current(path),
            PaletteTarget::Command("new_folder") => self.fm.create_folder(None),
            PaletteTarget::Command("toggle_dual") => {
                self.fm.dual_pane_enabled = !self.fm.dual_pane_enabled;
                if !self.fm.dual_pane_enabled {
                    self.fm.focused_secondary = false;
                }
            }
            PaletteTarget::Command("toggle_preview") => {
                self.toggle_aux_panel(AuxiliaryPanel::Preview, cx);
                return;
            }
            PaletteTarget::Command("toggle_ops") => {
                self.toggle_aux_panel(AuxiliaryPanel::Operations, cx);
                return;
            }
            PaletteTarget::Command("toggle_hidden") => {
                self.fm.show_hidden = !self.fm.show_hidden;
            }
            PaletteTarget::Command("toggle_sidebar") => {
                self.fm.sidebar_collapsed = !self.fm.sidebar_collapsed;
            }
            PaletteTarget::Command("open_settings") => {
                self.fm.open_settings_page();
            }
            PaletteTarget::Command("open_terminal") => {
                self.fm.set_right_panel_mode(RightPanelMode::Terminal);
                self.fm.right_terminal_focused = true;
                self.fm.overlay = None;
                cx.notify();
                return;
            }
            PaletteTarget::Command("show_shortcuts") => {
                self.fm.overlay = Some(FmOverlay::ShortcutsHelp);
                cx.notify();
                return;
            }
            PaletteTarget::Command("toggle_reduce_motion") => {
                self.fm.settings.reduce_motion = !self.fm.settings.reduce_motion;
                crate::motion::set_reduce_motion(self.fm.settings.reduce_motion);
                self.fm.toast = Some(ToastNotice {
                    message: if self.fm.settings.reduce_motion {
                        "已开启减少动画".to_owned()
                    } else {
                        "已关闭减少动画".to_owned()
                    },
                    can_undo: false,
                });
            }
            PaletteTarget::Command("theme_dark") => {
                self.set_arke_theme(ArkeTheme::Dark, cx);
                return;
            }
            PaletteTarget::Command("theme_gray") => {
                self.set_arke_theme(ArkeTheme::Gray, cx);
                return;
            }
            PaletteTarget::Command("theme_light") => {
                self.set_arke_theme(ArkeTheme::Light, cx);
                return;
            }
            PaletteTarget::Command(_) => {}
            PaletteTarget::OpenSession {
                project_id,
                session_id,
            } => {
                let info = self.fm.host_project_by_id(project_id).and_then(|project| {
                    project
                        .sessions
                        .iter()
                        .find(|session| session.id == session_id)
                        .map(|session| {
                            (
                                project.name.clone(),
                                session.title.clone(),
                                session.agent.clone(),
                                session.db_session_id.clone(),
                            )
                        })
                });
                if let Some((project_name, title, agent, db_session_id)) = info {
                    if let Some(db_id) = db_session_id {
                        self.open_persisted_session(&project_name, &title, &agent, &db_id, cx);
                    } else {
                        self.fm.open_session_tab(&project_name, &title, &agent);
                        self.spawn_git_probe_if_needed(cx);
                    }
                }
            }
            PaletteTarget::NewChatInProject { project_id } => {
                self.fm.open_new_chat_tab(Some(project_id));
                self.nav_open_spring.snap_to(0.0);
            }
        }
        cx.notify();
    }

    fn jump_to_first_pending_approval(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self
            .fm
            .chat_threads
            .iter()
            .find(|(_, thread)| !thread.pending_approvals.is_empty())
            .map(|(key, _)| key.clone())
        else {
            return;
        };
        if !self.open_chat_key(&key, cx) {
            self.fm.toast = Some(ToastNotice {
                message: "存在等待审批的会话，请从侧栏打开".to_owned(),
                can_undo: false,
            });
            cx.notify();
        }
    }

    fn drop_session_into_split(&mut self, dragged: DraggedSession, cx: &mut Context<Self>) {
        let key = dragged
            .db_session_id
            .as_ref()
            .map(|id| id.as_str().to_owned())
            .unwrap_or_else(|| {
                FmState::session_chat_key(&dragged.project_name, &dragged.title, None)
            });
        let before_active = self.fm.active_tab().id;
        if let Some(db_id) = dragged.db_session_id.clone() {
            self.open_persisted_session(
                &dragged.project_name,
                &dragged.title,
                &dragged.agent,
                &db_id,
                cx,
            );
        } else {
            self.fm
                .open_session_tab(&dragged.project_name, &dragged.title, &dragged.agent);
            self.fm.chat_threads.entry(key.clone()).or_insert_with(|| {
                let mut thread = crate::fm_state::ChatThread::sample_for("开始实现吧");
                thread.set_agent_label(&dragged.agent);
                thread.sync_nav_items();
                thread
            });
        }
        let new_tab_id = self
            .fm
            .tabs
            .iter()
            .find(|tab| tab.chat_key() == key || tab.path == key)
            .map(|tab| tab.id);
        if let Some(new_id) = new_tab_id {
            if self.fm.is_split_active() {
                self.fm.add_pane_tab(new_id);
            } else if before_active != new_id {
                self.fm.start_split_with(before_active, new_id);
            }
            if let Some(thread) = self.fm.chat_threads.get_mut(&key) {
                thread.sync_nav_items();
            }
            self.fm.toast = Some(ToastNotice {
                message: "已将会话拖入分屏".to_owned(),
                can_undo: false,
            });
        }
        cx.notify();
    }

    fn focus_split_slot(&mut self, slot: usize, cx: &mut Context<Self>) {
        if self.fm.focus_pane_slot(slot) {
            self.fm.chat_reply_focused = self.fm.active_tab().agent.is_some();
            cx.notify();
        }
    }

    fn handle_text_key(
        field: &mut TextFieldState,
        key: &str,
        shift: bool,
        ctrl: bool,
        alt: bool,
        window: &Window,
        cx: &Context<Self>,
    ) {
        // Windows 经典键位
        if ctrl && !alt && key == "insert" {
            if let Some(text) = field.selected_text() {
                cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
            }
            return;
        }
        if shift && !ctrl && !alt && key == "insert" {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                field.replace_text_in_range(None, &text);
            }
            return;
        }
        if shift && !ctrl && !alt && key == "delete" {
            if let Some(text) = field.cut_selection() {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            return;
        }
        if ctrl && !alt {
            match key {
                "c" => {
                    if let Some(text) = field.selected_text() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
                    }
                    return;
                }
                "x" => {
                    if let Some(text) = field.cut_selection() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                    return;
                }
                "v" => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        field.replace_text_in_range(None, &text);
                    }
                    return;
                }
                _ => {}
            }
        }
        if field.handle_layout_key(window, key, shift, alt) {
            return;
        }
        if field.handle_edit_key(key, shift, ctrl, alt) {
            return;
        }
        field.apply_ime_keystroke(key, ctrl, alt);
    }

    fn active_text_field(&self) -> Option<&TextFieldState> {
        match &self.fm.overlay {
            Some(FmOverlay::CommandPalette { input, .. })
            | Some(FmOverlay::AddProjectModal { input, .. })
            | Some(FmOverlay::RenameProjectModal { input, .. })
            | Some(FmOverlay::RenameSessionModal { input, .. })
            | Some(FmOverlay::NewFolderModal { input }) => return Some(input),
            Some(FmOverlay::ProfileEditorModal(state)) => {
                return Some(match state.focus {
                    0 => &state.name,
                    1 => &state.executable,
                    2 => &state.model,
                    _ => &state.extra_args,
                })
            }
            Some(FmOverlay::NewChatProjectMenu) if self.fm.new_chat.project_search_focused => {
                return Some(&self.fm.new_chat.project_search);
            }
            Some(FmOverlay::ChatGitMenu) => {
                let key_path = self.fm.active_tab().chat_key();
                if let Some(t) = self.fm.chat_threads.get(key_path) {
                    if t.git_search_focused {
                        return Some(&t.git_search);
                    }
                }
            }
            _ => {}
        }
        if self.fm.active_tab().kind == TabKind::Workspace
            && self.fm.active_tab().agent.is_some()
            && self.fm.chat_reply_focused
        {
            return Some(&self.fm.chat_reply_input);
        }
        if self.fm.active_tab().kind == TabKind::NewChat
            && self.fm.new_chat.focused
            && self.fm.new_chat.project_id.is_some()
        {
            return Some(&self.fm.new_chat.input);
        }
        if self.fm.settings_open && self.fm.settings.search_focused {
            return Some(&self.fm.settings.search);
        }
        if self.fm.search_focused {
            return Some(&self.fm.search_query);
        }
        if self.fm.path_input_focused {
            return Some(&self.fm.path_input);
        }
        if self.fm.right_panel.open && self.fm.right_panel.active_mode() == RightPanelMode::Files {
            if let Some(tab) = self.fm.right_panel.active_tab() {
                if tab.file_search_focused {
                    return Some(&tab.file_search);
                }
            }
        }
        if self.fm.right_panel.open && self.fm.right_panel.active_mode() == RightPanelMode::Terminal
        {
            if let Some(tab) = self.fm.right_panel.active_tab() {
                if tab.term_search_focused {
                    return Some(&tab.term_search);
                }
            }
        }
        if self.fm.right_terminal_focused
            && self.fm.right_panel.open
            && self.fm.right_panel.active_mode() == RightPanelMode::Terminal
        {
            if let Some(tab) = self.fm.right_panel.active_tab() {
                return Some(&tab.term_input);
            }
        }
        None
    }

    pub(crate) fn active_text_field_mut(&mut self) -> Option<&mut TextFieldState> {
        let has_modal_input = matches!(
            self.fm.overlay,
            Some(
                FmOverlay::CommandPalette { .. }
                    | FmOverlay::AddProjectModal { .. }
                    | FmOverlay::RenameProjectModal { .. }
                    | FmOverlay::RenameSessionModal { .. }
                    | FmOverlay::NewFolderModal { .. }
                    | FmOverlay::ProfileEditorModal(_)
            )
        );
        if has_modal_input {
            return match &mut self.fm.overlay {
                Some(FmOverlay::CommandPalette { input, .. })
                | Some(FmOverlay::AddProjectModal { input, .. })
                | Some(FmOverlay::RenameProjectModal { input, .. })
                | Some(FmOverlay::RenameSessionModal { input, .. })
                | Some(FmOverlay::NewFolderModal { input }) => Some(input),
                Some(FmOverlay::ProfileEditorModal(state)) => Some(match state.focus {
                    0 => &mut state.name,
                    1 => &mut state.executable,
                    2 => &mut state.model,
                    _ => &mut state.extra_args,
                }),
                _ => None,
            };
        }
        if matches!(self.fm.overlay, Some(FmOverlay::NewChatProjectMenu))
            && self.fm.new_chat.project_search_focused
        {
            return Some(&mut self.fm.new_chat.project_search);
        }
        if matches!(self.fm.overlay, Some(FmOverlay::ChatGitMenu)) {
            let key_path = self.fm.active_tab().chat_key().to_owned();
            if self
                .fm
                .chat_threads
                .get(&key_path)
                .is_some_and(|t| t.git_search_focused)
            {
                return self
                    .fm
                    .chat_threads
                    .get_mut(&key_path)
                    .map(|t| &mut t.git_search);
            }
        }
        if self.fm.active_tab().kind == TabKind::Workspace
            && self.fm.active_tab().agent.is_some()
            && self.fm.chat_reply_focused
        {
            return Some(&mut self.fm.chat_reply_input);
        }
        if self.fm.active_tab().kind == TabKind::NewChat
            && self.fm.new_chat.focused
            && self.fm.new_chat.project_id.is_some()
        {
            return Some(&mut self.fm.new_chat.input);
        }
        if self.fm.settings_open && self.fm.settings.search_focused {
            return Some(&mut self.fm.settings.search);
        }
        if self.fm.search_focused {
            return Some(&mut self.fm.search_query);
        }
        if self.fm.path_input_focused {
            return Some(&mut self.fm.path_input);
        }
        let files_panel =
            self.fm.right_panel.open && self.fm.right_panel.active_mode() == RightPanelMode::Files;
        let file_search_focused = files_panel
            && self
                .fm
                .right_panel
                .active_tab()
                .is_some_and(|tab| tab.file_search_focused);
        if file_search_focused {
            return self
                .fm
                .right_panel
                .active_tab_mut()
                .map(|tab| &mut tab.file_search);
        }
        let terminal_panel = self.fm.right_panel.open
            && self.fm.right_panel.active_mode() == RightPanelMode::Terminal;
        let terminal_search_focused = terminal_panel
            && self
                .fm
                .right_panel
                .active_tab()
                .is_some_and(|tab| tab.term_search_focused);
        if terminal_search_focused {
            return self
                .fm
                .right_panel
                .active_tab_mut()
                .map(|tab| &mut tab.term_search);
        }
        if terminal_panel && self.fm.right_terminal_focused {
            return self
                .fm
                .right_panel
                .active_tab_mut()
                .map(|tab| &mut tab.term_input);
        }
        None
    }

    fn active_ime_bounds(&self) -> Bounds<Pixels> {
        if let Some([x, y, w, h]) = self.active_text_field().and_then(|f| f.ime_bounds()) {
            return Bounds::new(point(px(x), px(y)), size(px(w.max(1.5)), px(h.max(16.0))));
        }
        if let Some([l, t, r, _b]) = self.composer_probes.tray.get() {
            if self.fm.active_tab().kind == TabKind::NewChat
                || (self.fm.active_tab().kind == TabKind::Workspace
                    && self.fm.active_tab().agent.is_some())
            {
                return Bounds::new(
                    point(px(l + 18.0), px(t + 16.0)),
                    size(px((r - l - 36.0).max(120.0)), px(24.0)),
                );
            }
        }
        Bounds::new(point(px(320.0), px(520.0)), size(px(260.0), px(24.0)))
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let shift = ev.keystroke.modifiers.shift;
        let ctrl = ev.keystroke.modifiers.control;
        let alt = ev.keystroke.modifiers.alt;

        if matches!(self.fm.overlay, Some(FmOverlay::PathMentionMenu { .. })) {
            if let Some(FmOverlay::PathMentionMenu {
                target,
                query,
                entries,
                selected,
                start_byte,
            }) = self.fm.overlay.take()
            {
                match key {
                    "down" => {
                        let next = (selected + 1).min(entries.len().saturating_sub(1));
                        self.fm.overlay = Some(FmOverlay::PathMentionMenu {
                            target,
                            query,
                            entries,
                            selected: next,
                            start_byte,
                        });
                        cx.notify();
                        return;
                    }
                    "up" => {
                        let next = selected.saturating_sub(1);
                        self.fm.overlay = Some(FmOverlay::PathMentionMenu {
                            target,
                            query,
                            entries,
                            selected: next,
                            start_byte,
                        });
                        cx.notify();
                        return;
                    }
                    "enter" | "tab" => {
                        if let Some(entry) = entries.get(selected).cloned() {
                            self.apply_mention(target, start_byte, &entry);
                        }
                        cx.notify();
                        return;
                    }
                    "escape" => {
                        cx.notify();
                        return;
                    }
                    _ => {}
                }
            }
        }

        if matches!(self.fm.overlay, Some(FmOverlay::CommandPalette { .. })) {
            if let Some(FmOverlay::CommandPalette {
                mut input,
                mut selected,
            }) = self.fm.overlay.take()
            {
                let candidates = self.fm.palette_candidates(&input.value);
                match key {
                    "down" => {
                        if !candidates.is_empty() {
                            selected = (selected + 1).min(candidates.len() - 1);
                        }
                        self.fm.overlay = Some(FmOverlay::CommandPalette { input, selected });
                        cx.notify();
                    }
                    "up" => {
                        selected = selected.saturating_sub(1);
                        self.fm.overlay = Some(FmOverlay::CommandPalette { input, selected });
                        cx.notify();
                    }
                    "enter" => {
                        if let Some(item) = candidates.get(selected) {
                            self.run_palette_target(item.target.clone(), cx);
                        } else {
                            cx.notify();
                        }
                    }
                    _ => {
                        Self::handle_text_key(&mut input, key, shift, ctrl, alt, window, cx);
                        self.fm.overlay = Some(FmOverlay::CommandPalette { input, selected: 0 });
                        cx.notify();
                    }
                }
                return;
            }
        }

        if matches!(self.fm.overlay, Some(FmOverlay::AddProjectModal { .. })) {
            if let Some(FmOverlay::AddProjectModal { host, mut input }) = self.fm.overlay.take() {
                if key == "enter" {
                    self.add_project_persisted(host, input.value);
                    cx.notify();
                    return;
                }
                Self::handle_text_key(&mut input, key, shift, ctrl, alt, window, cx);
                self.fm.overlay = Some(FmOverlay::AddProjectModal { host, input });
                cx.notify();
                return;
            }
        }

        if matches!(self.fm.overlay, Some(FmOverlay::RenameProjectModal { .. })) {
            if let Some(FmOverlay::RenameProjectModal {
                project_id,
                mut input,
            }) = self.fm.overlay.take()
            {
                if key == "enter" {
                    self.rename_project_persisted(project_id, input.value);
                    cx.notify();
                    return;
                }
                Self::handle_text_key(&mut input, key, shift, ctrl, alt, window, cx);
                self.fm.overlay = Some(FmOverlay::RenameProjectModal { project_id, input });
                cx.notify();
                return;
            }
        }

        if matches!(self.fm.overlay, Some(FmOverlay::RenameSessionModal { .. })) {
            if let Some(FmOverlay::RenameSessionModal {
                project_id,
                session_id,
                mut input,
            }) = self.fm.overlay.take()
            {
                if key == "enter" {
                    self.rename_session_persisted(project_id, session_id, input.value);
                    cx.notify();
                    return;
                }
                Self::handle_text_key(&mut input, key, shift, ctrl, alt, window, cx);
                self.fm.overlay = Some(FmOverlay::RenameSessionModal {
                    project_id,
                    session_id,
                    input,
                });
                cx.notify();
                return;
            }
        }

        if matches!(self.fm.overlay, Some(FmOverlay::ProfileEditorModal(_))) {
            if let Some(FmOverlay::ProfileEditorModal(mut state)) = self.fm.overlay.take() {
                if key == "escape" {
                    self.fm.overlay = None;
                    cx.notify();
                    return;
                }
                if key == "enter" {
                    state.error = None;
                    self.fm.overlay = Some(FmOverlay::ProfileEditorModal(state));
                    self.save_profile_editor(cx);
                    return;
                }
                if key == "tab" {
                    state.focus = if shift {
                        (state.focus + 3) % 4
                    } else {
                        (state.focus + 1) % 4
                    };
                } else {
                    let field = match state.focus {
                        0 => &mut state.name,
                        1 => &mut state.executable,
                        2 => &mut state.model,
                        _ => &mut state.extra_args,
                    };
                    Self::handle_text_key(field, key, shift, ctrl, alt, window, cx);
                    state.error = None;
                }
                self.fm.overlay = Some(FmOverlay::ProfileEditorModal(state));
                cx.notify();
                return;
            }
        }

        if matches!(self.fm.overlay, Some(FmOverlay::NewFolderModal { .. })) {
            if let Some(FmOverlay::NewFolderModal { mut input }) = self.fm.overlay.take() {
                if key == "enter" {
                    let name = input.value;
                    self.fm.create_folder(Some(name));
                    cx.notify();
                    return;
                }
                Self::handle_text_key(&mut input, key, shift, ctrl, alt, window, cx);
                self.fm.overlay = Some(FmOverlay::NewFolderModal { input });
                cx.notify();
                return;
            }
        }

        if matches!(self.fm.overlay, Some(FmOverlay::ChatGitMenu)) {
            let key_path = self.fm.active_tab().chat_key().to_owned();
            if self
                .fm
                .chat_threads
                .get(&key_path)
                .is_some_and(|t| t.git_search_focused)
            {
                if let Some(t) = self.fm.chat_threads.get_mut(&key_path) {
                    Self::handle_text_key(&mut t.git_search, key, shift, ctrl, alt, window, cx);
                    cx.notify();
                    return;
                }
            }
        }

        if matches!(self.fm.overlay, Some(FmOverlay::NewChatProjectMenu))
            && self.fm.new_chat.project_search_focused
        {
            Self::handle_text_key(
                &mut self.fm.new_chat.project_search,
                key,
                shift,
                ctrl,
                alt,
                window,
                cx,
            );
            cx.notify();
            return;
        }

        if self.fm.active_tab().kind == TabKind::Workspace
            && self.fm.active_tab().agent.is_some()
            && self.fm.chat_reply_focused
        {
            if key == "tab" && ev.keystroke.modifiers.shift {
                self.fm.new_chat.approval = self.fm.new_chat.approval.next_safe();
                cx.notify();
                return;
            }
            if key == "enter" && !ev.keystroke.modifiers.alt {
                let broadcast = ctrl && self.fm.is_split_active();
                if broadcast
                    || enter_sends_message(self.fm.settings.enter_to_send, shift, ctrl, alt)
                {
                    self.submit_active_chat_reply_with_broadcast(broadcast, cx);
                } else {
                    self.fm.chat_reply_input.insert_newline();
                }
            } else {
                Self::handle_text_key(
                    &mut self.fm.chat_reply_input,
                    key,
                    shift,
                    ctrl,
                    alt,
                    window,
                    cx,
                );
                self.update_mention_overlay(MentionTarget::Chat);
            }
            cx.notify();
            return;
        }

        if self.fm.active_tab().kind == TabKind::NewChat && self.fm.new_chat.focused {
            if self.fm.new_chat.project_id.is_none() {
                self.fm.new_chat.focused = false;
                self.fm.toast = Some(ToastNotice {
                    message: "请先选择项目后再输入".to_owned(),
                    can_undo: false,
                });
                cx.notify();
                return;
            }
            if key == "tab" && ev.keystroke.modifiers.shift {
                self.fm.new_chat.approval = self.fm.new_chat.approval.next_safe();
                cx.notify();
                return;
            }
            if key == "enter" && !ev.keystroke.modifiers.alt {
                if enter_sends_message(self.fm.settings.enter_to_send, shift, ctrl, alt) {
                    self.submit_new_chat_and_dispatch(cx);
                } else {
                    self.fm.new_chat.input.insert_newline();
                }
            } else {
                Self::handle_text_key(
                    &mut self.fm.new_chat.input,
                    key,
                    shift,
                    ctrl,
                    alt,
                    window,
                    cx,
                );
                self.update_mention_overlay(MentionTarget::NewChat);
            }
            cx.notify();
            return;
        }

        if self.fm.settings_open && self.fm.settings.search_focused {
            if key == "enter" {
                self.fm.settings.search_focused = false;
            } else {
                Self::handle_text_key(
                    &mut self.fm.settings.search,
                    key,
                    shift,
                    ctrl,
                    alt,
                    window,
                    cx,
                );
            }
            cx.notify();
            return;
        }

        if self.fm.search_focused {
            if key == "enter" {
                self.fm.search_focused = false;
            } else {
                Self::handle_text_key(&mut self.fm.search_query, key, shift, ctrl, alt, window, cx);
            }
            cx.notify();
            return;
        }

        if self.fm.path_input_focused {
            if key == "escape" {
                self.fm.path_input_focused = false;
            } else if key == "enter" {
                let target = self.fm.path_input.value.trim().to_owned();
                self.fm.path_input_focused = false;
                if !target.is_empty() {
                    let virtual_place =
                        matches!(target.as_str(), "主页" | "此电脑" | "WSL" | "bot")
                            || target.contains('/');
                    if virtual_place || PathBuf::from(&target).is_dir() {
                        self.fm.navigate_current(target.clone());
                        self.fm.toast = Some(ToastNotice {
                            message: format!("已前往：{target}"),
                            can_undo: false,
                        });
                    } else {
                        self.fm.toast = Some(ToastNotice {
                            message: format!("目录不存在：{target}"),
                            can_undo: false,
                        });
                    }
                }
            } else {
                Self::handle_text_key(&mut self.fm.path_input, key, shift, ctrl, alt, window, cx);
            }
            cx.notify();
            return;
        }

        if self.fm.right_panel.open
            && self.fm.right_panel.active_mode() == RightPanelMode::Files
            && self
                .fm
                .right_panel
                .active_tab()
                .is_some_and(|tab| tab.file_search_focused)
        {
            if key == "escape" {
                if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                    tab.file_search_focused = false;
                    tab.file_search.clear();
                }
            } else if key == "enter" {
                if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                    tab.file_search_focused = false;
                }
            } else if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                Self::handle_text_key(&mut tab.file_search, key, shift, ctrl, alt, window, cx);
            }
            cx.notify();
            return;
        }

        // 文件工作区：Enter 打开当前选中项（目录进入，文件快速预览）。
        if key == "enter"
            && self.fm.overlay.is_none()
            && self.fm.active_tab().kind == TabKind::Workspace
            && self.fm.active_tab().agent.is_none()
            && !self.fm.settings_open
        {
            if let Some(entry) = self.fm.selected_entry() {
                self.open_entry(entry, cx);
                cx.notify();
                return;
            }
        }

        if self.fm.right_panel.open
            && self.fm.right_panel.active_mode() == RightPanelMode::Terminal
            && self
                .fm
                .right_panel
                .active_tab()
                .is_some_and(|tab| tab.term_search_focused)
        {
            if key == "escape" {
                if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                    tab.term_search_focused = false;
                    tab.term_search_open = false;
                    tab.term_search.clear();
                }
            } else if key == "enter" {
                if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                    tab.term_search_focused = false;
                }
            } else if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                Self::handle_text_key(&mut tab.term_search, key, shift, ctrl, alt, window, cx);
            }
            cx.notify();
            return;
        }

        if self.fm.right_terminal_focused
            && self.fm.right_panel.open
            && self.fm.right_panel.active_mode() == RightPanelMode::Terminal
        {
            if key == "enter" {
                self.run_right_terminal_command(cx);
            } else if (key == "up" || key == "down") && !shift && !ctrl && !alt {
                if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                    let len = tab.term_history.len();
                    if len > 0 {
                        let next = match key {
                            "up" => match tab.term_history_idx {
                                None => len - 1,
                                Some(idx) => idx.saturating_sub(1),
                            },
                            _ => match tab.term_history_idx {
                                None => len,
                                Some(idx) => (idx + 1).min(len),
                            },
                        };
                        if next >= len {
                            tab.term_history_idx = None;
                            tab.term_input.clear();
                        } else {
                            tab.term_history_idx = Some(next);
                            tab.term_input.set_value(tab.term_history[next].clone());
                        }
                    }
                    cx.notify();
                }
            } else if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                Self::handle_text_key(&mut tab.term_input, key, shift, ctrl, alt, window, cx);
                cx.notify();
            }
        }
    }

    fn text_menu_action(&mut self, action: TextMenuAction, cx: &mut Context<Self>) {
        if let Some(field) = self.active_text_field_mut() {
            match action {
                TextMenuAction::Cut => {
                    if let Some(text) = field.cut_selection() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                }
                TextMenuAction::Copy => {
                    if let Some(text) = field.selected_text() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
                    }
                }
                TextMenuAction::Paste => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        field.replace_text_in_range(None, &text);
                    }
                }
                TextMenuAction::SelectAll => field.select_all(),
            }
        }
        self.text_menu = None;
        cx.notify();
    }

    fn render_text_menu(
        &self,
        window: &Window,
        palette: &FmPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some((mx, my)) = self.text_menu else {
            return div().into_any_element();
        };
        let has_selection = self
            .active_text_field()
            .is_some_and(|field| field.selected_text().is_some());
        let vp = window.viewport_size();
        let x = mx.clamp(8.0, (f32::from(vp.width) - 144.0).max(8.0));
        let y = my.clamp(8.0, (f32::from(vp.height) - 148.0).max(8.0));
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .child(
                menu_surface(136.0, palette)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        menu_row("tm-cut", "剪切", None, false, None, palette)
                            .when(!has_selection, |el| el.opacity(0.45))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.text_menu_action(TextMenuAction::Cut, cx);
                            })),
                    )
                    .child(
                        menu_row("tm-copy", "复制", None, false, None, palette)
                            .when(!has_selection, |el| el.opacity(0.45))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.text_menu_action(TextMenuAction::Copy, cx);
                            })),
                    )
                    .child(
                        menu_row("tm-paste", "粘贴", None, false, None, palette).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.text_menu_action(TextMenuAction::Paste, cx);
                            }),
                        ),
                    )
                    .child(
                        menu_row("tm-select-all", "全选", None, false, None, palette).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.text_menu_action(TextMenuAction::SelectAll, cx);
                            }),
                        ),
                    ),
            )
            .into_any_element()
    }

    /// 顶部全局栏（48px Arke `h_bar`）：`TitleBar` 模式下直接承载标签栏，`OwnRow` 模式下承载搜索框与设置标题。
    fn render_titlebar(
        &self,
        window: &Window,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tabs_in_title = self.fm.settings.tab_strip_place == TabStripPlace::TitleBar;
        let in_settings = self.fm.settings_open;
        let cur_path = self.fm.current_path();
        let search_placeholder = if in_settings {
            "查找设置".to_owned()
        } else {
            format!("搜索 \"{cur_path}\" (Ctrl+F)")
        };
        let search_value = if in_settings {
            &self.fm.settings.search.value
        } else {
            &self.fm.search_query.value
        };
        let search_active = if in_settings {
            self.fm.settings.search_focused
        } else {
            self.fm.search_focused
        };

        let layout_menu_open = matches!(self.fm.overlay, Some(FmOverlay::LayoutMenu));
        let lead_w = self.effective_sidebar_w(window);
        let pending_approvals = self
            .fm
            .chat_threads
            .values()
            .filter(|thread| !thread.pending_approvals.is_empty())
            .count();

        div()
            .h(px(H_BAR))
            .w_full()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .bg(palette.frame())
            .child(
                div()
                    .w(px(lead_w))
                    .h_full()
                    .flex_none()
                    .pl(px(S_12))
                    .pr(px(S_8))
                    .flex()
                    .items_center()
                    .when(self.fm.sidebar_collapsed, |el| el.justify_center())
                    .when(!self.fm.sidebar_collapsed, |el| el.justify_between())
                    .when(!self.fm.sidebar_collapsed, |el| {
                        el.child(
                            div()
                                .size(px(28.0))
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .child(
                                    img("brand/arcpi-mark-small.svg")
                                        .w(px(24.0))
                                        .h(px(24.0))
                                        .flex_shrink_0(),
                                ),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(S_4))
                            .when(!self.fm.sidebar_collapsed, |el| {
                                el.child(
                                    icon_button(
                                        "tab-layout-btn",
                                        LucideIcon::Pencil,
                                        IconButtonSize::Large,
                                        layout_menu_open,
                                        false,
                                        &palette,
                                    )
                                    .on_click(cx.listener(
                                        |this, ev: &gpui::ClickEvent, _, cx| {
                                            cx.stop_propagation();
                                            let pos = ev.position();
                                            this.fm.overlay = match this.fm.overlay {
                                                Some(FmOverlay::LayoutMenu) => {
                                                    this.fm.menu_anchor = None;
                                                    None
                                                }
                                                _ => {
                                                    this.fm.menu_anchor =
                                                        Some((f32::from(pos.x), f32::from(pos.y)));
                                                    Some(FmOverlay::LayoutMenu)
                                                }
                                            };
                                            cx.notify();
                                        },
                                    )),
                                )
                            })
                            .child(
                                icon_button(
                                    "nav-sidebar-toggle",
                                    LucideIcon::PanelLeft,
                                    IconButtonSize::Large,
                                    self.fm.sidebar_collapsed,
                                    false,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.fm.sidebar_collapsed = !this.fm.sidebar_collapsed;
                                        cx.notify();
                                    },
                                )),
                            ),
                    ),
            )
            .when(tabs_in_title, |el| {
                el.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .pr(px(S_8))
                        .flex()
                        .items_center()
                        .child(self.render_tab_strip(true, palette, cx)),
                )
            })
            .when(!tabs_in_title && in_settings, |el| {
                el.child(
                    div()
                        .pl(px(S_12))
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(S_8))
                        .text_size(px(FS_14))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child(icon(LucideIcon::Settings, 15.0, palette.text_muted()))
                        .child("设置"),
                )
            })
            .when(!tabs_in_title, |el| {
                el.child(
                    div()
                        .flex_1()
                        .h_full()
                        .window_control_area(WindowControlArea::Drag),
                )
                .child(
                    div()
                        .id("global-search-bar")
                        .w(px(460.0))
                        .h(px(H_CTL))
                        .px(px(S_12))
                        .rounded(px(R_8))
                        .bg(palette.wash())
                        .border_1()
                        .border_color(if search_active {
                            palette.signal_line()
                        } else {
                            palette.line()
                        })
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_8))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.fm.settings_open {
                                this.fm.settings.search_focused = true;
                                this.fm.search_focused = false;
                            } else {
                                this.fm.search_focused = true;
                            }
                            this.fm.overlay = None;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S_8))
                                .overflow_hidden()
                                .child(icon(LucideIcon::Search, 14.0, palette.text_subtle()))
                                .child(
                                    div()
                                        .text_size(px(FS_14))
                                        .text_color(if search_value.is_empty() {
                                            palette.text_subtle()
                                        } else {
                                            palette.text()
                                        })
                                        .truncate()
                                        .child(if search_value.is_empty() {
                                            search_placeholder
                                        } else if search_active {
                                            format!("{search_value}|")
                                        } else {
                                            search_value.clone()
                                        }),
                                ),
                        )
                        .when(!in_settings, |el| {
                            el.child(
                                icon_button(
                                    "search-opts-btn",
                                    LucideIcon::ChevronDown,
                                    IconButtonSize::Small,
                                    matches!(self.fm.overlay, Some(FmOverlay::SearchOptions)),
                                    true,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    |this, ev: &gpui::ClickEvent, _, cx| {
                                        cx.stop_propagation();
                                        let pos = ev.position();
                                        this.fm.overlay = match this.fm.overlay {
                                            Some(FmOverlay::SearchOptions) => {
                                                this.fm.menu_anchor = None;
                                                None
                                            }
                                            _ => {
                                                this.fm.menu_anchor =
                                                    Some((f32::from(pos.x), f32::from(pos.y)));
                                                Some(FmOverlay::SearchOptions)
                                            }
                                        };
                                        cx.notify();
                                    },
                                )),
                            )
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .h_full()
                        .window_control_area(WindowControlArea::Drag),
                )
            })
            .when(pending_approvals > 0, |el| {
                el.child(
                    div()
                        .id("title-pending-approvals")
                        .h(px(H_CTL_SM))
                        .px(px(S_8))
                        .mr(px(S_6))
                        .rounded(px(R_FULL))
                        .bg(palette.signal_wash())
                        .border_1()
                        .border_color(palette.signal_line())
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(S_4))
                        .cursor_pointer()
                        .hover(|s| s.bg(palette.signal_wash()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.jump_to_first_pending_approval(cx);
                        }))
                        .child(icon(LucideIcon::Shield, 12.0, palette.signal()))
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.signal())
                                .child(format!("待审批 {pending_approvals}")),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(S_4))
                    .pl(px(S_4))
                    .pr(px(S_8))
                    .h_full()
                    .child(
                        div()
                            .id("win-min")
                            .relative()
                            .group("win-min-grp")
                            .size(px(H_CTL))
                            .rounded(px(R_8))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.wash_strong()))
                            .active(|s| s.bg(palette.wash_strong()))
                            .window_control_area(WindowControlArea::Min)
                            .on_click(|_, window, _| window.minimize_window())
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .group_hover("win-min-grp", |s| s.invisible())
                                    .child(icon(LucideIcon::Minus, 16.0, palette.text_muted())),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .invisible()
                                    .group_hover("win-min-grp", |s| s.visible())
                                    .child(icon(LucideIcon::Minus, 16.0, palette.text())),
                            ),
                    )
                    .child(
                        div()
                            .id("win-max")
                            .relative()
                            .group("win-max-grp")
                            .size(px(H_CTL))
                            .rounded(px(R_8))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.wash_strong()))
                            .active(|s| s.bg(palette.wash_strong()))
                            .window_control_area(WindowControlArea::Max)
                            .on_click(|_, window, _| window.zoom_window())
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .group_hover("win-max-grp", |s| s.invisible())
                                    .child(icon(LucideIcon::Square, 12.5, palette.text_muted())),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .invisible()
                                    .group_hover("win-max-grp", |s| s.visible())
                                    .child(icon(LucideIcon::Square, 12.5, palette.text())),
                            ),
                    )
                    .child(
                        div()
                            .id("win-close")
                            .relative()
                            .group("win-close-grp")
                            .size(px(H_CTL))
                            .rounded(px(R_8))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.danger_wash(false)))
                            .active(|s| s.bg(palette.danger_wash(true)))
                            .window_control_area(WindowControlArea::Close)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if this.fm.settings.keep_running_in_bg
                                    && this.fm.settings.show_tray_icon
                                {
                                    window.minimize_window();
                                    this.fm.toast = Some(ToastNotice {
                                        message: "已最小化到后台，可从系统托盘重新打开".to_owned(),
                                        can_undo: false,
                                    });
                                    cx.notify();
                                } else {
                                    window.remove_window();
                                }
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .group_hover("win-close-grp", |s| s.invisible())
                                    .child(icon(LucideIcon::X, 16.0, palette.text_muted())),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .invisible()
                                    .group_hover("win-close-grp", |s| s.visible())
                                    .child(icon(LucideIcon::X, 16.0, palette.danger)),
                            ),
                    ),
            )
    }

    /// 折叠态左侧 52px 图标轨（对齐 Arke `rail_w = 52`）。
    fn render_sidebar_rail(&self, palette: FmPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let cur = self.fm.current_path();
        let rail_btn = |id: &'static str, glyph: LucideIcon, target: &'static str| {
            let active = cur == target;
            icon_button(id, glyph, IconButtonSize::Large, active, false, &palette).on_click(
                cx.listener(move |this, _, _, cx| {
                    if target == "此电脑" || target == "WSL" {
                        this.fm.show_last_chat_or_new();
                    } else {
                        this.fm.navigate_current(target);
                    }
                    cx.notify();
                }),
            )
        };

        div()
            .relative()
            .w(px(RAIL_W))
            .h_full()
            .flex()
            .flex_none()
            .flex_col()
            .items_center()
            .justify_between()
            .py(px(S_8))
            .bg(palette.frame())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(S_4))
                    .child(rail_btn("rail-home", LucideIcon::House, "主页"))
                    .child(rail_btn("rail-fav", LucideIcon::FolderCode, "主页"))
                    .child(rail_btn("rail-bot", LucideIcon::Bot, "bot"))
                    .child(rail_btn("rail-pc", LucideIcon::Laptop, "此电脑"))
                    .child(rail_btn("rail-wsl", LucideIcon::Terminal, "WSL")),
            )
            .child(self.render_sidebar_splitter(true, RAIL_W, &palette, cx))
            .child(
                icon_button(
                    "rail-settings",
                    LucideIcon::Settings,
                    IconButtonSize::Large,
                    self.fm.settings_open,
                    false,
                    &palette,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.fm.open_settings_page();
                    cx.notify();
                })),
            )
    }

    /// 展开态左侧导航栏（默认 248px，支持拖动调宽；拖低于最小阈值自动收起为图标轨）。
    fn render_sidebar(
        &self,
        sidebar_w: f32,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let sections: Vec<SidebarSectionConfig> = self
            .fm
            .sidebar_sections
            .iter()
            .filter(|s| s.visible)
            .cloned()
            .collect();
        let hover_bg = palette.wash();
        let text_hi = palette.text();

        div()
            .relative()
            .w(px(sidebar_w))
            .h_full()
            .flex()
            .flex_none()
            .flex_col()
            .justify_between()
            .pl(px(S_12))
            .pr(px(S_8))
            .pt(px(S_4))
            .pb(px(S_12))
            .bg(palette.frame())
            .child(self.render_sidebar_splitter(true, sidebar_w, &palette, cx))
            .child(
                div().flex().flex_col().gap(px(S_2)).children(
                    sections
                        .iter()
                        .enumerate()
                        .map(|(i, sec)| self.render_sidebar_section(i, sec, palette, cx)),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S_4))
                    .child(side_rule(&palette))
                    .child(
                        div()
                            .id("sidebar-settings-btn")
                            .h(px(H_ROW_SIDE))
                            .px(px(S_8))
                            .rounded(px(R_ROW))
                            .flex()
                            .items_center()
                            .justify_between()
                            .bg(if self.fm.settings_open {
                                palette.selection()
                            } else {
                                palette.clear().into()
                            })
                            .text_size(px(FS_14))
                            .text_color(if self.fm.settings_open {
                                palette.text()
                            } else {
                                palette.text_muted()
                            })
                            .cursor_pointer()
                            .when(!self.fm.settings_open, |el| {
                                el.hover(move |s| s.bg(hover_bg).text_color(text_hi))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.open_settings_page();
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(S_8))
                                    .child(icon(
                                        LucideIcon::Settings,
                                        16.0,
                                        if self.fm.settings_open {
                                            palette.signal()
                                        } else {
                                            palette.text_muted()
                                        },
                                    ))
                                    .child("设置"),
                            )
                            .child(keycap("Ctrl+T", &palette)),
                    ),
            )
    }

    fn render_sidebar_section(
        &self,
        _idx: usize,
        sec: &SidebarSectionConfig,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let cur = self.fm.current_path();
        let hover_bg = palette.wash();
        match sec.id {
            SidebarSectionId::Home => div()
                .id("sec-home")
                .h(px(H_ROW_SIDE))
                .px(px(S_8))
                .rounded(px(R_ROW))
                .flex()
                .items_center()
                .gap(px(S_8))
                .bg(if cur == "主页" {
                    palette.selection()
                } else {
                    palette.clear().into()
                })
                .text_size(px(FS_14))
                .text_color(if cur == "主页" {
                    palette.text()
                } else {
                    palette.text_muted()
                })
                .cursor_pointer()
                .when(cur != "主页", |el| el.hover(move |s| s.bg(hover_bg)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.fm.navigate_current("主页");
                    cx.notify();
                }))
                .child(icon(
                    LucideIcon::House,
                    16.0,
                    if cur == "主页" {
                        palette.signal()
                    } else {
                        palette.text_muted()
                    },
                ))
                .child("主页")
                .into_any_element(),
            SidebarSectionId::Favorites => {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S_4))
                    .child(side_rule(&palette))
                    .child(
                        div()
                            .id("sec-fav-hdr")
                            .h(px(H_ROW_SIDE))
                            .px(px(S_8))
                            .rounded(px(R_ROW))
                            .flex()
                            .items_center()
                            .gap(px(S_8))
                            .text_size(px(FS_14))
                            .font_weight(FW_STRONG)
                            .text_color(palette.text())
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover_bg))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(s) = this
                                    .fm
                                    .sidebar_sections
                                    .iter_mut()
                                    .find(|x| x.id == SidebarSectionId::Favorites)
                                {
                                    s.expanded = !s.expanded;
                                }
                                cx.notify();
                            }))
                            .child(icon(LucideIcon::Pin, 15.0, palette.text_muted()))
                            .child("常用"),
                    )
                    .when(sec.expanded, |el| {
                        let mut tiles: Vec<(String, String, Rgba)> = vec![
                            (
                                "fav-proj-1".to_owned(),
                                "项目1".to_owned(),
                                palette.fav_desktop,
                            ),
                            (
                                "fav-proj-2".to_owned(),
                                "项目2".to_owned(),
                                palette.fav_downloads,
                            ),
                            (
                                "fav-proj-3".to_owned(),
                                "项目3".to_owned(),
                                palette.fav_docs,
                            ),
                            (
                                "fav-proj-4".to_owned(),
                                "项目4".to_owned(),
                                palette.fav_pictures,
                            ),
                            (
                                "fav-proj-5".to_owned(),
                                "项目5".to_owned(),
                                palette.fav_music,
                            ),
                            (
                                "fav-proj-6".to_owned(),
                                "项目6".to_owned(),
                                palette.fav_videos,
                            ),
                        ];
                        for p in self.fm.global_pinned_projects() {
                            tiles.push((format!("fav-pin-{}", p.id), p.name, palette.signal()));
                        }
                        let rows: Vec<Vec<(String, String, Rgba)>> =
                            tiles.chunks(3).map(|chunk| chunk.to_vec()).collect();
                        el.child(div().flex().flex_col().gap(px(S_4)).children(
                            rows.into_iter().map(|row| {
                                let pad = 3usize.saturating_sub(row.len());
                                div()
                                    .flex()
                                    .gap(px(S_4))
                                    .children(row.into_iter().map(|(id, label, color)| {
                                        self.fav_tile_dyn(id, label, color, palette, cx)
                                    }))
                                    .children((0..pad).map(|_| div().flex_1()))
                            }),
                        ))
                    })
                    .into_any_element()
            }
            SidebarSectionId::Bot => self
                .sidebar_link("sec-bot", LucideIcon::Bot, "bot", "bot", false, palette, cx)
                .into_any_element(),
            SidebarSectionId::ThisPc => self
                .render_host_section(HostKind::ThisPc, sec.expanded, palette, cx)
                .into_any_element(),
            SidebarSectionId::Wsl => self
                .render_host_section(HostKind::Wsl, sec.expanded, palette, cx)
                .into_any_element(),
        }
    }

    /// 全局主机区块（`此电脑` / `WSL`）：顶层无箭头，右侧包含「排序」与「打开项目」两个按钮。
    fn render_host_section(
        &self,
        host: HostKind,
        expanded: bool,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let cur_path = self.fm.current_path();
        let hover_bg = palette.wash();
        let text_hi = palette.text();
        let host_label = host.label();
        let host_icon = match host {
            HostKind::ThisPc => LucideIcon::Laptop,
            HostKind::Wsl => LucideIcon::Terminal,
        };
        let is_active = cur_path == host_label;
        let sort_mode = self.fm.host_sort_mode(host);
        let projects = self.fm.visible_host_projects(host);
        let id_prefix = match host {
            HostKind::ThisPc => "pc",
            HostKind::Wsl => "wsl",
        };

        div()
            .flex()
            .flex_col()
            .gap(px(S_2))
            .when(host == HostKind::ThisPc, |el| el.child(side_rule(&palette)))
            // 顶层主机行（无箭头）+ 右侧 2 个按钮：排序、打开项目
            .child(
                div()
                    .h(px(H_ROW_SIDE))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(S_2))
                    .child(
                        div()
                            .id(SharedString::from(format!("sec-{id_prefix}")))
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .px(px(S_8))
                            .rounded(px(R_ROW))
                            .flex()
                            .items_center()
                            .gap(px(S_8))
                            .bg(if is_active {
                                palette.selection()
                            } else {
                                palette.clear().into()
                            })
                            .text_size(px(FS_14))
                            .text_color(if is_active {
                                palette.text()
                            } else {
                                palette.text_muted()
                            })
                            .cursor_pointer()
                            .when(!is_active, |el| {
                                el.hover(move |s| s.bg(hover_bg).text_color(text_hi))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(s) = this
                                    .fm
                                    .sidebar_sections
                                    .iter_mut()
                                    .find(|x| x.id == host.section_id())
                                {
                                    s.expanded = !s.expanded;
                                }
                                this.fm.show_last_chat_or_new();
                                cx.notify();
                            }))
                            .child(icon(
                                host_icon,
                                16.0,
                                if is_active {
                                    palette.signal()
                                } else {
                                    palette.text_muted()
                                },
                            ))
                            .child(host_label),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(S_2))
                            .child(
                                icon_button(
                                    format!("host-sort-{id_prefix}"),
                                    LucideIcon::ArrowUpDown,
                                    IconButtonSize::Compact,
                                    matches!(
                                        self.fm.overlay,
                                        Some(FmOverlay::HostSortMenu { host: h }) if h == host
                                    ),
                                    true,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    move |this, ev: &gpui::ClickEvent, _, cx| {
                                        cx.stop_propagation();
                                        let pos = ev.position();
                                        let same_open = matches!(
                                            this.fm.overlay,
                                            Some(FmOverlay::HostSortMenu { host: h }) if h == host
                                        );
                                        if same_open {
                                            this.fm.overlay = None;
                                            this.fm.menu_anchor = None;
                                        } else {
                                            this.fm.menu_anchor =
                                                Some((f32::from(pos.x), f32::from(pos.y)));
                                            this.fm.overlay =
                                                Some(FmOverlay::HostSortMenu { host });
                                        }
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                icon_button(
                                    format!("host-add-{id_prefix}"),
                                    LucideIcon::FolderPlus,
                                    IconButtonSize::Compact,
                                    false,
                                    true,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.open_project_picker(host, cx);
                                    },
                                )),
                            ),
                    ),
            )
            // 展开的项目列表（每行左侧带箭头 + 拖动手柄，右侧放「置顶 + ···」）
            .when(expanded, |el| {
                el.children(projects.into_iter().map(|proj| {
                    let proj_id = proj.id;
                    let proj_name: SharedString = proj.name.clone().into();
                    let is_proj_active = cur_path == proj.path || cur_path == proj.name;
                    let menu_open = matches!(
                        self.fm.overlay,
                        Some(FmOverlay::ProjectMenu { project_id, .. }) if project_id == proj_id
                    );
                    let row_group: SharedString = format!("proj-row-{proj_id}").into();
                    let drag_payload = DraggedHostProject {
                        host,
                        id: proj_id,
                        name: proj_name.clone(),
                    };

                    div()
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .child(
                            div()
                                .id(SharedString::from(format!("host-proj-{proj_id}")))
                                .group(row_group.clone())
                                .h(px(28.0))
                                .pl(px(S_8))
                                .pr(px(S_4))
                                .rounded(px(R_ROW))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(S_2))
                                .bg(if is_proj_active {
                                    palette.selection()
                                } else {
                                    palette.clear().into()
                                })
                                .text_size(px(FS_14))
                                .text_color(if is_proj_active {
                                    palette.text()
                                } else {
                                    palette.text_muted()
                                })
                                .cursor_pointer()
                                .when(!is_proj_active, |el| {
                                    el.hover(move |s| s.bg(hover_bg).text_color(text_hi))
                                })
                                .on_drag(drag_payload, |dragged, _, _, cx| {
                                    cx.new(|_| DragProjectGhost {
                                        label: dragged.name.clone(),
                                    })
                                })
                                .on_drop(cx.listener(
                                    move |this, dragged: &DraggedHostProject, _, cx| {
                                        if dragged.host == host {
                                            this.fm.reorder_host_project(host, dragged.id, proj_id);
                                            cx.notify();
                                        }
                                    },
                                ))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.fm.toggle_host_project_expand(proj_id);
                                    this.fm.show_last_chat_or_new();
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_2))
                                        .when(sort_mode == ProjectSortMode::Manual, |el| {
                                            el.child(
                                                div()
                                                    .flex_none()
                                                    .invisible()
                                                    .group_hover(row_group.clone(), |s| s.visible())
                                                    .child(icon(
                                                        LucideIcon::GripVertical,
                                                        12.0,
                                                        palette.text_disabled(),
                                                    )),
                                            )
                                        })
                                        .child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "host-proj-arrow-{proj_id}"
                                                )))
                                                .size(px(18.0))
                                                .rounded(px(4.0))
                                                .flex()
                                                .flex_none()
                                                .items_center()
                                                .justify_center()
                                                .hover(move |s| s.bg(palette.wash_strong()))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.fm.toggle_host_project_expand(proj_id);
                                                    cx.notify();
                                                }))
                                                .child(icon(
                                                    if proj.expanded {
                                                        LucideIcon::ChevronDown
                                                    } else {
                                                        LucideIcon::ChevronRight
                                                    },
                                                    12.0,
                                                    palette.text_subtle(),
                                                )),
                                        )
                                        .child(if proj.expanded {
                                            render_folder_open_icon(&palette, 15.0)
                                                .into_any_element()
                                        } else {
                                            render_folder_icon(&palette, 15.0, false)
                                                .into_any_element()
                                        })
                                        .child(div().ml(px(S_6)).truncate().child(proj_name)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_none()
                                        .items_center()
                                        .gap(px(S_2))
                                        .when(!menu_open, |el| {
                                            el.invisible()
                                                .group_hover(row_group.clone(), |s| s.visible())
                                        })
                                        .child(
                                            icon_button(
                                                format!("proj-more-{proj_id}"),
                                                LucideIcon::Ellipsis,
                                                IconButtonSize::Small,
                                                menu_open,
                                                true,
                                                &palette,
                                            )
                                            .on_click(
                                                cx.listener(
                                                    move |this, ev: &gpui::ClickEvent, _, cx| {
                                                        cx.stop_propagation();
                                                        let pos = ev.position();
                                                        let same_open = matches!(
                                                            this.fm.overlay,
                                                            Some(FmOverlay::ProjectMenu {
                                                                project_id,
                                                                ..
                                                            }) if project_id == proj_id
                                                        );
                                                        if same_open {
                                                            this.fm.overlay = None;
                                                            this.fm.menu_anchor = None;
                                                        } else {
                                                            this.fm.menu_anchor = Some((
                                                                f32::from(pos.x),
                                                                f32::from(pos.y),
                                                            ));
                                                            this.fm.overlay =
                                                                Some(FmOverlay::ProjectMenu {
                                                                    project_id: proj_id,
                                                                    sort_submenu_open: false,
                                                                });
                                                        }
                                                        cx.notify();
                                                    },
                                                ),
                                            ),
                                        )
                                        .child(
                                            icon_button(
                                                format!("proj-new-sess-{proj_id}"),
                                                LucideIcon::Plus,
                                                IconButtonSize::Small,
                                                false,
                                                true,
                                                &palette,
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.fm.open_new_chat_tab(Some(proj_id));
                                                    cx.notify();
                                                }),
                                            ),
                                        ),
                                ),
                        )
                        .when(proj.expanded, |el| {
                            let sessions = FmState::visible_sessions_for(&proj);
                            el.children(sessions.into_iter().map(|sess| {
                                let sess_id = sess.id;
                                let target = FmState::session_chat_key(
                                    &proj.name,
                                    &sess.title,
                                    sess.db_session_id.as_ref(),
                                );
                                let is_sess_active = !self.fm.settings_open
                                    && self.fm.active_tab().chat_key() == target;
                                let waiting_approval = self
                                    .fm
                                    .chat_threads
                                    .get(&target)
                                    .is_some_and(|t| !t.pending_approvals.is_empty());
                                let proj_name_tab = proj.name.clone();
                                let sess_title_tab = sess.title.clone();
                                let sess_agent_tab = sess.agent.clone();
                                let sess_db_id_tab = sess.db_session_id.clone();
                                let sess_menu_open = matches!(
                                    self.fm.overlay,
                                    Some(FmOverlay::SessionMenu {
                                        project_id,
                                        session_id,
                                    }) if project_id == proj_id && session_id == sess_id
                                );
                                let sess_group: SharedString =
                                    format!("sess-row-{proj_id}-{sess_id}").into();
                                let lower = sess.agent.to_lowercase();
                                let agent_color = if lower.contains("claude") {
                                    rgb(0xd97757)
                                } else if lower.contains("pi") {
                                    rgb(0xa78bfa)
                                } else {
                                    palette.text_muted()
                                };
                                let drag_session = DraggedSession {
                                    project_name: proj_name_tab.clone(),
                                    title: sess_title_tab.clone(),
                                    agent: sess_agent_tab.clone(),
                                    db_session_id: sess_db_id_tab.clone(),
                                };
                                div()
                                    .id(SharedString::from(format!(
                                        "host-sess-{proj_id}-{sess_id}"
                                    )))
                                    .group(sess_group.clone())
                                    .on_drag(drag_session, |dragged, _, _, cx| {
                                        cx.new(|_| DragSessionGhost {
                                            label: dragged.title.clone().into(),
                                        })
                                    })
                                    .h(px(26.0))
                                    .pl(px(30.0))
                                    .pr(px(S_4))
                                    .rounded(px(R_ROW))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(S_4))
                                    .bg(if is_sess_active {
                                        palette.selection()
                                    } else {
                                        palette.clear().into()
                                    })
                                    .text_size(px(FS_13))
                                    .text_color(if sess.archived {
                                        palette.text_disabled()
                                    } else if is_sess_active {
                                        palette.text()
                                    } else {
                                        palette.text_subtle()
                                    })
                                    .cursor_pointer()
                                    .when(!is_sess_active, |el| {
                                        el.hover(move |s| s.bg(hover_bg).text_color(text_hi))
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(db_id) = sess_db_id_tab.clone() {
                                            this.open_persisted_session(
                                                &proj_name_tab,
                                                &sess_title_tab,
                                                &sess_agent_tab,
                                                &db_id,
                                                cx,
                                            );
                                        } else {
                                            this.fm.open_session_tab(
                                                &proj_name_tab,
                                                &sess_title_tab,
                                                &sess_agent_tab,
                                            );
                                            this.nav_open_spring.snap_to(0.0);
                                            this.spawn_git_probe_if_needed(cx);
                                            cx.notify();
                                        }
                                    }))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .items_center()
                                            .gap(px(S_6))
                                            .overflow_hidden()
                                            .when(waiting_approval, |el| {
                                                el.child(
                                                    div()
                                                        .size(px(6.0))
                                                        .rounded_full()
                                                        .flex_none()
                                                        .bg(palette.signal()),
                                                )
                                            })
                                            .child(
                                                svg()
                                                    .path(agent_icon_path(&sess.agent))
                                                    .size(px(13.0))
                                                    .flex_none()
                                                    .text_color(agent_color),
                                            )
                                            .child(div().truncate().child(sess.title.clone())),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_none()
                                            .items_center()
                                            .gap(px(S_2))
                                            .when(!sess_menu_open, |el| {
                                                el.invisible()
                                                    .group_hover(sess_group, |s| s.visible())
                                            })
                                            .child(
                                                icon_button(
                                                    format!("sess-more-{sess_id}"),
                                                    LucideIcon::Ellipsis,
                                                    IconButtonSize::Small,
                                                    sess_menu_open,
                                                    true,
                                                    &palette,
                                                )
                                                .on_click(cx.listener(
                                                    move |this, ev: &gpui::ClickEvent, _, cx| {
                                                        cx.stop_propagation();
                                                        let pos = ev.position();
                                                        let same_open = matches!(
                                                            this.fm.overlay,
                                                            Some(FmOverlay::SessionMenu {
                                                                project_id,
                                                                session_id,
                                                            }) if project_id == proj_id
                                                                && session_id == sess_id
                                                        );
                                                        if same_open {
                                                            this.fm.overlay = None;
                                                            this.fm.menu_anchor = None;
                                                        } else {
                                                            this.fm.menu_anchor = Some((
                                                                f32::from(pos.x),
                                                                f32::from(pos.y),
                                                            ));
                                                            this.fm.overlay =
                                                                Some(FmOverlay::SessionMenu {
                                                                    project_id: proj_id,
                                                                    session_id: sess_id,
                                                                });
                                                        }
                                                        cx.notify();
                                                    },
                                                )),
                                            )
                                            .child(
                                                icon_button(
                                                    format!("sess-pin-{sess_id}"),
                                                    LucideIcon::Pin,
                                                    IconButtonSize::Small,
                                                    sess.pinned,
                                                    true,
                                                    &palette,
                                                )
                                                .when(sess.pinned, |b| {
                                                    b.text_color(palette.signal())
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.toggle_session_pin_persisted(
                                                        proj_id, sess_id,
                                                    );
                                                    cx.notify();
                                                })),
                                            ),
                                    )
                            }))
                        })
                }))
            })
    }

    /// Arke 常用瓷砖（高 56px，图标 20px，统一 `folder-code`，支持动态全局置顶项目）。
    fn fav_tile_dyn(
        &self,
        id: String,
        label: String,
        icon_color: Rgba,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_active = self.fm.current_path() == label;
        let hover_bg = palette.wash();
        let nav_label = label.clone();
        div()
            .id(SharedString::from(id))
            .flex_1()
            .min_w_0()
            .h(px(TILE_H))
            .rounded(px(R_8))
            .px(px(S_2))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(S_4))
            .bg(if is_active {
                palette.selection()
            } else {
                palette.clear().into()
            })
            .cursor_pointer()
            .when(!is_active, |el| el.hover(move |s| s.bg(hover_bg)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.fm.navigate_current(nav_label.clone());
                cx.notify();
            }))
            .child(icon(
                LucideIcon::FolderCode,
                TILE_ICON,
                if is_active {
                    palette.signal()
                } else {
                    icon_color
                },
            ))
            .child(
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .text_size(px(FS_12))
                    .text_color(if is_active {
                        palette.text()
                    } else {
                        palette.text_muted()
                    })
                    .truncate()
                    .child(label),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn sidebar_link(
        &self,
        id: &'static str,
        glyph: LucideIcon,
        label: &'static str,
        target: &'static str,
        has_chevron: bool,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_active = self.fm.current_path() == target;
        let hover_bg = palette.wash();
        let text_hi = palette.text();
        div()
            .id(id)
            .h(px(H_ROW_SIDE))
            .px(px(S_8))
            .rounded(px(R_ROW))
            .flex()
            .items_center()
            .gap(px(S_8))
            .bg(if is_active {
                palette.selection()
            } else {
                palette.clear().into()
            })
            .text_size(px(FS_14))
            .text_color(if is_active {
                palette.text()
            } else {
                palette.text_muted()
            })
            .cursor_pointer()
            .when(!is_active, |el| {
                el.hover(move |s| s.bg(hover_bg).text_color(text_hi))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if target == "此电脑" || target == "WSL" {
                    let sid = if target == "此电脑" {
                        SidebarSectionId::ThisPc
                    } else {
                        SidebarSectionId::Wsl
                    };
                    if let Some(s) = this.fm.sidebar_sections.iter_mut().find(|x| x.id == sid) {
                        s.expanded = !s.expanded;
                    }
                    this.fm.show_last_chat_or_new();
                } else {
                    this.fm.navigate_current(target);
                }
                cx.notify();
            }))
            .child(icon(
                glyph,
                16.0,
                if is_active {
                    palette.signal()
                } else {
                    palette.text_muted()
                },
            ))
            .child(label)
            .when(has_chevron, |el| {
                el.child(icon(LucideIcon::ChevronRight, 12.0, palette.text_subtle()))
            })
    }

    /// 左右 2~4 栏并排分屏舞台（最大化时仅渲染聚焦栏，其余栏保持比例待还原）。
    #[allow(clippy::too_many_arguments)]
    fn render_split_stage(
        &self,
        window: &Window,
        palette: FmPalette,
        show_right_panel: bool,
        splitter_w: f32,
        right_panel_w: f32,
        rp_fixed_inner_w: Option<f32>,
        nav_wave_center: f32,
        nav_open_t: f32,
        changes_anim: &[(usize, ChangeAnimState)],
        trace_anim: &[(u64, TraceAnimState)],
        cx: &mut Context<ArcPiShell>,
    ) -> AnyElement {
        let pane_indices = self.fm.tiled_pane_indices();
        let maximized = self.fm.maximized_pane;
        let visible: Vec<(usize, u64)> = if let Some(max_id) = maximized {
            pane_indices
                .iter()
                .copied()
                .filter(|(_, id)| *id == max_id)
                .collect()
        } else {
            pane_indices
        };
        let container_w = self.chat_area_width(window);
        let right_reserve = if show_right_panel {
            right_panel_w + splitter_w
        } else {
            0.0
        };
        let avail = (container_w - right_reserve - PAPER_GAP).max(240.0);
        let split_gap = 8.0;
        let mut visible = visible;
        let mut narrow_focus_only = false;
        if visible.len() > 1 {
            let needed =
                220.0 * visible.len() as f32 + split_gap * (visible.len().saturating_sub(1)) as f32;
            if avail < needed {
                if let Some(focused) = visible
                    .iter()
                    .copied()
                    .find(|(idx, _)| *idx == self.fm.active_tab_idx)
                {
                    visible = vec![focused];
                } else {
                    visible.truncate(1);
                }
                narrow_focus_only = true;
            }
        }
        let n = visible.len().max(1);
        let usable = (avail - split_gap * (n.saturating_sub(1)) as f32).max(160.0);
        let mut weights: Vec<f32> = visible
            .iter()
            .map(|(_, tab_id)| {
                self.fm
                    .tiled_panes
                    .iter()
                    .position(|id| id == tab_id)
                    .and_then(|idx| self.fm.pane_ratios.get(idx).copied())
                    .unwrap_or(1.0)
            })
            .collect();
        if weights.is_empty() {
            weights.push(1.0);
        }
        let weight_sum: f32 = weights.iter().sum::<f32>().max(0.001);

        let mut row = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .w_full()
            .flex()
            .pr(px(PAPER_GAP))
            .pb(px(PAPER_GAP));

        for (pos, (tab_idx, tab_id)) in visible.into_iter().enumerate() {
            let weight = weights.get(pos).copied().unwrap_or(1.0);
            let pane_w = usable * weight / weight_sum;
            let focused = self.fm.active_tab_idx == tab_idx;
            let is_max = maximized == Some(tab_id);
            let tab = &self.fm.tabs[tab_idx];
            let tab_title = if narrow_focus_only {
                format!("{} · 窗口较窄，仅显示聚焦会话", tab.display_title())
            } else {
                tab.display_title()
            };
            let tab_key = tab.chat_key().to_owned();
            let changes: &[(usize, ChangeAnimState)] = if focused { changes_anim } else { &[] };
            let traces: &[(u64, TraceAnimState)] = if focused { trace_anim } else { &[] };
            let wave = if focused { nav_wave_center } else { 12.0 };
            let open_t = if focused { nav_open_t } else { 0.0 };
            let page: AnyElement = match tab.kind {
                TabKind::NewChat => render_new_chat_page(
                    &self.fm,
                    self.composer_probes.clone(),
                    window,
                    palette,
                    cx,
                )
                .into_any_element(),
                TabKind::Workspace if tab.agent.is_some() => {
                    let pane_scroll = if focused {
                        self.chat_scroll.clone()
                    } else {
                        self.pane_scroll_handles
                            .get(&tab_key)
                            .cloned()
                            .unwrap_or_default()
                    };
                    render_active_chat_page(
                        &self.fm,
                        &tab_key,
                        focused,
                        &pane_scroll,
                        self.composer_probes.clone(),
                        ChatAnimFrame {
                            nav_wave_center: wave,
                            nav_open_t: open_t,
                            changes,
                            traces,
                        },
                        window,
                        palette,
                        cx,
                    )
                    .into_any_element()
                }
                _ => div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(palette.text_subtle())
                    .child("该标签页不支持分屏显示")
                    .into_any_element(),
            };
            let header_icon = if tab.is_chat_tab() {
                LucideIcon::MessageSquare
            } else {
                LucideIcon::Folder
            };
            let pane = div()
                .id(SharedString::from(format!("split-pane-{tab_id}")))
                .w(px(pane_w))
                .h_full()
                .flex_none()
                .min_w_0()
                .flex()
                .flex_col()
                .rounded(px(R_PAPER))
                .overflow_hidden()
                .border_1()
                .border_color(if focused {
                    palette.signal_line()
                } else {
                    palette.line()
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.fm.focus_pane_tab(tab_id);
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .h(px(28.0))
                        .w_full()
                        .flex_none()
                        .px(px(S_8))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_6))
                        .bg(palette.surface())
                        .border_b_1()
                        .border_color(palette.line())
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap(px(S_6))
                                .child(icon(header_icon, 12.0, palette.text_subtle()))
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(FS_12))
                                        .text_color(if focused {
                                            palette.text()
                                        } else {
                                            palette.text_muted()
                                        })
                                        .child(tab_title),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(S_2))
                                .child(
                                    icon_button(
                                        format!("pane-broadcast-{tab_id}"),
                                        LucideIcon::MessageSquare,
                                        IconButtonSize::Small,
                                        false,
                                        true,
                                        &palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.fm.focus_pane_tab(tab_id);
                                            if this.fm.chat_reply_input.value.trim().is_empty() {
                                                this.fm.toast = Some(ToastNotice {
                                                    message: "请先在下方输入要广播的消息"
                                                        .to_owned(),
                                                    can_undo: false,
                                                });
                                            } else {
                                                this.submit_active_chat_reply_with_broadcast(
                                                    true, cx,
                                                );
                                            }
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    icon_button(
                                        format!("pane-max-{tab_id}"),
                                        LucideIcon::Columns2,
                                        IconButtonSize::Small,
                                        is_max,
                                        true,
                                        &palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.fm.toggle_maximized_pane(tab_id);
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    icon_button(
                                        format!("pane-close-{tab_id}"),
                                        LucideIcon::X,
                                        IconButtonSize::Small,
                                        false,
                                        true,
                                        &palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.fm.close_pane_tab(tab_id);
                                            cx.notify();
                                        },
                                    )),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .w_full()
                        .flex()
                        .child(page),
                );
            row = row.child(pane);
            if pos + 1 < n {
                let splitter_idx = pos;
                row = row.child(
                    div()
                        .id(SharedString::from(format!("pane-splitter-{splitter_idx}")))
                        .w(px(split_gap))
                        .h_full()
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_col_resize()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                                let container_w = this.chat_area_width(window);
                                let right_reserve = if this.fm.right_panel.open {
                                    clamp_right_panel_width(
                                        this.fm
                                            .right_panel
                                            .custom_width
                                            .unwrap_or(RIGHT_PANEL_WIDTH),
                                        container_w,
                                    ) + SPLITTER_W
                                } else {
                                    0.0
                                };
                                let stage_w = (container_w - right_reserve - PAPER_GAP).max(240.0);
                                this.pane_drag = Some(PaneDrag {
                                    splitter_idx,
                                    start_x: f32::from(ev.position.x),
                                    start_ratios: this.fm.pane_ratios.clone(),
                                    stage_w,
                                });
                                cx.stop_propagation();
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .w(px(2.0))
                                .h(px(36.0))
                                .rounded_full()
                                .bg(palette.line_strong()),
                        ),
                );
            }
        }
        if show_right_panel {
            row = row
                .child(self.render_right_splitter(splitter_w, right_panel_w, &palette, cx))
                .child(render_right_panel(
                    &self.fm,
                    right_panel_w,
                    rp_fixed_inner_w,
                    window,
                    &palette,
                    cx,
                ));
        }
        row.into_any_element()
    }

    /// 右侧工作区纸面区域（标签栏已在主布局中统一置于对话页与设置页上方或标题栏内）。
    fn render_workspace(
        &self,
        palette: FmPalette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let entries_primary = self.fm.visible_entries_for(&self.fm.active_tab().path);
        let active_path = self.fm.active_tab().path.clone();

        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .w_full()
            .flex()
            .gap(px(PAPER_GAP))
            .pr(px(PAPER_GAP))
            .pb(px(PAPER_GAP))
            .child(self.render_paper_pane(
                "primary",
                &active_path,
                &entries_primary,
                self.fm.active_tab().selected.as_deref(),
                !self.fm.focused_secondary,
                false,
                palette,
                window,
                cx,
            ))
            .when(self.fm.dual_pane_enabled, |el| {
                let sec_entries = self.fm.visible_entries_for(&self.fm.secondary_path);
                el.child(self.render_paper_pane(
                    "secondary",
                    &self.fm.secondary_path,
                    &sec_entries,
                    self.fm.secondary_selected.as_deref(),
                    self.fm.focused_secondary,
                    true,
                    palette,
                    window,
                    cx,
                ))
            })
            .when(self.fm.aux_panel == AuxiliaryPanel::Preview, |el| {
                let sel = self.fm.selected_entry();
                el.child(render_preview_panel(sel.as_ref(), &palette))
            })
            .when(self.fm.aux_panel == AuxiliaryPanel::Operations, |el| {
                el.child(render_operations_panel(&self.fm, &palette))
            })
    }

    /// 独立圆角纸面画布（无外框与外阴影，直接与底色区分）。
    #[allow(clippy::too_many_arguments)]
    fn render_paper_pane(
        &self,
        id_prefix: &'static str,
        path: &str,
        entries: &[MockEntry],
        selected: Option<&str>,
        focused: bool,
        is_secondary: bool,
        palette: FmPalette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let prefs = self.fm.prefs_for(path);
        let hidden_count = self.fm.hidden_count_for(path);
        let show_active_ring = self.fm.dual_pane_enabled && focused;

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .rounded(px(R_PAPER))
            .bg(palette.surface())
            .border_1()
            .border_color(if show_active_ring {
                palette.signal_line()
            } else {
                palette.line()
            })
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(self.render_toolbar(path, &prefs, palette, window, cx))
            .child(self.render_pane_canvas(
                id_prefix,
                path,
                entries,
                selected,
                focused,
                is_secondary,
                palette,
                cx,
            ))
            .child(self.render_status_bar(entries.len(), hidden_count, palette, cx))
    }

    fn render_tab_strip(
        &self,
        in_title: bool,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let hover_bg = palette.wash();
        let tab_h = if in_title { 30.0 } else { 32.0 };
        let tab_min_w = if in_title { 104.0 } else { 148.0 };

        div()
            .w_full()
            .h(px(if in_title { H_BAR } else { 38.0 }))
            .flex()
            .when(in_title, |el| el.flex_1().min_w_0())
            .when(!in_title, |el| el.flex_none().pb(px(S_4)))
            .items_center()
            .justify_between()
            .gap(px(S_8))
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(S_4))
                    .overflow_hidden()
                    .children(self.fm.tabs.iter().enumerate().map(|(idx, tab)| {
                        let is_active = idx == self.fm.active_tab_idx;
                        let title = tab.display_title();
                        let show_close = self.fm.tabs.len() > 1 || is_active;
                        let tab_icon = if tab.kind == TabKind::Settings {
                            icon(
                                LucideIcon::Settings,
                                14.0,
                                if is_active {
                                    palette.text()
                                } else {
                                    palette.text_subtle()
                                },
                            )
                            .into_any_element()
                        } else if tab.kind == TabKind::NewChat {
                            icon(
                                LucideIcon::MessageSquare,
                                14.0,
                                if is_active {
                                    palette.text()
                                } else {
                                    palette.text_subtle()
                                },
                            )
                            .into_any_element()
                        } else if let Some(agent) = tab.agent.as_deref() {
                            let lower = agent.to_lowercase();
                            let agent_color = if lower.contains("claude") {
                                rgb(0xd97757)
                            } else if lower.contains("pi") {
                                rgb(0xa78bfa)
                            } else {
                                palette.text_muted()
                            };
                            svg()
                                .path(agent_icon_path(agent))
                                .size(px(13.0))
                                .flex_none()
                                .text_color(agent_color)
                                .into_any_element()
                        } else {
                            icon(
                                LucideIcon::HardDrive,
                                14.0,
                                if is_active {
                                    palette.text()
                                } else {
                                    palette.text_subtle()
                                },
                            )
                            .into_any_element()
                        };

                        div()
                            .id(SharedString::from(format!("tab-{}", tab.id)))
                            .h(px(tab_h))
                            .min_w(px(tab_min_w))
                            .max_w(px(220.0))
                            .px(px(S_8))
                            .rounded(px(R_8))
                            .bg(if is_active {
                                palette.surface()
                            } else {
                                palette.clear().into()
                            })
                            .border_1()
                            .border_color(if is_active {
                                palette.line()
                            } else {
                                palette.clear().into()
                            })
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(S_8))
                            .cursor_pointer()
                            .when(!is_active, |el| el.hover(move |s| s.bg(hover_bg)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.fm.select_tab(idx);
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_w_0()
                                    .items_center()
                                    .gap(px(S_6))
                                    .overflow_hidden()
                                    .child(tab_icon)
                                    .child(
                                        div()
                                            .text_size(px(FS_13))
                                            .text_color(if is_active {
                                                palette.text()
                                            } else {
                                                palette.text_muted()
                                            })
                                            .truncate()
                                            .child(title),
                                    ),
                            )
                            .when(show_close, |el| {
                                el.child(
                                    icon_button(
                                        format!("tab-close-{}", tab.id),
                                        LucideIcon::X,
                                        IconButtonSize::Small,
                                        false,
                                        true,
                                        &palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.fm.close_tab(idx);
                                            cx.notify();
                                        },
                                    )),
                                )
                            })
                    }))
                    .child(
                        icon_button(
                            "new-tab-btn",
                            LucideIcon::Plus,
                            IconButtonSize::Medium,
                            false,
                            true,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.open_new_chat_tab(None);
                            cx.notify();
                        })),
                    ),
            )
            .when(in_title, |el| {
                el.child(
                    div()
                        .flex_1()
                        .min_w(px(48.0))
                        .h_full()
                        .window_control_area(WindowControlArea::Drag),
                )
            })
    }

    /// 纸面内工具栏（44px Arke `h_ctx`，含地址栏 + Quiet 操作 + 凹陷轨道分段视图切换器）。
    fn render_toolbar(
        &self,
        cur_path: &str,
        prefs: &crate::fm_state::FolderPrefs,
        palette: FmPalette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let crumb = cur_path.trim_end_matches('\\');
        let segments: Vec<String> = crumb
            .split('\\')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        let hover_bg = palette.wash();
        let path_focused = self.fm.path_input_focused;
        let path_for_edit = cur_path.to_owned();
        let can_back = self
            .fm
            .tabs
            .get(self.fm.active_tab_idx)
            .is_some_and(|tab| tab.can_back());
        let can_forward = self
            .fm
            .tabs
            .get(self.fm.active_tab_idx)
            .is_some_and(|tab| tab.can_forward());
        self.fm.path_input.prepare_layout(14.0);
        let path_layout_paint = self.fm.path_input.layout_cell();
        let path_empty = self.fm.path_input.value.is_empty();
        let path_edit_inner: AnyElement = if path_empty {
            let mut row = div().flex().items_center().gap(px(1.0));
            if path_focused {
                row = row.child(blinking_caret("path-empty-caret", 16.0, palette.signal()));
            }
            row.child(self.fm.path_input.placeholder.clone())
                .into_any_element()
        } else {
            render_field_text_content(
                &self.fm.path_input,
                &palette,
                path_focused,
                "path-caret",
                16.0,
                14.0,
                window,
            )
            .into_any_element()
        };
        let address_bar: AnyElement = if path_focused {
            div()
                .id("path-editor")
                .role(gpui::Role::TextInput)
                .aria_label("工作区地址栏")
                .relative()
                .flex_1()
                .min_w_0()
                .h(px(H_CTL))
                .px(px(S_8))
                .rounded(px(R_8))
                .bg(palette.wash())
                .border_1()
                .border_color(palette.signal_line())
                .flex()
                .items_center()
                .text_size(px(FS_14))
                .text_color(if path_empty {
                    palette.text_subtle()
                } else {
                    palette.text()
                })
                .child(
                    canvas(
                        move |bounds, _w, _cx| {
                            let l = f32::from(bounds.origin.x) + 8.0;
                            let t = f32::from(bounds.origin.y);
                            let w = (f32::from(bounds.size.width) - 16.0).max(0.0);
                            let h = f32::from(bounds.size.height);
                            let mut info = path_layout_paint.get().unwrap_or_default();
                            info.left = l;
                            info.top = t;
                            info.width = w;
                            info.height = h;
                            path_layout_paint.set(Some(info));
                        },
                        |_bounds, (), _w, _cx| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .child(div().flex_1().min_w_0().child(path_edit_inner))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.fm.path_input_focused = true;
                        this.fm.search_focused = false;
                        this.fm.chat_reply_focused = false;
                        this.fm.new_chat.focused = false;
                        let byte = this
                            .fm
                            .path_input
                            .byte_at_point(
                                window,
                                f32::from(ev.position.x),
                                f32::from(ev.position.y),
                            )
                            .unwrap_or(this.fm.path_input.value.len());
                        if ev.click_count >= 3 {
                            this.fm.path_input.select_all();
                        } else if ev.click_count == 2 {
                            this.fm.path_input.select_word_at_byte(byte);
                        } else {
                            this.fm.path_input.set_caret_byte(byte, ev.modifiers.shift);
                        }
                        this.fm.path_input.dragging = true;
                        cx.notify();
                    }),
                )
                .into_any_element()
        } else {
            div()
                .id("path-crumbs")
                .flex_1()
                .min_w_0()
                .h(px(H_CTL))
                .px(px(S_8))
                .rounded(px(R_8))
                .bg(palette.wash())
                .border_1()
                .border_color(palette.line())
                .flex()
                .items_center()
                .justify_between()
                .cursor_text()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.fm.path_input_focused = true;
                    this.fm.path_input.set_value(path_for_edit.clone());
                    this.fm.path_input.focus_end();
                    this.fm.search_focused = false;
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .min_w_0()
                        .items_center()
                        .gap(px(S_2))
                        .text_size(px(FS_14))
                        .text_color(palette.text())
                        .overflow_hidden()
                        .child(icon(LucideIcon::ChevronRight, 12.0, palette.text_subtle()))
                        .children(segments.iter().enumerate().map(|(i, seg)| {
                            let target = if i == 0 && seg.ends_with(':') {
                                format!("{seg}\\")
                            } else {
                                segments[..=i].join("\\")
                            };
                            div()
                                .id(SharedString::from(format!("crumb-{i}")))
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(S_4))
                                .px(px(S_6))
                                .py(px(S_2))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover_bg))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.fm.navigate_current(target.clone());
                                    cx.notify();
                                }))
                                .child(seg.clone())
                                .child(icon(LucideIcon::ChevronRight, 12.0, palette.text_subtle()))
                        })),
                )
                .child(icon(LucideIcon::Pencil, 12.0, palette.text_subtle()))
                .into_any_element()
        };

        div()
            .h(px(44.0))
            .w_full()
            .px(px(S_12))
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(S_8))
            .border_b_1()
            .border_color(palette.line())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(S_4))
                    .child(
                        button(
                            "path-back",
                            "←",
                            None,
                            ButtonVariant::Quiet,
                            ButtonSize::Small,
                            &palette,
                        )
                        .when(!can_back, |el| el.opacity(0.4))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.fm.active_tab_mut().go_back() {
                                cx.notify();
                            }
                        })),
                    )
                    .child(
                        button(
                            "path-forward",
                            "→",
                            None,
                            ButtonVariant::Quiet,
                            ButtonSize::Small,
                            &palette,
                        )
                        .when(!can_forward, |el| el.opacity(0.4))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.fm.active_tab_mut().go_forward() {
                                cx.notify();
                            }
                        })),
                    )
                    .child(
                        icon_button(
                            "path-up",
                            LucideIcon::ArrowUp,
                            IconButtonSize::Large,
                            false,
                            true,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.active_tab_mut().go_up();
                            cx.notify();
                        })),
                    )
                    .child(address_bar)
                    .child(
                        icon_button(
                            "path-refresh",
                            LucideIcon::RefreshCw,
                            IconButtonSize::Medium,
                            false,
                            true,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.refresh_active_file_workspace(cx);
                        })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(S_4))
                    .child(
                        button(
                            "act-paste",
                            "粘贴",
                            Some(LucideIcon::ClipboardPaste),
                            ButtonVariant::Quiet,
                            ButtonSize::Small,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.record_paste_unavailable();
                            cx.notify();
                        })),
                    )
                    .child(
                        button(
                            "act-new-folder",
                            "新建文件夹",
                            Some(LucideIcon::FolderPlus),
                            ButtonVariant::Quiet,
                            ButtonSize::Small,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.create_folder(None);
                            cx.notify();
                        })),
                    )
                    .child(div().w(px(1.0)).h(px(16.0)).mx(px(S_4)).bg(palette.line()))
                    .child(
                        icon_button(
                            "act-sort",
                            LucideIcon::ArrowUpDown,
                            IconButtonSize::Medium,
                            matches!(self.fm.overlay, Some(FmOverlay::SortMenu)),
                            true,
                            &palette,
                        )
                        .on_click(cx.listener(
                            |this, ev: &gpui::ClickEvent, _, cx| {
                                let pos = ev.position();
                                this.fm.overlay = match this.fm.overlay {
                                    Some(FmOverlay::SortMenu) => {
                                        this.fm.menu_anchor = None;
                                        None
                                    }
                                    _ => {
                                        this.fm.menu_anchor =
                                            Some((f32::from(pos.x), f32::from(pos.y)));
                                        Some(FmOverlay::SortMenu)
                                    }
                                };
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        segmented_track(&palette)
                            .child(self.view_seg(
                                "vw-details",
                                LucideIcon::List,
                                ViewMode::Details,
                                prefs.view,
                                palette,
                                cx,
                            ))
                            .child(self.view_seg(
                                "vw-compact",
                                LucideIcon::TextAlignJustify,
                                ViewMode::Compact,
                                prefs.view,
                                palette,
                                cx,
                            ))
                            .child(self.view_seg(
                                "vw-grid",
                                LucideIcon::LayoutGrid,
                                ViewMode::Grid,
                                prefs.view,
                                palette,
                                cx,
                            ))
                            .child(self.view_seg(
                                "vw-columns",
                                LucideIcon::Columns3,
                                ViewMode::Columns,
                                prefs.view,
                                palette,
                                cx,
                            ))
                            .child(self.view_seg(
                                "vw-tiles",
                                LucideIcon::LayoutList,
                                ViewMode::Tiles,
                                prefs.view,
                                palette,
                                cx,
                            )),
                    )
                    .child(
                        icon_button(
                            "vw-more",
                            LucideIcon::ChevronDown,
                            IconButtonSize::Medium,
                            matches!(self.fm.overlay, Some(FmOverlay::ViewMenu)),
                            true,
                            &palette,
                        )
                        .on_click(cx.listener(
                            |this, ev: &gpui::ClickEvent, _, cx| {
                                let pos = ev.position();
                                this.fm.overlay = match this.fm.overlay {
                                    Some(FmOverlay::ViewMenu) => {
                                        this.fm.menu_anchor = None;
                                        None
                                    }
                                    _ => {
                                        this.fm.menu_anchor =
                                            Some((f32::from(pos.x), f32::from(pos.y)));
                                        Some(FmOverlay::ViewMenu)
                                    }
                                };
                                cx.notify();
                            },
                        )),
                    ),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn view_seg(
        &self,
        id: &'static str,
        glyph: LucideIcon,
        mode: ViewMode,
        current: ViewMode,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        segment_item(id, Some(glyph), None, mode == current, &palette)
            .on_click(cx.listener(move |this, _, _, cx| this.set_view(mode, cx)))
    }

    #[allow(clippy::too_many_arguments)]
    fn render_pane_canvas(
        &self,
        id_prefix: &'static str,
        path: &str,
        entries: &[MockEntry],
        selected: Option<&str>,
        focused: bool,
        is_secondary: bool,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let prefs = self.fm.prefs_for(path);
        let entity_sel = cx.entity().clone();
        let entity_open = cx.entity().clone();
        let entity_context = cx.entity().clone();
        let entity_sort = cx.entity().clone();
        let entity_nav = cx.entity().clone();

        let on_select = move |name: String, _: &mut Window, cx: &mut gpui::App| {
            entity_sel.update(cx, |this, cx| {
                this.fm.focused_secondary = is_secondary;
                if is_secondary {
                    this.fm.secondary_selected = Some(name);
                } else {
                    this.fm.active_tab_mut().selected = Some(name);
                }
                cx.notify();
            });
        };
        let on_open = move |entry: MockEntry, _: &mut Window, cx: &mut gpui::App| {
            entity_open.update(cx, |this, cx| {
                this.fm.focused_secondary = is_secondary;
                this.open_entry(entry, cx);
            });
        };
        let on_sort = move |field: SortField, _: &mut Window, cx: &mut gpui::App| {
            entity_sort.update(cx, |this, cx| {
                this.fm.focused_secondary = is_secondary;
                this.toggle_sort(field, cx);
            });
        };
        let on_nav = move |target: String, _: &mut Window, cx: &mut gpui::App| {
            entity_nav.update(cx, |this, cx| {
                this.fm.focused_secondary = is_secondary;
                this.fm.navigate_current(target);
                cx.notify();
            });
        };
        let on_context =
            move |entry: MockEntry, x: f32, y: f32, _: &mut Window, cx: &mut gpui::App| {
                entity_context.update(cx, |this, cx| {
                    this.fm.focused_secondary = is_secondary;
                    if is_secondary {
                        this.fm.secondary_selected = Some(entry.name.clone());
                    } else {
                        this.fm.active_tab_mut().selected = Some(entry.name.clone());
                    }
                    this.fm.menu_anchor = Some((x, y));
                    this.fm.overlay = Some(FmOverlay::FileEntryMenu { entry, x, y });
                    cx.notify();
                });
            };

        let is_home = path == "主页" && self.fm.search_query.value.trim().is_empty();

        div()
            .id(SharedString::from(format!("canvas-{id_prefix}")))
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .when(self.fm.dual_pane_enabled && focused, |el| {
                el.bg(palette.active_paper_tint())
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.fm.focused_secondary = is_secondary;
                    this.fm.search_focused = false;
                    cx.notify();
                }),
            )
            .when(is_home, |el| {
                let home_projects: Vec<(String, String)> = self
                    .fm
                    .host_projects
                    .iter()
                    .filter(|p| !p.archived && p.host == HostKind::ThisPc)
                    .take(6)
                    .map(|p| (p.name.clone(), p.path.clone()))
                    .collect();
                el.child(render_home_view(
                    id_prefix,
                    &home_projects,
                    &palette,
                    on_nav,
                ))
            })
            .when(!is_home && prefs.view == ViewMode::Details, |el| {
                el.child(render_details_view(
                    id_prefix,
                    entries,
                    &prefs,
                    selected,
                    focused,
                    &palette,
                    on_select.clone(),
                    on_open.clone(),
                    on_context.clone(),
                    on_sort,
                ))
            })
            .when(!is_home && prefs.view != ViewMode::Details, |el| {
                el.child(render_alt_view(
                    id_prefix, prefs.view, entries, selected, focused, &palette, on_select,
                    on_open, on_context,
                ))
            })
    }

    fn render_status_bar(
        &self,
        visible_count: usize,
        hidden_count: usize,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let hidden_text = if hidden_count > 0 && !self.fm.show_hidden {
            format!("{visible_count} 个项目 · 另有 {hidden_count} 个隐藏项 (Ctrl+H 显示)")
        } else {
            format!("{visible_count} 个项目")
        };

        div()
            .h(px(28.0))
            .w_full()
            .px(px(S_16))
            .border_t_1()
            .border_color(palette.line())
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .text_size(px(FS_12))
            .text_color(palette.text_subtle())
            .child(hidden_text)
            .when_some(self.fm.toast.clone(), |el, toast| {
                el.child(
                    div()
                        .px(px(S_8))
                        .py(px(S_2))
                        .rounded(px(R_8))
                        .bg(palette.overlay())
                        .shadow(palette.elev_float())
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .child(div().text_color(palette.text()).child(toast.message))
                        .when(toast.can_undo, |el| {
                            el.child(
                                button(
                                    "toast-undo-btn",
                                    "撤销",
                                    Some(LucideIcon::Undo2),
                                    ButtonVariant::Subtle,
                                    ButtonSize::Small,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.undo_last_persisted();
                                        cx.notify();
                                    },
                                )),
                            )
                        }),
                )
            })
    }

    fn render_overlay(
        &self,
        window: &Window,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let overlay = self.fm.overlay.as_ref()?;
        let cur_path = self.fm.current_path();
        let prefs = self.fm.prefs_for(&cur_path);

        let content = match overlay {
            FmOverlay::ProfileEditorModal(state) => {
                let kind_label = match state.kind {
                    AgentKind::Claude => "Claude Code",
                    AgentKind::Codex => "Codex",
                    AgentKind::Pi => "Pi",
                };
                let permission_label = match state.permission_mode {
                    PermissionMode::Manual => "手动审批",
                    PermissionMode::AcceptEdits => "自动接受编辑",
                    PermissionMode::ReadOnly => "只读",
                };
                let title = if state.profile_id.is_some() {
                    "编辑 Agent 模板"
                } else {
                    "新增 Agent 模板"
                };
                dialog_surface(DIALOG_W, &palette)
                    .p(px(S_20))
                    .gap(px(S_12))
                    .child(
                        div()
                            .text_size(px(FS_15))
                            .font_weight(FW_STRONG)
                            .text_color(palette.text())
                            .child(title),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(S_8))
                            .child(
                                button(
                                    "profiledlg-kind",
                                    format!("类型：{kind_label}"),
                                    None,
                                    ButtonVariant::Standard,
                                    ButtonSize::Small,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        if let Some(FmOverlay::ProfileEditorModal(state)) =
                                            &mut this.fm.overlay
                                        {
                                            state.kind = match state.kind {
                                                AgentKind::Claude => AgentKind::Codex,
                                                AgentKind::Codex => AgentKind::Pi,
                                                AgentKind::Pi => AgentKind::Claude,
                                            };
                                        }
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                button(
                                    "profiledlg-perm",
                                    format!("权限：{permission_label}"),
                                    None,
                                    ButtonVariant::Standard,
                                    ButtonSize::Small,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        if let Some(FmOverlay::ProfileEditorModal(state)) =
                                            &mut this.fm.overlay
                                        {
                                            state.permission_mode = match state.permission_mode {
                                                PermissionMode::Manual => {
                                                    PermissionMode::AcceptEdits
                                                }
                                                PermissionMode::AcceptEdits => {
                                                    PermissionMode::ReadOnly
                                                }
                                                PermissionMode::ReadOnly => PermissionMode::Manual,
                                            };
                                        }
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .child(profile_field_row(
                        0,
                        "名称",
                        &state.name,
                        state.focus,
                        &palette,
                        window,
                        cx,
                    ))
                    .child(profile_field_row(
                        1,
                        "可执行文件",
                        &state.executable,
                        state.focus,
                        &palette,
                        window,
                        cx,
                    ))
                    .child(profile_field_row(
                        2,
                        "默认模型（可选）",
                        &state.model,
                        state.focus,
                        &palette,
                        window,
                        cx,
                    ))
                    .child(profile_field_row(
                        3,
                        "附加参数（空格分隔，可选）",
                        &state.extra_args,
                        state.focus,
                        &palette,
                        window,
                        cx,
                    ))
                    .when_some(state.error.clone(), |el, msg| {
                        el.child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.danger)
                                .child(msg),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(S_8))
                            .child(
                                button(
                                    "profiledlg-cancel",
                                    "取消",
                                    None,
                                    ButtonVariant::Standard,
                                    ButtonSize::Regular,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.fm.overlay = None;
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                button(
                                    "profiledlg-save",
                                    "保存",
                                    None,
                                    ButtonVariant::Primary,
                                    ButtonSize::Regular,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.save_profile_editor(cx);
                                    },
                                )),
                            ),
                    )
                    .into_any_element()
            }
            FmOverlay::ConfirmSessionAction {
                project_id,
                session_id,
                action,
            } => {
                let (pid, sid, act) = (*project_id, *session_id, *action);
                let (title, desc) = match act {
                    SessionConfirmAction::Archive => (
                        "归档运行中的会话",
                        "该会话正在运行，将先终止当前进程，再归档会话。",
                    ),
                    SessionConfirmAction::Delete => (
                        "删除运行中的会话",
                        "该会话正在运行，将先终止当前进程，再删除会话。",
                    ),
                };
                dialog_surface(380.0, &palette)
                    .p(px(S_20))
                    .gap(px(S_16))
                    .child(
                        div()
                            .text_size(px(FS_15))
                            .font_weight(FW_STRONG)
                            .text_color(palette.text())
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(FS_13))
                            .text_color(palette.text_muted())
                            .child(desc),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(S_8))
                            .child(
                                button(
                                    "csa-cancel",
                                    "取消",
                                    None,
                                    ButtonVariant::Standard,
                                    ButtonSize::Regular,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.fm.overlay = None;
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                button(
                                    "csa-confirm",
                                    "确认",
                                    None,
                                    ButtonVariant::Primary,
                                    ButtonSize::Regular,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.fm.overlay = None;
                                        this.fm.menu_anchor = None;
                                        match act {
                                            SessionConfirmAction::Archive => {
                                                this.apply_session_archive(pid, sid)
                                            }
                                            SessionConfirmAction::Delete => {
                                                this.apply_session_delete(pid, sid)
                                            }
                                        }
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .into_any_element()
            }
            FmOverlay::ShortcutsHelp => {
                let rows = [
                    ("Ctrl+K", "打开前往/命令面板"),
                    ("Ctrl+Shift+P", "直接打开命令面板"),
                    ("Ctrl+B", "折叠 / 展开侧栏"),
                    ("Ctrl+H", "显示 / 隐藏隐藏项"),
                    ("Ctrl+W", "关闭当前标签"),
                    ("Ctrl+Z", "撤销上一步界面操作"),
                    ("Space", "快速预览选中文件"),
                    ("Enter / Shift+Enter", "发送消息 / 输入框换行"),
                    ("Ctrl+Enter", "分屏模式下广播到全部会话"),
                    ("@", "输入框内触发项目路径补全"),
                    ("Esc", "关闭弹窗/菜单或取消输入"),
                ];
                dialog_surface(DIALOG_W, &palette)
                    .p(px(S_20))
                    .gap(px(S_12))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(FS_15))
                                    .font_weight(FW_STRONG)
                                    .text_color(palette.text())
                                    .child("快捷键帮助"),
                            )
                            .child(
                                icon_button(
                                    "shortcuts-close",
                                    LucideIcon::X,
                                    IconButtonSize::Compact,
                                    false,
                                    true,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.fm.overlay = None;
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .children(rows.into_iter().map(|(keys, desc)| {
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(S_12))
                            .child(
                                div()
                                    .text_size(px(FS_13))
                                    .text_color(palette.text_muted())
                                    .child(desc),
                            )
                            .child(keycap(keys, &palette))
                    }))
                    .into_any_element()
            }
            FmOverlay::PathMentionMenu {
                entries, selected, ..
            } => {
                let rows: Vec<AnyElement> = entries
                    .iter()
                    .enumerate()
                    .map(|(idx, entry)| {
                        let entry_for_click = entry.clone();
                        menu_row(
                            format!("mention-opt-{idx}"),
                            entry.clone(),
                            Some(LucideIcon::FileText),
                            idx == *selected,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(FmOverlay::PathMentionMenu {
                                target, start_byte, ..
                            }) = this.fm.overlay.take()
                            {
                                this.apply_mention(target, start_byte, &entry_for_click);
                            }
                            cx.notify();
                        }))
                        .into_any_element()
                    })
                    .collect();
                menu_surface(320.0, &palette)
                    .child(
                        div()
                            .px(px(S_8))
                            .py(px(S_4))
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child("提及项目文件路径"),
                    )
                    .children(rows)
                    .into_any_element()
            }
            FmOverlay::ForwardToSessionMenu { text } => {
                let text = text.clone();
                let active_key = self.fm.active_tab().chat_key().to_owned();
                let mut targets: Vec<(u64, u64, String)> = Vec::new();
                for project in &self.fm.host_projects {
                    if project.archived {
                        continue;
                    }
                    for session in &project.sessions {
                        if session.archived {
                            continue;
                        }
                        let key = FmState::session_chat_key(
                            &project.name,
                            &session.title,
                            session.db_session_id.as_ref(),
                        );
                        if key == active_key {
                            continue;
                        }
                        targets.push((
                            project.id,
                            session.id,
                            format!("{} · {}", session.title, project.name),
                        ));
                    }
                }
                let rows: Vec<AnyElement> = if targets.is_empty() {
                    vec![div()
                        .px(px(S_12))
                        .py(px(S_8))
                        .text_size(px(FS_13))
                        .text_color(palette.text_subtle())
                        .child("暂无可转发的其他会话")
                        .into_any_element()]
                } else {
                    targets
                        .into_iter()
                        .take(20)
                        .enumerate()
                        .map(|(idx, (pid, sid, label))| {
                            let text_for_click = text.clone();
                            menu_row(
                                format!("forward-opt-{idx}"),
                                label,
                                Some(LucideIcon::MessageSquare),
                                false,
                                None,
                                &palette,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.forward_text_to_session(pid, sid, text_for_click.clone(), cx);
                            }))
                            .into_any_element()
                        })
                        .collect()
                };
                menu_surface(300.0, &palette)
                    .child(
                        div()
                            .px(px(S_8))
                            .py(px(S_4))
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child("发送到另一会话（仅注入输入框）"),
                    )
                    .children(rows)
                    .into_any_element()
            }
            FmOverlay::NewChatAttachMenu => render_attach_menu(&palette, cx),
            FmOverlay::NewChatApprovalMenu => render_approval_menu(&self.fm, &palette, cx),
            FmOverlay::NewChatModelMenu => render_model_menu(&self.fm, &palette, cx),
            FmOverlay::NewChatProfileMenu => render_profile_menu(&self.fm, &palette, cx),
            FmOverlay::NewChatHostMenu => render_host_menu(&self.fm, &palette, cx),
            FmOverlay::NewChatProjectMenu => render_project_menu(&self.fm, window, &palette, cx),
            FmOverlay::ChatGitMenu => render_git_menu(&self.fm, window, &palette, cx),
            FmOverlay::ChatSpeedMenu => render_speed_menu(&self.fm, &palette),
            FmOverlay::ChatContextMenu => render_context_menu(&self.fm, &palette, cx),
            FmOverlay::RightPanelNewTabMenu => render_new_tab_menu(&palette, cx),
            FmOverlay::LayoutMenu => menu_surface(204.0, &palette)
                .child(
                    div()
                        .px(px(S_8))
                        .py(px(S_4))
                        .text_size(px(FS_12))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text_subtle())
                        .child("标签栏位置"),
                )
                .child(
                    div()
                        .px(px(S_8))
                        .py(px(S_4))
                        .child(render_tab_strip_layout_choices(
                            "pop-tab-place",
                            self.fm.settings.tab_strip_place,
                            &palette,
                            cx,
                        )),
                )
                .into_any_element(),
            FmOverlay::HostSortMenu { host } => {
                let current_mode = self.fm.host_sort_mode(*host);
                let host = *host;
                menu_surface(216.0, &palette)
                    .child(
                        div()
                            .px(px(S_8))
                            .py(px(S_4))
                            .text_size(px(FS_12))
                            .font_weight(FW_STRONG)
                            .text_color(palette.text_subtle())
                            .child(format!("{} · 项目排序", host.label())),
                    )
                    .children(
                        [ProjectSortMode::Recent, ProjectSortMode::Manual]
                            .into_iter()
                            .map(|mode| {
                                menu_row(
                                    format!("host-sort-opt-{}", mode.label()),
                                    mode.label(),
                                    Some(match mode {
                                        ProjectSortMode::Recent => LucideIcon::ArrowUpDown,
                                        ProjectSortMode::Manual => LucideIcon::GripVertical,
                                    }),
                                    current_mode == mode,
                                    None,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.fm.set_host_sort_mode(host, mode);
                                        this.fm.overlay = None;
                                        cx.notify();
                                    },
                                ))
                            }),
                    )
                    .into_any_element()
            }
            FmOverlay::ProjectMenu {
                project_id,
                sort_submenu_open,
            } => {
                let pid = *project_id;
                let submenu_open = *sort_submenu_open;
                let proj = self.fm.host_project_by_id(pid).cloned();
                let (pinned_local, show_archived, session_sort, proj_name, proj_path) = proj
                    .map(|p| {
                        (
                            p.pinned_local,
                            p.show_archived_sessions,
                            p.session_sort,
                            p.name,
                            p.path,
                        )
                    })
                    .unwrap_or((
                        false,
                        false,
                        SessionSortMode::RecentActive,
                        String::new(),
                        String::new(),
                    ));
                let main_menu = menu_surface(208.0, &palette)
                    .child(
                        menu_row(
                            "pm-new-session",
                            "新建会话",
                            Some(LucideIcon::Plus),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.open_new_chat_tab(Some(pid));
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "pm-open-folder",
                            "打开项目目录",
                            Some(LucideIcon::Folder),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.open_folder_tab(proj_path.clone());
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "pm-edit",
                            "编辑项目",
                            Some(LucideIcon::Pencil),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let mut input = TextFieldState::new("输入新的项目名称");
                            input.set_max_chars(32);
                            input.set_value(proj_name.clone());
                            this.fm.overlay = Some(FmOverlay::RenameProjectModal {
                                project_id: pid,
                                input,
                            });
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "pm-pin-local",
                            if pinned_local {
                                "取消置顶项目"
                            } else {
                                "置顶项目"
                            },
                            Some(LucideIcon::Pin),
                            pinned_local,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.toggle_project_pin_local(pid);
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        div()
                            .id("pm-sort-row")
                            .h(px(30.0))
                            .px(px(S_8))
                            .rounded(px(8.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(S_8))
                            .bg(if submenu_open {
                                palette.wash_strong()
                            } else {
                                palette.clear().into()
                            })
                            .text_size(px(FS_14))
                            .text_color(if submenu_open {
                                palette.text()
                            } else {
                                palette.text_muted()
                            })
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.wash()).text_color(palette.text()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.fm.overlay = Some(FmOverlay::ProjectMenu {
                                    project_id: pid,
                                    sort_submenu_open: !submenu_open,
                                });
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(S_8))
                                    .child(icon(
                                        LucideIcon::ArrowUpDown,
                                        14.0,
                                        palette.text_subtle(),
                                    ))
                                    .child("排序方式"),
                            )
                            .child(icon(LucideIcon::ChevronRight, 13.0, palette.text_subtle())),
                    )
                    .child(
                        menu_row(
                            "pm-show-archived",
                            "显示已归档",
                            Some(if show_archived {
                                LucideIcon::SquareCheck
                            } else {
                                LucideIcon::Square
                            }),
                            show_archived,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.toggle_project_show_archived(pid);
                            cx.notify();
                        })),
                    )
                    .child(div().h(px(1.0)).my(px(S_4)).bg(palette.line()))
                    .child(
                        menu_row(
                            "pm-archive",
                            "归档项目",
                            Some(LucideIcon::Archive),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.archive_host_project(pid);
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "pm-remove",
                            "移出项目",
                            Some(LucideIcon::Trash),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.delete_project_persisted(pid);
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            cx.notify();
                        })),
                    );

                div()
                    .flex()
                    .items_start()
                    .gap(px(S_4))
                    .child(main_menu)
                    .when(submenu_open, |el| {
                        el.child(
                            div()
                                .mt(px(90.0))
                                .child(menu_surface(168.0, &palette).children(
                                    SessionSortMode::ALL.into_iter().map(|mode| {
                                        menu_row(
                                            format!("pm-sort-opt-{}", mode.label()),
                                            mode.label(),
                                            None,
                                            session_sort == mode,
                                            None,
                                            &palette,
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.fm.set_project_session_sort(pid, mode);
                                                this.fm.overlay = None;
                                                this.fm.menu_anchor = None;
                                                cx.notify();
                                            }),
                                        )
                                    }),
                                )),
                        )
                    })
                    .into_any_element()
            }
            FmOverlay::SessionMenu {
                project_id,
                session_id,
            } => {
                let (pid, sid) = (*project_id, *session_id);
                let sess = self
                    .fm
                    .host_project_by_id(pid)
                    .and_then(|p| p.sessions.iter().find(|s| s.id == sid))
                    .cloned();
                let proj_name_tab = self
                    .fm
                    .host_project_by_id(pid)
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                let sess_title_tab = sess.as_ref().map(|s| s.title.clone()).unwrap_or_default();
                let sess_agent_tab = sess.as_ref().map(|s| s.agent.clone()).unwrap_or_default();
                let sess_db_id_tab = sess.as_ref().and_then(|s| s.db_session_id.clone());
                let (pinned, archived, title) = sess
                    .map(|s| (s.pinned, s.archived, s.title))
                    .unwrap_or((false, false, String::new()));
                menu_surface(196.0, &palette)
                    .child(
                        menu_row(
                            "sm-pin",
                            if pinned {
                                "取消置顶"
                            } else {
                                "置顶会话"
                            },
                            Some(LucideIcon::Pin),
                            pinned,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_session_pin_persisted(pid, sid);
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "sm-rename",
                            "重命名",
                            Some(LucideIcon::Pencil),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let mut input = TextFieldState::new("输入新的会话标题");
                            input.set_value(title.clone());
                            this.fm.overlay = Some(FmOverlay::RenameSessionModal {
                                project_id: pid,
                                session_id: sid,
                                input,
                            });
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "sm-split",
                            "在右侧分屏打开",
                            Some(LucideIcon::Columns2),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let left_id = this.fm.active_tab().id;
                            let prev_panes = this.fm.tiled_panes.clone();
                            let prev_ratios = this.fm.pane_ratios.clone();
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            if let Some(db_id) = sess_db_id_tab.clone() {
                                this.open_persisted_session(
                                    &proj_name_tab,
                                    &sess_title_tab,
                                    &sess_agent_tab,
                                    &db_id,
                                    cx,
                                );
                            } else {
                                this.fm.open_session_tab(
                                    &proj_name_tab,
                                    &sess_title_tab,
                                    &sess_agent_tab,
                                );
                                this.nav_open_spring.snap_to(0.0);
                                this.spawn_git_probe_if_needed(cx);
                            }
                            let new_tab_id = this.fm.active_tab().id;
                            if prev_panes.len() >= 2 {
                                this.fm.tiled_panes = prev_panes;
                                this.fm.pane_ratios = prev_ratios;
                                this.fm.add_pane_tab(new_tab_id);
                            } else {
                                this.fm.start_split_with(left_id, new_tab_id);
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "sm-archive",
                            if archived {
                                "取消归档"
                            } else {
                                "归档会话"
                            },
                            Some(LucideIcon::Archive),
                            archived,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.request_session_archive(pid, sid, cx);
                        })),
                    )
                    .child(
                        menu_row(
                            "sm-delete",
                            "删除会话",
                            Some(LucideIcon::Trash),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.request_session_delete(pid, sid, cx);
                        })),
                    )
                    .into_any_element()
            }
            FmOverlay::RenameSessionModal { input, .. } => dialog_surface(380.0, &palette)
                .p(px(S_20))
                .gap(px(S_16))
                .child(
                    div()
                        .text_size(px(FS_15))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child("重命名会话"),
                )
                .child(input.render_box(&palette, true, window, cx))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(S_8))
                        .child(
                            button(
                                "rs-cancel",
                                "取消",
                                None,
                                ButtonVariant::Standard,
                                ButtonSize::Regular,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.overlay = None;
                                cx.notify();
                            })),
                        )
                        .child(
                            button(
                                "rs-ok",
                                "保存",
                                None,
                                ButtonVariant::Primary,
                                ButtonSize::Regular,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(FmOverlay::RenameSessionModal {
                                    project_id,
                                    session_id,
                                    input,
                                }) = this.fm.overlay.take()
                                {
                                    this.rename_session_persisted(
                                        project_id,
                                        session_id,
                                        input.value,
                                    );
                                    cx.notify();
                                }
                            })),
                        ),
                )
                .into_any_element(),
            FmOverlay::AddProjectModal { host, input } => dialog_surface(DIALOG_W, &palette)
                .p(px(S_20))
                .gap(px(S_16))
                .child(
                    div()
                        .text_size(px(FS_15))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child(format!("打开项目 · {}", host.label())),
                )
                .child(input.render_box(&palette, true, window, cx))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(S_8))
                        .child(
                            button(
                                "ap-cancel",
                                "取消",
                                None,
                                ButtonVariant::Standard,
                                ButtonSize::Regular,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.overlay = None;
                                cx.notify();
                            })),
                        )
                        .child(
                            button(
                                "ap-ok",
                                "添加项目",
                                None,
                                ButtonVariant::Primary,
                                ButtonSize::Regular,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(FmOverlay::AddProjectModal { host, input }) =
                                    this.fm.overlay.take()
                                {
                                    this.add_project_persisted(host, input.value);
                                    cx.notify();
                                }
                            })),
                        ),
                )
                .into_any_element(),
            FmOverlay::RenameProjectModal { input, .. } => dialog_surface(380.0, &palette)
                .p(px(S_20))
                .gap(px(S_16))
                .child(
                    div()
                        .text_size(px(FS_15))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child("重命名项目"),
                )
                .child(input.render_box(&palette, true, window, cx))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(S_8))
                        .child(
                            button(
                                "rp-cancel",
                                "取消",
                                None,
                                ButtonVariant::Standard,
                                ButtonSize::Regular,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.overlay = None;
                                cx.notify();
                            })),
                        )
                        .child(
                            button(
                                "rp-ok",
                                "保存",
                                None,
                                ButtonVariant::Primary,
                                ButtonSize::Regular,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(FmOverlay::RenameProjectModal { project_id, input }) =
                                    this.fm.overlay.take()
                                {
                                    this.rename_project_persisted(project_id, input.value);
                                    cx.notify();
                                }
                            })),
                        ),
                )
                .into_any_element(),
            FmOverlay::SortMenu => menu_surface(216.0, &palette)
                .children(
                    [
                        SortField::Name,
                        SortField::Modified,
                        SortField::Kind,
                        SortField::Size,
                    ]
                    .into_iter()
                    .map(|f| {
                        let active = prefs.sort_field == f;
                        menu_row(
                            format!("sort-opt-{}", f.label()),
                            format!("按{}排序", f.label()),
                            None,
                            active,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_sort(f, cx);
                            this.fm.overlay = None;
                            cx.notify();
                        }))
                    }),
                )
                .into_any_element(),
            FmOverlay::ViewMenu => menu_surface(216.0, &palette)
                .children(
                    [
                        (ViewMode::Details, LucideIcon::List),
                        (ViewMode::Compact, LucideIcon::TextAlignJustify),
                        (ViewMode::Grid, LucideIcon::LayoutGrid),
                        (ViewMode::Columns, LucideIcon::Columns3),
                        (ViewMode::Tiles, LucideIcon::LayoutList),
                    ]
                    .into_iter()
                    .map(|(m, glyph)| {
                        menu_row(
                            format!("vm-{}", m.label()),
                            m.label(),
                            Some(glyph),
                            prefs.view == m,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_view(m, cx);
                            this.fm.overlay = None;
                            cx.notify();
                        }))
                    }),
                )
                .into_any_element(),
            FmOverlay::SearchOptions => menu_surface(256.0, &palette)
                .child(
                    div()
                        .px(px(S_8))
                        .py(px(S_4))
                        .text_size(px(FS_12))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text_subtle())
                        .child("搜索选项"),
                )
                .child(
                    menu_row(
                        "so-sub",
                        "包含所有子位置",
                        Some(if self.fm.search_include_subfolders {
                            LucideIcon::SquareCheck
                        } else {
                            LucideIcon::Square
                        }),
                        self.fm.search_include_subfolders,
                        None,
                        &palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.search_include_subfolders = !this.fm.search_include_subfolders;
                        cx.notify();
                    })),
                )
                .child(
                    menu_row(
                        "so-dir",
                        "仅显示文件夹",
                        Some(if self.fm.search_folders_only {
                            LucideIcon::SquareCheck
                        } else {
                            LucideIcon::Square
                        }),
                        self.fm.search_folders_only,
                        None,
                        &palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.search_folders_only = !this.fm.search_folders_only;
                        cx.notify();
                    })),
                )
                .into_any_element(),
            FmOverlay::FileEntryMenu { entry, .. } => {
                let entry = entry.clone();
                let entry_name = entry.name.clone();
                let full_path = entry.full_path();
                let open_label = if entry.is_dir {
                    "打开目录"
                } else {
                    "快速预览"
                };
                let entry_for_open = entry.clone();
                let path_for_copy = full_path.clone();
                let path_for_files = full_path.clone();
                let path_for_term = full_path.clone();
                menu_surface(244.0, &palette)
                    .child(
                        div()
                            .px(px(S_8))
                            .py(px(S_4))
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .truncate()
                            .child(entry_name),
                    )
                    .child(
                        menu_row(
                            "fctx-open",
                            open_label,
                            Some(LucideIcon::FileText),
                            false,
                            Some("Enter"),
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            this.open_entry(entry_for_open.clone(), cx);
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "fctx-copy",
                            "复制路径",
                            Some(LucideIcon::ClipboardPaste),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            this.copy_path_to_clipboard(path_for_copy.clone(), cx);
                        })),
                    )
                    .child(
                        menu_row(
                            "fctx-right-files",
                            "在右侧文件面板打开",
                            Some(LucideIcon::PanelRight),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            this.open_path_in_right_files(path_for_files.clone(), cx);
                        })),
                    )
                    .child(
                        menu_row(
                            "fctx-right-term",
                            "在右侧终端打开目录",
                            Some(LucideIcon::Terminal),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            this.open_path_in_right_terminal(path_for_term.clone(), cx);
                        })),
                    )
                    .child(
                        menu_row(
                            "fctx-refresh",
                            "刷新",
                            Some(LucideIcon::RefreshCw),
                            false,
                            Some("F5"),
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            this.refresh_active_file_workspace(cx);
                        })),
                    )
                    .into_any_element()
            }
            FmOverlay::CommandPalette { input, selected } => {
                let candidates = self.fm.palette_candidates(&input.value);
                let is_cmd = input.value.trim_start().starts_with('>');
                dialog_surface(DIALOG_W_WIDE, &palette)
                    .p(px(S_12))
                    .gap(px(S_8))
                    .child(input.render_box(&palette, true, window, cx))
                    .child(div().flex().flex_col().gap(px(S_2)).children(
                        candidates.into_iter().enumerate().map(|(i, item)| {
                            let target = item.target.clone();
                            let active = i == *selected;
                            menu_row(
                                format!("pal-item-{i}"),
                                item.label,
                                Some(if is_cmd {
                                    LucideIcon::Settings
                                } else {
                                    LucideIcon::FolderCode
                                }),
                                active,
                                Some(item.hint),
                                &palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.run_palette_target(target.clone(), cx);
                                },
                            ))
                        }),
                    ))
                    .child(
                        div()
                            .pt(px(S_4))
                            .border_t_1()
                            .border_color(palette.line())
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child("输入 > 切换命令模式")
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(S_6))
                                    .child(keycap("Enter", &palette))
                                    .child("打开")
                                    .child(keycap("Esc", &palette))
                                    .child("关闭"),
                            ),
                    )
                    .into_any_element()
            }
            FmOverlay::QuickPreview { entry, preview } => {
                let is_image = entry
                    .name
                    .rsplit_once('.')
                    .map(|(_, ext)| {
                        matches!(
                            ext.to_ascii_lowercase().as_str(),
                            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp"
                        )
                    })
                    .unwrap_or(false);
                let image_path = PathBuf::from(entry.full_path());
                dialog_surface(DIALOG_W, &palette)
                    .p(px(S_20))
                    .gap(px(S_16))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(FS_15))
                                    .font_weight(FW_STRONG)
                                    .text_color(palette.text())
                                    .child(format!("快速预览 · {}", entry.name)),
                            )
                            .child(
                                icon_button(
                                    "qp-close",
                                    LucideIcon::X,
                                    IconButtonSize::Compact,
                                    false,
                                    true,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.fm.overlay = None;
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .child(
                        div()
                            .py(px(S_20))
                            .rounded(px(R_8))
                            .bg(palette.surface())
                            .border_1()
                            .border_color(palette.line())
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(render_entry_icon(entry, &palette, 64.0)),
                    )
                    .child(
                        div()
                            .text_size(px(FS_14))
                            .text_color(palette.text_muted())
                            .child(entry.summary.clone()),
                    )
                    .when(is_image, |el| {
                        el.child(
                            div()
                                .w_full()
                                .max_h(px(300.0))
                                .rounded(px(R_8))
                                .bg(palette.surface())
                                .border_1()
                                .border_color(palette.line())
                                .p(px(S_8))
                                .flex()
                                .items_center()
                                .justify_center()
                                .overflow_hidden()
                                .child(img(image_path.clone()).max_w(px(440.0)).max_h(px(280.0))),
                        )
                    })
                    .when(!is_image, |el| {
                        el.when_some(preview.clone(), |el, text| {
                            el.child(
                                div()
                                    .id("quick-preview-scroll")
                                    .max_h(px(260.0))
                                    .w_full()
                                    .overflow_y_scroll()
                                    .p(px(S_12))
                                    .rounded(px(R_8))
                                    .bg(palette.wash())
                                    .border_1()
                                    .border_color(palette.line())
                                    .mono_font()
                                    .text_size(px(FS_12))
                                    .line_height(px(18.0))
                                    .text_color(palette.text())
                                    .child(text),
                            )
                        })
                        .when(preview.is_none() && !entry.is_dir, |el| {
                            el.child(
                                div()
                                    .text_size(px(FS_12))
                                    .text_color(palette.text_subtle())
                                    .child("二进制文件或超过 64KB，不提供文本预览"),
                            )
                        })
                    })
                    .into_any_element()
            }
            FmOverlay::NewFolderModal { input } => dialog_surface(380.0, &palette)
                .p(px(S_20))
                .gap(px(S_16))
                .child(
                    div()
                        .text_size(px(FS_15))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child("新建文件夹"),
                )
                .child(input.render_box(&palette, true, window, cx))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(S_8))
                        .child(
                            button(
                                "nf-cancel",
                                "取消",
                                None,
                                ButtonVariant::Standard,
                                ButtonSize::Regular,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.overlay = None;
                                cx.notify();
                            })),
                        )
                        .child(
                            button(
                                "nf-ok",
                                "创建",
                                None,
                                ButtonVariant::Primary,
                                ButtonSize::Regular,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(FmOverlay::NewFolderModal { input }) =
                                    this.fm.overlay.take()
                                {
                                    this.fm.create_folder(Some(input.value));
                                    cx.notify();
                                }
                            })),
                        ),
                )
                .into_any_element(),
        };

        let menu_size: Option<(f32, f32)> = match overlay {
            FmOverlay::HostSortMenu { .. } => Some((216.0, 96.0)),
            FmOverlay::ProjectMenu {
                sort_submenu_open: true,
                ..
            } => Some((384.0, 264.0)),
            FmOverlay::ProjectMenu { .. } => Some((208.0, 264.0)),
            FmOverlay::SessionMenu { .. } => Some((196.0, 168.0)),
            FmOverlay::SortMenu => Some((216.0, 132.0)),
            FmOverlay::ViewMenu => Some((216.0, 162.0)),
            FmOverlay::LayoutMenu => Some((204.0, 128.0)),
            FmOverlay::NewChatAttachMenu => Some((356.0, 224.0)),
            FmOverlay::PathMentionMenu { entries, .. } => {
                Some((320.0, 42.0 + (entries.len().min(8) as f32 * 30.0)))
            }
            FmOverlay::NewChatApprovalMenu => Some((356.0, 326.0)),
            FmOverlay::NewChatModelMenu => Some((452.0, 396.0)),
            FmOverlay::NewChatProfileMenu => Some((316.0, 252.0)),
            FmOverlay::NewChatHostMenu => Some((272.0, 114.0)),
            FmOverlay::NewChatProjectMenu => Some((296.0, 260.0)),
            FmOverlay::ChatGitMenu => Some((300.0, 290.0)),
            FmOverlay::ChatSpeedMenu => Some((308.0, 314.0)),
            FmOverlay::RightPanelNewTabMenu => Some((252.0, 356.0)),
            FmOverlay::ChatContextMenu => {
                let key = self.fm.active_tab().chat_key().to_owned();
                let detail_open = self
                    .fm
                    .chat_threads
                    .get(&key)
                    .is_some_and(|t| t.context_detail_open);
                Some((348.0, if detail_open { 422.0 } else { 306.0 }))
            }
            FmOverlay::SearchOptions => Some((256.0, 98.0)),
            FmOverlay::FileEntryMenu { .. } => Some((244.0, 214.0)),
            _ => None,
        };

        if let Some(size) = menu_size {
            let vp = window.viewport_size();
            let vp_size = (f32::from(vp.width), f32::from(vp.height));
            let anchor = self.fm.menu_anchor.unwrap_or((240.0, 120.0));
            let composer_spec = match overlay {
                FmOverlay::NewChatAttachMenu | FmOverlay::PathMentionMenu { .. } => {
                    Some((PopoverAlign::Left, PopoverBaseline::InnerBarTop))
                }
                FmOverlay::NewChatApprovalMenu | FmOverlay::NewChatProfileMenu => {
                    Some((PopoverAlign::AnchorClamped, PopoverBaseline::InnerBarTop))
                }
                FmOverlay::NewChatModelMenu => {
                    Some((PopoverAlign::Right, PopoverBaseline::InnerBarTop))
                }
                FmOverlay::NewChatHostMenu => {
                    Some((PopoverAlign::Left, PopoverBaseline::CardBottom))
                }
                FmOverlay::ChatSpeedMenu | FmOverlay::ChatContextMenu => {
                    Some((PopoverAlign::Right, PopoverBaseline::CardBottom))
                }
                FmOverlay::ChatGitMenu => {
                    Some((PopoverAlign::AnchorClamped, PopoverBaseline::CardBottom))
                }
                FmOverlay::NewChatProjectMenu => {
                    // 只有从底部托盘点开的「项目」按钮才向上锚定；右上角图标按钮仍向下弹出
                    if let Some(comp) = self.composer_probes.tray.get() {
                        if anchor.1 >= comp[1] - 8.0 {
                            Some((PopoverAlign::AnchorClamped, PopoverBaseline::CardBottom))
                        } else {
                            None
                        }
                    } else if self.fm.active_tab().agent.is_some() {
                        Some((PopoverAlign::AnchorClamped, PopoverBaseline::CardBottom))
                    } else {
                        None
                    }
                }
                _ => None,
            };

            let positioned = if let (Some((align, baseline)), Some(comp)) =
                (composer_spec, self.composer_probes.tray.get())
            {
                let card_bottom = self
                    .composer_probes
                    .card_bottom
                    .get()
                    .unwrap_or(comp[3] - 42.0);
                let inner_bar_top = self
                    .composer_probes
                    .inner_bar_top
                    .get()
                    .unwrap_or(card_bottom - 40.0);
                let baseline_y = match baseline {
                    PopoverBaseline::InnerBarTop => inner_bar_top,
                    PopoverBaseline::CardBottom => card_bottom,
                };
                let (lx, bottom) =
                    composer_popover_pos(comp, baseline_y, anchor.0, size.0, vp_size, align);
                div()
                    .absolute()
                    .left(px(lx))
                    .bottom(px(bottom))
                    .rounded(px(R_12))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(content)
            } else {
                let prefer_above_right = matches!(
                    overlay,
                    FmOverlay::NewChatModelMenu
                        | FmOverlay::ChatSpeedMenu
                        | FmOverlay::ChatContextMenu
                );
                let prefer_above = matches!(
                    overlay,
                    FmOverlay::NewChatAttachMenu
                        | FmOverlay::PathMentionMenu { .. }
                        | FmOverlay::NewChatApprovalMenu
                        | FmOverlay::NewChatProfileMenu
                        | FmOverlay::NewChatHostMenu
                        | FmOverlay::ChatGitMenu
                ) || (matches!(overlay, FmOverlay::NewChatProjectMenu)
                    && self.fm.active_tab().agent.is_some());
                let (mx, my) = if prefer_above_right {
                    clamp_menu_pos_above_right(anchor, size, vp_size)
                } else if prefer_above {
                    clamp_menu_pos_above(anchor, size, vp_size)
                } else {
                    clamp_menu_pos(anchor, size, vp_size)
                };
                div()
                    .absolute()
                    .left(px(mx))
                    .top(px(my))
                    .rounded(px(R_12))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(content)
            };

            return Some(
                div()
                    .id("popover-backdrop")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            cx.notify();
                        }),
                    )
                    .child(fade_in(positioned, "popover-fade-in", MENU)),
            );
        }

        let is_palette = matches!(overlay, FmOverlay::CommandPalette { .. });
        Some(
            div()
                .id("overlay-backdrop")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .when(is_palette, |el| el.justify_start().pt(px(96.0)))
                .when(!is_palette, |el| el.justify_center())
                .bg(if is_palette {
                    palette.scrim()
                } else {
                    palette.veil()
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.fm.overlay = None;
                        this.fm.menu_anchor = None;
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .rounded(px(R_12))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(content),
                ),
        )
    }
    fn effective_sidebar_w(&self, window: &Window) -> f32 {
        if self.fm.sidebar_collapsed {
            RAIL_W
        } else {
            let max_w = sidebar_max_width(
                f32::from(window.viewport_size().width),
                self.fm.right_panel.open,
            );
            self.sidebar_width.clamp(SIDEBAR_MIN_W, max_w)
        }
    }

    fn chat_area_width(&self, window: &Window) -> f32 {
        let sidebar_w = self.effective_sidebar_w(window);
        (f32::from(window.viewport_size().width) - sidebar_w - PAPER_GAP).max(0.0)
    }

    /// 切换聚焦会话时保存/恢复该会话独立的滚动句柄与弹簧状态。
    fn ensure_active_chat_scroll(&mut self, key: &str) {
        if self.chat_scroll_tab_key == key {
            return;
        }
        let old_key = std::mem::take(&mut self.chat_scroll_tab_key);
        if !old_key.is_empty() && old_key != key {
            let handle = std::mem::replace(&mut self.chat_scroll, ScrollHandle::new());
            let spring = std::mem::replace(
                &mut self.chat_scroll_spring,
                SpringValue::new(0.0, SpringSpec::SCROLL),
            );
            self.pane_scroll_handles.insert(old_key.clone(), handle);
            self.pane_scroll_springs.insert(old_key, spring);
        }
        self.chat_scroll = self.pane_scroll_handles.remove(key).unwrap_or_default();
        self.chat_scroll_spring = self
            .pane_scroll_springs
            .remove(key)
            .unwrap_or_else(|| SpringValue::new(0.0, SpringSpec::SCROLL));
        self.chat_scroll_tab_key = key.to_owned();
    }

    pub(crate) fn scroll_tab_to_item(&mut self, key: &str, item_idx: usize) {
        if self.chat_scroll_tab_key == key {
            self.chat_scroll.scroll_to_item(item_idx);
        } else if let Some(handle) = self.pane_scroll_handles.get(key) {
            handle.scroll_to_item(item_idx);
        }
    }

    /// 左侧栏右缘拖动条（绝对定位贴边，零偏移；低于最小阈值拖动自动收起为图标轨）。
    fn render_sidebar_splitter(
        &self,
        absolute_edge: bool,
        cur_w: f32,
        palette: &FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let dragging = self.sidebar_drag.is_some();
        let line_hover = palette.line_strong();
        let pill = div()
            .w(px(2.0))
            .h(px(if dragging { 56.0 } else { 36.0 }))
            .rounded_full()
            .when(dragging, |el| el.bg(palette.signal()))
            .when(!dragging, |el| {
                el.group_hover("sb-splitter", move |s| s.bg(line_hover))
            });

        div()
            .id("sidebar-splitter")
            .group("sb-splitter")
            .when(absolute_edge, |el| el.absolute().top_0().right_0())
            .w(px(SIDEBAR_SPLITTER_W))
            .h_full()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .cursor_col_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    this.right_panel_drag = None;
                    this.sidebar_drag = Some((f32::from(ev.position.x), cur_w));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(pill)
    }

    fn right_panel_target_width(&self, container_w: f32) -> f32 {
        let preset = if self.fm.right_panel.expanded {
            RIGHT_PANEL_WIDTH_WIDE
        } else {
            RIGHT_PANEL_WIDTH
        };
        clamp_right_panel_width(
            self.fm.right_panel.custom_width.unwrap_or(preset),
            container_w,
        )
    }

    /// 主内容区与右侧拓展栏之间的可拖动分隔条（悬浮显示细线、拖动时高亮为信号色）。
    fn render_right_splitter(
        &self,
        width: f32,
        cur_panel_w: f32,
        palette: &FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let dragging = self.right_panel_drag.is_some();
        let line_hover = palette.line_strong();
        let pill = div()
            .w(px(2.0))
            .h(px(if dragging { 56.0 } else { 36.0 }))
            .rounded_full()
            .when(dragging, |el| el.bg(palette.signal()))
            .when(!dragging, |el| {
                el.group_hover("rp-splitter", move |s| s.bg(line_hover))
            });

        div()
            .id("right-panel-splitter")
            .group("rp-splitter")
            .w(px(width.max(0.0)))
            .h_full()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .cursor_col_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    this.right_panel_drag = Some((f32::from(ev.position.x), cur_panel_w));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(pill)
    }
}

fn profile_field_row(
    idx: usize,
    label: &'static str,
    input: &TextFieldState,
    focus: usize,
    palette: &FmPalette,
    window: &Window,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let boxed = input.render_box_with_id(
        SharedString::from(format!("profile-field-{idx}")),
        Some(idx),
        palette,
        focus == idx,
        window,
        cx,
    );
    div()
        .flex()
        .flex_col()
        .gap(px(S_4))
        .child(
            div()
                .text_size(px(FS_12))
                .text_color(palette.text_muted())
                .child(label),
        )
        .child(boxed)
        .into_any_element()
}

impl Render for ArcPiShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.activate_requested {
            self.activate_requested = false;
            window.activate_window();
        }
        if !self.close_hook_registered {
            self.close_hook_registered = true;
            let weak = cx.weak_entity();
            window.on_window_should_close(cx, move |window, cx| {
                let minimize = weak
                    .upgrade()
                    .map(|entity| {
                        let shell = entity.read(cx);
                        shell.fm.settings.keep_running_in_bg && shell.fm.settings.show_tray_icon
                    })
                    .unwrap_or(false);
                if minimize {
                    window.minimize_window();
                    false
                } else {
                    true
                }
            });
        }
        self.sync_platform_settings();
        self.persist_ui_state_if_dirty();
        crate::motion::set_reduce_motion(self.fm.settings.reduce_motion);
        let palette = FmPalette::for_arke_theme(self.theme);
        let in_chat_view = !self.fm.settings_open
            && (self.fm.active_tab().kind == TabKind::NewChat
                || (self.fm.active_tab().kind == TabKind::Workspace
                    && self.fm.active_tab().agent.is_some()));
        if !in_chat_view || !self.fm.right_panel.open {
            self.right_panel_drag = None;
        }
        let container_w = self.chat_area_width(window);
        let is_dragging_rp = self.right_panel_drag.is_some();
        let is_dragging_sb = self.sidebar_drag.is_some();
        let sidebar_w = self.effective_sidebar_w(window);
        let rp_max_w = clamp_right_panel_width(f32::MAX, container_w);
        let right_panel_target = if in_chat_view && self.fm.right_panel.open {
            self.right_panel_target_width(container_w)
        } else {
            0.0
        };
        let right_panel_w = if is_dragging_rp {
            self.right_panel_spring.snap_to(right_panel_target);
            right_panel_target
        } else {
            self.right_panel_spring.set_target(right_panel_target);
            self.right_panel_spring.tick(window).min(rp_max_w)
        };
        let show_right_panel = in_chat_view && right_panel_w > 1.0;
        let rp_fixed_inner_w = if !is_dragging_rp && self.right_panel_spring.is_animating() {
            Some(self.right_panel_target_width(container_w))
        } else {
            None
        };
        let splitter_w = if self.fm.right_panel.open {
            SPLITTER_W
        } else {
            SPLITTER_W * (right_panel_w / 32.0).clamp(0.0, 1.0)
        };

        let (nav_wave_center, nav_open_t, changes_anim, trace_anim) = if !self.fm.settings_open
            && self.fm.active_tab().kind == TabKind::Workspace
            && self.fm.active_tab().agent.is_some()
        {
            let key = self.fm.active_tab().chat_key().to_owned();
            self.ensure_active_chat_scroll(&key);
            let max_y = f32::from(self.chat_scroll.max_offset().y).max(0.0);
            if max_y <= 0.0 {
                self.chat_scroll_spring.snap_to(0.0);
            } else if self.chat_scroll_spring.is_animating() {
                let clamped_target = self.chat_scroll_spring.target.clamp(-max_y, 0.0);
                self.chat_scroll_spring.target = clamped_target;
                let next_y = self.chat_scroll_spring.tick(window).clamp(-max_y, 0.0);
                self.chat_scroll.set_offset(point(px(0.0), px(next_y)));
            } else {
                let cur_y = f32::from(self.chat_scroll.offset().y).clamp(-max_y, 0.0);
                self.chat_scroll_spring.snap_to(cur_y);
            }
            let changes_anim = self.tick_changes_animations(&key, window);
            let trace_anim = self.tick_trace_animations(&key, window);
            let (nav_active_idx, count, nav_hover_tick, nav_open) = self.fm.chat_nav_metrics(&key);
            let active_tick = nav_active_idx.min(count.saturating_sub(1));
            let target_wave = nav_hover_tick
                .map(|t| t.min(count.saturating_sub(1)))
                .unwrap_or(active_tick) as f32;
            let target_open = if count > 0 && nav_open { 1.0 } else { 0.0 };
            self.nav_wave_spring.set_target(target_wave);
            self.nav_open_spring.set_target(target_open);
            (
                self.nav_wave_spring.tick(window),
                self.nav_open_spring.tick(window),
                changes_anim,
                trace_anim,
            )
        } else {
            (12.0, 0.0, Vec::new(), Vec::new())
        };

        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .ui_font()
            .text_size(px(FS_14))
            .bg(palette.frame())
            .text_color(palette.text())
            .when(
                is_dragging_rp || is_dragging_sb || self.pane_drag.is_some(),
                |el| el.cursor_col_resize(),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                if ev.pressed_button == Some(MouseButton::Left) {
                    let mut dragged = false;
                    if let Some(field) = this.active_text_field_mut() {
                        if field.dragging {
                            if let Some(byte) = field.byte_at_point(
                                window,
                                f32::from(ev.position.x),
                                f32::from(ev.position.y),
                            ) {
                                field.set_caret_byte(byte, true);
                                dragged = true;
                            }
                        }
                    }
                    if dragged {
                        cx.notify();
                        return;
                    }
                }
                if let Some(drag) = this.pane_drag.clone() {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.pane_drag = None;
                        cx.notify();
                        return;
                    }
                    let idx = drag.splitter_idx;
                    if idx + 1 < drag.start_ratios.len() && idx + 1 < this.fm.pane_ratios.len() {
                        let avail = (drag.stage_w
                            - 8.0 * (drag.start_ratios.len().saturating_sub(1)) as f32)
                            .max(100.0);
                        let total_pair = drag.start_ratios[idx] + drag.start_ratios[idx + 1];
                        let min_ratio = (120.0 / avail).min(total_pair * 0.45);
                        let delta = f32::from(ev.position.x) - drag.start_x;
                        let left = (drag.start_ratios[idx] + delta / avail)
                            .clamp(min_ratio, total_pair - min_ratio);
                        this.fm.pane_ratios[idx] = left;
                        this.fm.pane_ratios[idx + 1] = total_pair - left;
                        cx.notify();
                    }
                    return;
                }
                if let Some((start_x, start_w)) = this.sidebar_drag {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.sidebar_drag = None;
                        cx.notify();
                        return;
                    }
                    let desired = start_w + (f32::from(ev.position.x) - start_x);
                    let vp_w = f32::from(window.viewport_size().width);
                    match resolve_sidebar_drag(desired, vp_w, this.fm.right_panel.open) {
                        SidebarDragResult::Collapsed => {
                            if !this.fm.sidebar_collapsed {
                                this.fm.sidebar_collapsed = true;
                                cx.notify();
                            }
                        }
                        SidebarDragResult::Width(next_w) => {
                            let changed = this.fm.sidebar_collapsed
                                || (this.sidebar_width - next_w).abs() > 0.1;
                            if changed {
                                this.fm.sidebar_collapsed = false;
                                this.sidebar_width = next_w;
                                cx.notify();
                            }
                        }
                    }
                    return;
                }
                let Some((start_x, start_w)) = this.right_panel_drag else {
                    return;
                };
                if ev.pressed_button != Some(MouseButton::Left) || !this.fm.right_panel.open {
                    this.right_panel_drag = None;
                    cx.notify();
                    return;
                }
                let container_w = this.chat_area_width(window);
                let desired = start_w - (f32::from(ev.position.x) - start_x);
                let next_w = clamp_right_panel_width(desired, container_w);
                if this.fm.right_panel.custom_width != Some(next_w) {
                    this.fm.right_panel.custom_width = Some(next_w);
                    this.right_panel_spring.snap_to(next_w);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let cleared_rp = this.right_panel_drag.take().is_some();
                    let cleared_sb = this.sidebar_drag.take().is_some();
                    let cleared_pane = this.pane_drag.take().is_some();
                    let cleared_text = if let Some(field) = this.active_text_field_mut() {
                        let was = field.dragging;
                        field.dragging = false;
                        was
                    } else {
                        false
                    };
                    if cleared_rp || cleared_sb || cleared_pane || cleared_text {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let cleared_rp = this.right_panel_drag.take().is_some();
                    let cleared_sb = this.sidebar_drag.take().is_some();
                    let cleared_pane = this.pane_drag.take().is_some();
                    let cleared_text = if let Some(field) = this.active_text_field_mut() {
                        let was = field.dragging;
                        field.dragging = false;
                        was
                    } else {
                        false
                    };
                    if cleared_rp || cleared_sb || cleared_pane || cleared_text {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                    let mut changed = this.text_menu.take().is_some();
                    let modal_overlay = matches!(
                        this.fm.overlay,
                        Some(
                            FmOverlay::CommandPalette { .. }
                                | FmOverlay::AddProjectModal { .. }
                                | FmOverlay::RenameProjectModal { .. }
                                | FmOverlay::RenameSessionModal { .. }
                                | FmOverlay::NewFolderModal { .. }
                                | FmOverlay::ConfirmSessionAction { .. }
                                | FmOverlay::ProfileEditorModal(_)
                        )
                    );
                    if !modal_overlay && this.active_text_field().is_some() {
                        let inside = this
                            .active_text_field()
                            .and_then(|field| field.render_bounds())
                            .is_some_and(|[l, t, w, h]| {
                                let x = f32::from(ev.position.x);
                                let y = f32::from(ev.position.y);
                                x >= l - 4.0 && x <= l + w + 4.0 && y >= t - 4.0 && y <= t + h + 4.0
                            });
                        if !inside {
                            this.fm.chat_reply_focused = false;
                            this.fm.new_chat.focused = false;
                            this.fm.search_focused = false;
                            this.fm.settings.search_focused = false;
                            this.fm.new_chat.project_search_focused = false;
                            this.fm.right_terminal_focused = false;
                            this.fm.path_input_focused = false;
                            if let Some(tab) = this.fm.right_panel.active_tab_mut() {
                                tab.file_search_focused = false;
                                tab.term_search_focused = false;
                            }
                            for thread in this.fm.chat_threads.values_mut() {
                                thread.git_search_focused = false;
                            }
                            changed = true;
                        }
                    }
                    if changed {
                        cx.notify();
                    }
                }),
            )
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &FocusSearch, _, cx| {
                if this.fm.settings_open {
                    this.fm.settings.search_focused = true;
                } else {
                    this.fm.search_focused = true;
                }
                this.fm.overlay = None;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleHidden, _, cx| {
                this.fm.show_hidden = !this.fm.show_hidden;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                this.fm.sidebar_collapsed = !this.fm.sidebar_collapsed;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &NewTab, _, cx| {
                this.fm.open_new_chat_tab(None);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &OpenPalette, _, cx| {
                this.open_palette(false, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenCommandPalette, _, cx| {
                this.open_palette(true, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseTab, _, cx| {
                let idx = this.fm.active_tab_idx;
                if let Some(tab) = this.fm.tabs.get(idx) {
                    let key = tab.chat_key().to_owned();
                    if let Some(sid) = this.live_sessions.remove(&key) {
                        this.session_to_tab.remove(&sid);
                        if let Err(err) = this.live_store.interrupt(&mut this.core, &sid) {
                            tracing::warn!(
                                error = %err.message,
                                "persist claude interrupt on close failed"
                            );
                        }
                        this.runtime.stop_session(&sid);
                    }
                }
                this.fm.close_tab(idx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &UndoActionCmd, _, cx| {
                if this.active_text_field().is_some() {
                    cx.propagate();
                    return;
                }
                this.undo_last_persisted();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &QuickPreviewCmd, _, cx| {
                if this.active_text_field().is_some() {
                    cx.propagate();
                    return;
                }
                if !this.fm.search_focused && this.fm.overlay.is_none() {
                    if let Some(entry) = this.fm.selected_entry() {
                        let preview = if entry.is_dir {
                            None
                        } else {
                            crate::fm_state::read_text_preview(&entry.full_path(), 64 * 1024)
                        };
                        this.fm.overlay = Some(FmOverlay::QuickPreview { entry, preview });
                        cx.notify();
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &DeleteSelectedCmd, _, cx| {
                if this.active_text_field().is_some() {
                    cx.propagate();
                    return;
                }
                if !this.fm.search_focused && this.fm.overlay.is_none() {
                    this.fm.delete_selected_to_recycle();
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &RefreshFiles, _, cx| {
                if this.active_text_field().is_some() {
                    cx.propagate();
                    return;
                }
                this.refresh_active_file_workspace(cx);
            }))
            .on_action(cx.listener(|this, _: &FocusPane1, _, cx| {
                this.focus_split_slot(0, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusPane2, _, cx| {
                this.focus_split_slot(1, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusPane3, _, cx| {
                this.focus_split_slot(2, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusPane4, _, cx| {
                this.focus_split_slot(3, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseOverlay, _, cx| {
                this.fm.overlay = None;
                this.fm.search_focused = false;
                this.fm.settings.search_focused = false;
                this.fm.new_chat.project_search_focused = false;
                this.fm.chat_reply_focused = false;
                this.fm.new_chat.focused = false;
                this.fm.right_terminal_focused = false;
                this.fm.path_input_focused = false;
                if let Some(tab) = this.fm.right_panel.active_tab_mut() {
                    tab.file_search_focused = false;
                    tab.term_search_focused = false;
                }
                this.text_menu = None;
                this.right_panel_drag = None;
                this.sidebar_drag = None;
                this.pane_drag = None;
                cx.notify();
            }))
            .on_key_down(cx.listener(Self::on_key_down))
            .child(self.render_titlebar(window, palette, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .overflow_hidden()
                    .when(self.fm.sidebar_collapsed, |el| {
                        el.child(self.render_sidebar_rail(palette, cx))
                    })
                    .when(!self.fm.sidebar_collapsed, |el| {
                        el.child(self.render_sidebar(sidebar_w, palette, cx))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .on_drop(cx.listener(|this, dragged: &DraggedSession, _, cx| {
                                this.drop_session_into_split(dragged.clone(), cx);
                            }))
                            .when(
                                self.fm.settings.tab_strip_place == TabStripPlace::OwnRow,
                                |el| {
                                    el.child(
                                        div()
                                            .pr(px(PAPER_GAP))
                                            .child(self.render_tab_strip(false, palette, cx)),
                                    )
                                },
                            )
                            .when(self.fm.settings_open, |el| {
                                el.child(render_settings_page(
                                    &self.fm, self.theme, window, palette, cx,
                                ))
                            })
                            .when(!self.fm.settings_open && self.fm.is_split_active(), |el| {
                                el.child(self.render_split_stage(
                                    window,
                                    palette,
                                    show_right_panel,
                                    splitter_w,
                                    right_panel_w,
                                    rp_fixed_inner_w,
                                    nav_wave_center,
                                    nav_open_t,
                                    &changes_anim,
                                    &trace_anim,
                                    cx,
                                ))
                            })
                            .when(
                                !self.fm.settings_open
                                    && !self.fm.is_split_active()
                                    && self.fm.active_tab().kind == TabKind::NewChat,
                                |el| {
                                    el.child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .min_h_0()
                                            .w_full()
                                            .flex()
                                            .pr(px(PAPER_GAP))
                                            .pb(px(PAPER_GAP))
                                            .child(render_new_chat_page(
                                                &self.fm,
                                                self.composer_probes.clone(),
                                                window,
                                                palette,
                                                cx,
                                            ))
                                            .when(show_right_panel, |el| {
                                                el.child(self.render_right_splitter(
                                                    splitter_w,
                                                    right_panel_w,
                                                    &palette,
                                                    cx,
                                                ))
                                                .child(render_right_panel(
                                                    &self.fm,
                                                    right_panel_w,
                                                    rp_fixed_inner_w,
                                                    window,
                                                    &palette,
                                                    cx,
                                                ))
                                            }),
                                    )
                                },
                            )
                            .when(
                                !self.fm.settings_open
                                    && !self.fm.is_split_active()
                                    && self.fm.active_tab().kind == TabKind::Workspace
                                    && self.fm.active_tab().agent.is_some(),
                                |el| {
                                    el.child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .min_h_0()
                                            .w_full()
                                            .flex()
                                            .pr(px(PAPER_GAP))
                                            .pb(px(PAPER_GAP))
                                            .child(render_active_chat_page(
                                                &self.fm,
                                                self.fm.active_tab().chat_key(),
                                                true,
                                                &self.chat_scroll,
                                                self.composer_probes.clone(),
                                                ChatAnimFrame {
                                                    nav_wave_center,
                                                    nav_open_t,
                                                    changes: &changes_anim,
                                                    traces: &trace_anim,
                                                },
                                                window,
                                                palette,
                                                cx,
                                            ))
                                            .when(show_right_panel, |el| {
                                                el.child(self.render_right_splitter(
                                                    splitter_w,
                                                    right_panel_w,
                                                    &palette,
                                                    cx,
                                                ))
                                                .child(render_right_panel(
                                                    &self.fm,
                                                    right_panel_w,
                                                    rp_fixed_inner_w,
                                                    window,
                                                    &palette,
                                                    cx,
                                                ))
                                            }),
                                    )
                                },
                            )
                            .when(
                                !self.fm.settings_open
                                    && !self.fm.is_split_active()
                                    && self.fm.active_tab().kind != TabKind::NewChat
                                    && self.fm.active_tab().agent.is_none(),
                                |el| el.child(self.render_workspace(palette, window, cx)),
                            ),
                    ),
            )
            .when_some(self.render_overlay(window, palette, cx), |el, ov| {
                el.child(ov)
            })
            .when(self.text_menu.is_some(), |el| {
                el.child(self.render_text_menu(window, &palette, cx))
            })
            .when(self.active_text_field().is_some(), |el| {
                let fh = self.focus_handle.clone();
                let entity = cx.entity().clone();
                let ime_bounds = self.active_ime_bounds();
                el.child(
                    canvas(
                        |_bounds, _w, _cx| {},
                        move |_bounds, (), window, cx| {
                            window.handle_input(
                                &fh,
                                ElementInputHandler::new(ime_bounds, entity.clone()),
                                cx,
                            );
                        },
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size(px(1.0)),
                )
            })
    }
}

impl EntityInputHandler for ArcPiShell {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let field = self.active_text_field()?;
        let (text, actual) = field.text_for_range(range);
        *adjusted_range = Some(actual);
        Some(text)
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let field = self.active_text_field()?;
        let (range, reversed) = field.selection_utf16();
        Some(UTF16Selection { range, reversed })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.active_text_field()?.marked_range_utf16()
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self.active_text_field_mut() {
            field.unmark_text();
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(field) = self.active_text_field_mut() {
            field.replace_text_in_range(range, text);
            cx.notify();
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(field) = self.active_text_field_mut() {
            field.replace_and_mark_text_in_range(range, new_text, new_selected_range);
            cx.notify();
        }
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        if let Some([x, y, w, h]) = self.active_text_field().and_then(|f| f.ime_bounds()) {
            return Some(Bounds::new(
                point(px(x), px(y)),
                size(px(w.max(1.0)), px(h.max(16.0))),
            ));
        }
        Some(Bounds::new(
            element_bounds.origin,
            size(px(1.0), element_bounds.size.height.max(px(18.0))),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let field = self.active_text_field()?;
        let byte = field
            .byte_at_point(window, f32::from(point.x), f32::from(point.y))
            .unwrap_or(field.cursor);
        Some(utf8_to_utf16_offset(&field.value, byte))
    }

    fn accepts_text_input(&self, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        self.active_text_field().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_kind_mapping_supports_claude_codex_and_pi() {
        assert_eq!(agent_kind_from_label("Claude Code"), AgentKind::Claude);
        assert_eq!(agent_kind_from_label("Codex"), AgentKind::Codex);
        assert_eq!(agent_kind_from_label("Pi"), AgentKind::Pi);
        assert_eq!(agent_executable_default(AgentKind::Codex), "codex");
        assert_eq!(agent_display_label(AgentKind::Pi), "Pi");
    }

    #[test]
    fn enter_to_send_preference_and_shift_enter_newline() {
        assert!(enter_sends_message(true, false, false, false));
        assert!(enter_sends_message(true, false, true, false));
        assert!(!enter_sends_message(true, true, false, false));
        assert!(!enter_sends_message(false, false, false, false));
        assert!(enter_sends_message(false, false, true, false));
        assert!(!enter_sends_message(false, false, false, true));
    }

    #[test]
    fn sidebar_drag_clamps_and_collapses_below_threshold() {
        const {
            assert!(SIDEBAR_COLLAPSE_THRESHOLD < SIDEBAR_MIN_W);
            assert!(SIDEBAR_MIN_W <= SIDEBAR_W);
            assert!(SIDEBAR_W <= SIDEBAR_MAX_W);
        }

        // 低于折叠阈值直接收起
        assert_eq!(
            resolve_sidebar_drag(SIDEBAR_COLLAPSE_THRESHOLD - 1.0, 1280.0, false),
            SidebarDragResult::Collapsed
        );
        // 阈值与最小宽度之间钳制在最小宽度（保留手感阻力）
        assert_eq!(
            resolve_sidebar_drag(SIDEBAR_COLLAPSE_THRESHOLD + 5.0, 1280.0, false),
            SidebarDragResult::Width(SIDEBAR_MIN_W)
        );
        // 正常区间自由缩放
        assert_eq!(
            resolve_sidebar_drag(290.0, 1280.0, false),
            SidebarDragResult::Width(290.0)
        );
        // 宽屏受硬上限限制
        assert_eq!(
            resolve_sidebar_drag(600.0, 1600.0, false),
            SidebarDragResult::Width(SIDEBAR_MAX_W)
        );
        // 最小窗口 + 右侧拓展栏打开时仍为双方保留最小宽度
        assert_eq!(
            resolve_sidebar_drag(400.0, 960.0, true),
            SidebarDragResult::Width(
                960.0 - MAIN_MIN_WIDTH - RIGHT_PANEL_MIN_WIDTH - SPLITTER_W - PAPER_GAP
            )
        );
    }
}
