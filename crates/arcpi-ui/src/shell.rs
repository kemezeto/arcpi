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
use crate::terminal_text::normalize_terminal_output;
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

mod commands;
mod file_ops;
mod git_ops;
mod input_ops;
mod overlay;
mod panels;
mod sidebar;
mod split_ops;
mod terminal_ops;
mod titlebar;
mod workspace;

#[derive(Clone, Copy)]
pub(crate) enum TextMenuAction {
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
pub(crate) struct DraggedSession {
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
    pub(crate) settings_glide: crate::glide_fill::GlideFillState,
    pub(crate) idle_compact: crate::idle_compact::IdleCompactTracker,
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
            settings_glide: crate::glide_fill::GlideFillState::new(),
            idle_compact: crate::idle_compact::IdleCompactTracker::default(),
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

    /// 异步探测当前会话关联项目的本地 Git 状态，彻底消除主线程 spawn `git.exe` 导致的打开会话卡顿。
    /// 异步切换或新建真实本地 Git 分支，避免阻塞 UI 渲染线程。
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
                                let glide = self.settings_glide.tick(window);
                                el.child(render_settings_page(
                                    &self.fm, self.theme, glide, window, palette, cx,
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
