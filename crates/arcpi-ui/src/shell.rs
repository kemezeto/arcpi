use arcpi_contract::{
    AgentCommand, AgentKind, ApprovalDecision, MessageId, PermissionMode, ProfileId, SessionId,
    SessionStatus,
};
use arcpi_core::{AppCore, ThemeMode};
use gpui::{
    actions, canvas, div, img, point, prelude::*, px, rgb, size, AnyElement, Bounds, ClipboardItem,
    Context, ElementInputHandler, EntityInputHandler, FocusHandle, Focusable, KeyBinding,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, PathPromptOptions, Pixels, Point,
    Rgba, ScrollEvent, ScrollHandle, SharedString, UTF16Selection, Window, WindowControlArea,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use crate::active_chat_page::{render_active_chat_page, ChatAnimFrame};
use crate::active_chat_popovers::{render_context_menu, render_git_menu, render_speed_menu};
use crate::components::{
    blinking_caret, button, dialog_surface, icon, icon_button, icon_button_labeled, keycap,
    menu_row, menu_surface, side_rule, ButtonSize, ButtonVariant, IconButtonSize,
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
    render_alt_view, render_details_view, render_folder_icon, render_folder_open_icon,
    render_preview_panel,
};
use crate::icons::LucideIcon;
use crate::input::{render_field_text_content, utf8_to_utf16_offset, TextFieldState};
use crate::live_session::ClaudeLiveStore;
use crate::motion::{fade_in, SpringSpec, SpringValue, MENU};
use crate::new_chat_page::render_new_chat_page;
use crate::new_chat_popovers::{
    render_approval_menu, render_attach_menu, render_host_menu, render_model_menu,
    render_profile_menu, render_project_menu,
};
use crate::right_panel::{
    clamp_right_panel_width, render_new_tab_menu, with_tooltip, MAIN_MIN_WIDTH,
    RIGHT_PANEL_MIN_WIDTH, RIGHT_PANEL_WIDTH, RIGHT_PANEL_WIDTH_WIDE, SPLITTER_W,
};
use crate::runtime::{PlatformEvent, PlatformSettings, SessionRuntime, SystemNotification};
use crate::settings_page::{render_settings_page, render_tab_strip_layout_choices};
use crate::theme::{
    ArkeTheme, FmPalette, UiFont as _, DIALOG_W, DIALOG_W_WIDE, FS_12, FS_13, FS_14, FS_15,
    FW_STRONG, H_BAR, H_CTL, H_CTL_SM, H_ROW_SIDE, LIST_INSET, PAPER_GAP, RAIL_W, R_12, R_8,
    R_FULL, R_PAPER, R_ROW, SIDEBAR_W, S_12, S_16, S_2, S_20, S_24, S_4, S_6, S_8,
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

mod agent_switch_ops;
mod commands;
mod file_ops;
mod floating_ball_ops;
mod git_ops;
mod input_ops;
mod overlay;
mod overlay_dialogs;
mod panels;
mod remote_ops;
mod render_root;
mod sidebar;
mod split_ops;
mod terminal_ops;
mod terminal_poll;
mod text_input;
mod titlebar;
mod workspace;
mod workspace_panels;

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
fn real_claude_model_arg(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("default") || trimmed == "claude-opus-5.5"
    {
        return None;
    }
    Some(trimmed.to_owned())
}
fn agent_kind_from_label(agent: &str) -> AgentKind {
    AgentKind::from_label(agent)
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
pub(crate) type SidebarRectProbe = Rc<Cell<Option<[f32; 4]>>>;
pub(crate) use terminal_ops::terminal_runtime_id;

/// 工作区详情列宽拖动状态。
#[derive(Clone, Debug)]
pub(crate) struct ColumnDrag {
    pub field: SortField,
    pub start_x: f32,
    pub start_w: f32,
    pub secondary: bool,
}

/// 右侧终端输出滚动句柄及贴底状态缓存。
pub(crate) struct RightTerminalScrollState {
    pub handle: ScrollHandle,
    pub last_len: usize,
    pub was_bottom: bool,
}
pub(crate) type TerminalViewportProbe = std::rc::Rc<std::cell::Cell<(f32, f32)>>;

pub struct ArcPiShell {
    core: AppCore,
    pub(crate) runtime: Box<dyn SessionRuntime>,
    live_store: ClaudeLiveStore,
    remote: Option<arcpi_host::RemoteHostBridge>,
    remote_controller: Option<Box<dyn arcpi_host::RemoteAccessController>>,
    live_sessions: HashMap<String, SessionId>,
    session_to_tab: HashMap<SessionId, String>,
    runtime_poll_active: bool,
    focus_handle: FocusHandle,
    theme: ArkeTheme,
    pub(crate) fm: FmState,
    pub(crate) chat_scroll: ScrollHandle,
    pub(crate) chat_scroll_spring: SpringValue,
    pub(crate) chat_scroll_tab_key: String,
    /// 对齐 Kettu `MessageScroller`：是否自动贴底跟随流式输出（用户上滚即接管退出）。
    pub(crate) chat_stick_to_bottom: bool,
    /// 发送新消息/点击回底后连续多帧平滑追底（等待新气泡布局更新 `max_offset`）。
    pub(crate) chat_scroll_bottom_frames: u8,
    /// 启动恢复/打开历史会话后连续多帧直接瞬移到底部（无滑动动画）。
    pub(crate) chat_snap_bottom_frames: u8,
    /// 非聚焦分屏会话各自的滚动句柄与弹簧状态。
    pub(crate) pane_scroll_handles: HashMap<String, ScrollHandle>,
    /// 各会话窗口化滚动锚点状态（真实高度变化时保持视口顶部消息稳定）。
    pub(crate) chat_window_anchors: HashMap<String, crate::chat_window::ChatAnchorState>,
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
    pub(crate) sidebar_glide: crate::glide_fill::GlideFillState,
    pub(crate) fav_tile_glide: crate::glide_fill::FocusGlide,
    pub(crate) fav_tile_reorder: crate::reorder::Reorder<String>,
    pub(crate) sidebar_root_probe: Rc<Cell<Option<[f32; 4]>>>,
    pub(crate) sidebar_row_probes: RefCell<HashMap<String, SidebarRectProbe>>,
    pub(crate) right_panel_glide: crate::glide_fill::GlideFillState,
    pub(crate) right_panel_glide_frame: Cell<(f32, f32, f32)>,
    pub(crate) right_panel_root_probe: SidebarRectProbe,
    pub(crate) right_panel_row_probes: RefCell<HashMap<String, SidebarRectProbe>>,
    pub(crate) right_terminal_scrolls: RefCell<HashMap<String, RightTerminalScrollState>>,
    pub(crate) right_terminal_viewports: RefCell<HashMap<String, TerminalViewportProbe>>,
    pub(crate) right_terminal_origins: RefCell<HashMap<String, TerminalViewportProbe>>,
    pub(crate) right_terminal_cells: RefCell<HashMap<String, TerminalViewportProbe>>,
    pub(crate) right_terminal_row_caches: RefCell<
        HashMap<String, Rc<RefCell<crate::right_panel::terminal_canvas::TerminalRowCache>>>,
    >,
    pub(crate) terminal_blink_epoch: std::time::Instant,
    pub(crate) terminal_blink_on: bool,
    pub(crate) workspace_primary_scroll: ScrollHandle,
    pub(crate) workspace_secondary_scroll: ScrollHandle,
    pub(crate) workspace_scroll_paths: RefCell<(String, String)>,
    pub(crate) workspace_pane_widths: [Rc<Cell<f32>>; 2],
    pub(crate) workspace_glides: [crate::glide_fill::GlideFillState; 2],
    pub(crate) workspace_glide_frames: [Cell<(f32, f32, f32)>; 2],
    pub(crate) workspace_root_probes: [SidebarRectProbe; 2],
    pub(crate) workspace_row_probes: [RefCell<HashMap<usize, SidebarRectProbe>>; 2],
    pub(crate) column_drag: Option<ColumnDrag>,
    pub(crate) ops_filter: TextFieldState,
    pub(crate) ops_filter_focused: bool,
    pub(crate) window_active: bool,
    pub(crate) preview_target_line: Option<(String, usize, usize)>,
    pub(crate) term_drag_autoscroll: Option<(u64, isize)>,
    pub(crate) term_split_probe: Rc<Cell<Option<[f32; 4]>>>,
    pub(crate) term_split_drag: Option<(u64, usize)>,
    pub(crate) architecture_cache:
        RefCell<HashMap<String, crate::code_architecture::ArchitectureOverview>>,
    pub(crate) architecture_pending: RefCell<HashSet<String>>,
    pub(crate) architecture_tab: usize,
    pub(crate) outline_rail: crate::outline_rail::OutlineRailState,
    pub(crate) idle_compact: crate::idle_compact::IdleCompactTracker,
    pub(crate) session_find: crate::session_find::SessionFindState,
    pub(crate) decision_selections: HashMap<String, HashMap<usize, usize>>,
    pub(crate) git_diff_view: Option<crate::git_panel_tree::GitDiffDoc>,
    pub(crate) git_diff_state: Option<gpui::Entity<gpui_component::diff::DiffState>>,
    pub(crate) git_diff_req_seq: u64,
    pub(crate) git_diff_cache: std::collections::HashMap<(String, u64, String, bool), String>,
    pub(crate) git_diff_prefetch_key: Option<(String, u64)>,
    pub(crate) quick_preview_editor: Option<crate::quick_preview_editor::QuickPreviewEditorSlot>,
    pub(crate) quick_preview_editable: bool,
    pub(crate) git_worktrees: HashMap<String, Vec<arcpi_core::GitWorktreeInfo>>,
    pub(crate) git_commit_files_cache: HashMap<String, Vec<arcpi_core::GitCommitFile>>,
    pub(crate) git_flat_cache: RefCell<Option<crate::git_panel_tree::GitFlatCache>>,
    pub(crate) git_probe_in_flight: bool,
    pub(crate) git_probe_pending: bool,
    pub(crate) last_right_panel_session_key: String,
    pub(crate) usage_state: crate::usage_dashboard::UsageDashboardState,
    last_persisted_snapshot: String,
    mention_req_seq: u64,
    silent_probe_ids: HashSet<ProfileId>,
    /// 文本输入框右键菜单锚点（窗口坐标）。
    pub(crate) text_menu: Option<(f32, f32)>,
    close_hook_registered: bool,
    floating_ball_state: Rc<RefCell<crate::floating_ball::FloatingBallState>>,
    floating_ball_window: Option<gpui::WindowHandle<crate::floating_ball::FloatingBallView>>,
    floating_ball_opening: Option<u64>,
    floating_ball_generation: u64,
    floating_ball_visible: bool,
    floating_ball_visibility_hook_registered: bool,
    _floating_ball_visibility_subscription: Option<gpui::Subscription>,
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
        let restored_ui = ui_store::restore_ui_state(&core, &mut fm);
        ui_store::finalize_startup_tabs(&mut fm);
        let sidebar_width = restored_ui
            .sidebar_width
            .unwrap_or(SIDEBAR_W)
            .clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W);
        let last_persisted_snapshot = ui_snapshot_key(&fm, sidebar_width);
        let mut shell = Self {
            core,
            runtime,
            live_store: ClaudeLiveStore::new(),
            remote: None,
            remote_controller: None,
            live_sessions: HashMap::new(),
            session_to_tab: HashMap::new(),
            runtime_poll_active: false,
            focus_handle,
            theme: match mode {
                ThemeMode::Dark => ArkeTheme::Dark,
                ThemeMode::Gray => ArkeTheme::Gray,
                ThemeMode::Light => ArkeTheme::Light,
                ThemeMode::Jade => ArkeTheme::Jade,
                ThemeMode::Paper => ArkeTheme::Paper,
                ThemeMode::Mist => ArkeTheme::Mist,
            },
            fm,
            chat_scroll: ScrollHandle::new(),
            chat_scroll_spring: SpringValue::new(0.0, SpringSpec::SCROLL),
            chat_scroll_tab_key: String::new(),
            chat_stick_to_bottom: true,
            chat_scroll_bottom_frames: 0,
            chat_snap_bottom_frames: 3,
            pane_scroll_handles: HashMap::new(),
            chat_window_anchors: HashMap::new(),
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
            sidebar_glide: crate::glide_fill::GlideFillState::new(),
            fav_tile_glide: crate::glide_fill::FocusGlide::new(),
            fav_tile_reorder: crate::reorder::Reorder::default(),
            sidebar_root_probe: Rc::new(Cell::new(None)),
            sidebar_row_probes: RefCell::new(HashMap::new()),
            right_panel_glide: crate::glide_fill::GlideFillState::new(),
            right_panel_glide_frame: Cell::new((0.0, 0.0, 0.0)),
            right_panel_root_probe: Rc::new(Cell::new(None)),
            right_panel_row_probes: RefCell::new(HashMap::new()),
            right_terminal_scrolls: RefCell::new(HashMap::new()),
            right_terminal_viewports: RefCell::new(HashMap::new()),
            right_terminal_origins: RefCell::new(HashMap::new()),
            right_terminal_cells: RefCell::new(HashMap::new()),
            right_terminal_row_caches: RefCell::new(HashMap::new()),
            terminal_blink_epoch: std::time::Instant::now(),
            terminal_blink_on: true,
            workspace_primary_scroll: ScrollHandle::new(),
            workspace_secondary_scroll: ScrollHandle::new(),
            workspace_scroll_paths: RefCell::new((String::new(), String::new())),
            workspace_pane_widths: [Rc::new(Cell::new(640.0)), Rc::new(Cell::new(640.0))],
            workspace_glides: [
                crate::glide_fill::GlideFillState::new(),
                crate::glide_fill::GlideFillState::new(),
            ],
            workspace_glide_frames: [Cell::new((0.0, 0.0, 0.0)), Cell::new((0.0, 0.0, 0.0))],
            workspace_root_probes: [Rc::new(Cell::new(None)), Rc::new(Cell::new(None))],
            workspace_row_probes: [RefCell::new(HashMap::new()), RefCell::new(HashMap::new())],
            column_drag: None,
            ops_filter: TextFieldState::new("筛选操作记录…"),
            ops_filter_focused: false,
            window_active: false,
            preview_target_line: None,
            term_drag_autoscroll: None,
            term_split_probe: Rc::new(Cell::new(None)),
            term_split_drag: None,
            architecture_cache: RefCell::new(HashMap::new()),
            architecture_pending: RefCell::new(HashSet::new()),
            architecture_tab: 0,
            outline_rail: crate::outline_rail::OutlineRailState::new(),
            idle_compact: crate::idle_compact::IdleCompactTracker::default(),
            session_find: crate::session_find::SessionFindState::default(),
            decision_selections: HashMap::new(),
            git_diff_view: None,
            git_diff_state: None,
            git_diff_req_seq: 0,
            git_diff_cache: HashMap::new(),
            git_diff_prefetch_key: None,
            quick_preview_editor: None,
            quick_preview_editable: false,
            git_worktrees: HashMap::new(),
            git_commit_files_cache: HashMap::new(),
            git_flat_cache: RefCell::new(None),
            git_probe_in_flight: false,
            git_probe_pending: false,
            last_right_panel_session_key: String::new(),
            usage_state: crate::usage_dashboard::UsageDashboardState::default(),
            last_persisted_snapshot,
            mention_req_seq: 0,
            silent_probe_ids: HashSet::new(),
            text_menu: None,
            close_hook_registered: false,
            floating_ball_state: Rc::new(RefCell::new(
                crate::floating_ball::FloatingBallState::new(ArkeTheme::Dark),
            )),
            floating_ball_window: None,
            floating_ball_opening: None,
            floating_ball_generation: 0,
            floating_ball_visible: false,
            floating_ball_visibility_hook_registered: false,
            _floating_ball_visibility_subscription: None,
            activate_requested: false,
        };
        shell.sync_platform_settings();
        shell.hydrate_all_restored_transcripts();
        shell.probe_unverified_profiles_silently();
        shell.ensure_runtime_poller(cx);
        shell
    }

    /// 后台异步扫描本机与已探测 WSL 发行版的 Claude/Codex/Pi 会话用量日志。
    pub(crate) fn spawn_usage_scan(&mut self, force: bool, cx: &mut Context<Self>) {
        if self.usage_state.scanning || (!force && self.usage_state.scan_result.is_some()) {
            return;
        }
        self.usage_state.scanning = true;
        let distros: Vec<String> = self.fm.wsl_distros.iter().map(|d| d.name.clone()).collect();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { arcpi_core::scan_local_usage(&distros) })
                .await;
            let _ = this.update(cx, |shell, cx| {
                shell.usage_state.scan_result = Some(result);
                shell.usage_state.scanning = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn sync_platform_settings(&mut self) {
        let settings = PlatformSettings {
            launch_on_startup: self.fm.settings.launch_on_startup,
            show_tray_icon: self.fm.settings.show_tray_icon,
            keep_running_in_bg: self.fm.settings.keep_running_in_bg,
            notify_on_approval: self.fm.settings.notify_on_approval,
            notify_on_complete: self.fm.settings.notify_on_complete,
        };
        self.runtime.sync_platform_settings(&settings);
    }

    pub(crate) fn open_chat_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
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
        self.close_floating_ball_window(cx);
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

    pub(crate) fn persist_ui_state_if_dirty(&mut self) {
        if self.sidebar_drag.is_some() || self.right_panel_drag.is_some() {
            return;
        }
        let ui = ui_store::snapshot_ui_state(&self.fm, self.sidebar_width);
        let layout = ui_store::build_layout_record(&self.fm, self.sidebar_width);
        let Ok(ui_json) = serde_json::to_string(&ui) else {
            return;
        };
        let layout_json = serde_json::to_string(&layout).unwrap_or_default();
        let key = format!("{ui_json}|{layout_json}");
        if key == self.last_persisted_snapshot {
            return;
        }
        match ui_store::persist_ui_state_json(&mut self.core, &ui_json, &layout) {
            Ok(()) => self.last_persisted_snapshot = key,
            Err(err) => {
                tracing::warn!(error = %err.message, "persist ui state failed");
            }
        }
    }

    pub(crate) fn add_project_persisted(&mut self, host: HostKind, input: String) -> Option<u64> {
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
        // 弹窗打开时滚轮只作用于弹窗（如模型列表），阻止默认滚动联动下方对话正文。
        if self.fm.overlay.is_some() {
            cx.stop_propagation();
            return;
        }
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
            if dy > 0.5 {
                // 对齐 Kettu `takeOver`：用户向上滚动立即接管，停止自动拉回底部
                self.chat_stick_to_bottom = false;
                self.chat_scroll_bottom_frames = 0;
                self.chat_snap_bottom_frames = 0;
            } else if max_y + next_y <= 16.0 {
                self.chat_stick_to_bottom = true;
            }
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
        if dy > 0.5 {
            self.chat_stick_to_bottom = false;
            self.chat_scroll_bottom_frames = 0;
            self.chat_snap_bottom_frames = 0;
        } else if max_y + next_target <= 16.0 {
            self.chat_stick_to_bottom = true;
        }
        self.chat_scroll_spring.set_target(next_target);
        cx.notify();
    }

    fn set_arke_theme(&mut self, next: ArkeTheme, cx: &mut Context<Self>) {
        self.theme = next;
        let mode = match next {
            ArkeTheme::Light => ThemeMode::Light,
            ArkeTheme::Gray => ThemeMode::Gray,
            ArkeTheme::Dark => ThemeMode::Dark,
            ArkeTheme::Jade => ThemeMode::Jade,
            ArkeTheme::Paper => ThemeMode::Paper,
            ArkeTheme::Mist => ThemeMode::Mist,
        };
        let _ = self.core.set_theme(mode);
        cx.notify();
    }

    pub(crate) fn set_arke_theme_pub(&mut self, next: ArkeTheme, cx: &mut Context<Self>) {
        self.set_arke_theme(next, cx);
    }

    pub(crate) fn respond_to_approval(
        &mut self,
        tab_key: &str,
        external_request_id: &str,
        allow: bool,
        cx: &mut Context<Self>,
    ) {
        self.respond_to_approval_with_feedback(tab_key, external_request_id, allow, None, cx);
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

    fn update_mention_overlay(&mut self, target: MentionTarget, cx: &mut Context<Self>) {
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
            self.mention_req_seq = self.mention_req_seq.wrapping_add(1);
            if matches!(self.fm.overlay, Some(FmOverlay::PathMentionMenu { .. })) {
                self.fm.overlay = None;
            }
            return;
        }
        let Some(at) = value.rfind('@') else {
            self.mention_req_seq = self.mention_req_seq.wrapping_add(1);
            if matches!(self.fm.overlay, Some(FmOverlay::PathMentionMenu { .. })) {
                self.fm.overlay = None;
            }
            return;
        };
        let before_ok = at == 0 || value[..at].chars().last().is_some_and(char::is_whitespace);
        let query = value[at + 1..].to_owned();
        if !before_ok || query.chars().any(char::is_whitespace) || query.len() > 160 {
            self.mention_req_seq = self.mention_req_seq.wrapping_add(1);
            if matches!(self.fm.overlay, Some(FmOverlay::PathMentionMenu { .. })) {
                self.fm.overlay = None;
            }
            return;
        }
        let Some(root) = self.fm.active_project_path() else {
            self.mention_req_seq = self.mention_req_seq.wrapping_add(1);
            if matches!(self.fm.overlay, Some(FmOverlay::PathMentionMenu { .. })) {
                self.fm.overlay = None;
            }
            return;
        };
        self.mention_req_seq = self.mention_req_seq.wrapping_add(1);
        let req_seq = self.mention_req_seq;
        let query_bg = query.clone();
        cx.spawn(async move |this, cx| {
            let entries = cx
                .background_executor()
                .spawn(async move {
                    crate::fm_state::workspace_ops::mention_candidates_for_root(
                        &root, &query_bg, 40,
                    )
                })
                .await;
            let _ = this.update(cx, |shell, cx| {
                if shell.mention_req_seq != req_seq {
                    return;
                }
                if entries.is_empty() {
                    if matches!(shell.fm.overlay, Some(FmOverlay::PathMentionMenu { .. })) {
                        shell.fm.overlay = None;
                        cx.notify();
                    }
                    return;
                }
                shell.fm.overlay = Some(FmOverlay::PathMentionMenu {
                    target,
                    query,
                    entries,
                    selected: 0,
                    start_byte: at,
                });
                cx.notify();
            });
        })
        .detach();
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

    /// 触发本机 WSL 发行版异步探测（不阻塞 UI 线程）。
    pub(crate) fn refresh_wsl_distros(&mut self, cx: &mut Context<Self>) {
        self.fm.wsl_distros_loading = true;
        self.fm.wsl_distros_error = None;
        self.runtime.list_wsl_distros_async();
        cx.notify();
    }

    /// 唤起系统原生文件夹选择弹窗（`此电脑`）；WSL 打开应用内目录浏览器（不调用 Win 版对话）。
    pub(crate) fn open_project_picker(&mut self, host: HostKind, cx: &mut Context<Self>) {
        if host == HostKind::Wsl {
            self.fm.wsl_browser.selected = None;
            self.fm.wsl_browser.error = None;
            self.fm.overlay = Some(FmOverlay::AddProjectModal {
                host,
                input: TextFieldState::new("输入 WSL 路径跳转，如 /home/dev/app"),
            });
            if self.fm.settings.remote_wsl_auto_detect && !self.fm.wsl_distros_loading {
                self.refresh_wsl_distros(cx);
            }
            if let Some(distro) = self.fm.wsl_selected_distro.clone() {
                let start = if self.fm.wsl_browser.path.is_empty() {
                    "~".to_owned()
                } else {
                    self.fm.wsl_browser.path.clone()
                };
                self.browse_wsl_dir(distro, start, cx);
            }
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
    pub(crate) fn open_persisted_session(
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
        self.hydrate_thread_telemetry_from_transcript(db_session_id.as_str());
        self.chat_stick_to_bottom = true;
        self.chat_scroll_bottom_frames = 0;
        self.chat_snap_bottom_frames = 3;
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
                crate::fm_state::read_text_preview(&entry.full_path(), 256 * 1024)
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
            | Some(FmOverlay::RenameRightPanelTabModal { input, .. })
            | Some(FmOverlay::NewFolderModal { input }) => return Some(input),
            Some(FmOverlay::ApprovalTextInput { input, .. }) => return Some(input),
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
        if self.ops_filter_focused {
            return Some(&self.ops_filter);
        }
        if self.fm.right_panel.open && self.fm.right_panel.active_mode() == RightPanelMode::Files {
            if let Some(tab) = self.fm.right_panel.active_tab() {
                if tab.file_path_focused {
                    return Some(&tab.file_path_input);
                }
                if tab.file_search_focused {
                    return Some(&tab.file_search);
                }
            }
        }
        if self.fm.right_panel.open && self.fm.right_panel.active_mode() == RightPanelMode::Git {
            if let Some(tab) = self.fm.right_panel.active_tab() {
                if tab.git_search_focused {
                    return Some(&tab.git_search);
                }
                if tab.git_commit_focused {
                    return Some(&tab.git_commit_input);
                }
            }
        }
        if self.fm.right_panel.open && self.fm.right_panel.active_mode() == RightPanelMode::Web {
            if let Some(tab) = self.fm.right_panel.active_tab() {
                if tab.web_focused {
                    return Some(&tab.web_input);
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
                    | FmOverlay::RenameRightPanelTabModal { .. }
                    | FmOverlay::NewFolderModal { .. }
                    | FmOverlay::ProfileEditorModal(_)
                    | FmOverlay::ApprovalTextInput { .. }
            )
        );
        if has_modal_input {
            return match &mut self.fm.overlay {
                Some(FmOverlay::CommandPalette { input, .. })
                | Some(FmOverlay::AddProjectModal { input, .. })
                | Some(FmOverlay::RenameProjectModal { input, .. })
                | Some(FmOverlay::RenameSessionModal { input, .. })
                | Some(FmOverlay::RenameRightPanelTabModal { input, .. })
                | Some(FmOverlay::NewFolderModal { input }) => Some(input),
                Some(FmOverlay::ApprovalTextInput { input, .. }) => Some(input),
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
        if self.ops_filter_focused {
            return Some(&mut self.ops_filter);
        }
        let files_panel =
            self.fm.right_panel.open && self.fm.right_panel.active_mode() == RightPanelMode::Files;
        let file_path_focused = files_panel
            && self
                .fm
                .right_panel
                .active_tab()
                .is_some_and(|tab| tab.file_path_focused);
        if file_path_focused {
            return self
                .fm
                .right_panel
                .active_tab_mut()
                .map(|tab| &mut tab.file_path_input);
        }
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
        if self.fm.right_panel.open && self.fm.right_panel.active_mode() == RightPanelMode::Git {
            let (search_focused, commit_focused) = self
                .fm
                .right_panel
                .active_tab()
                .map(|tab| (tab.git_search_focused, tab.git_commit_focused))
                .unwrap_or((false, false));
            if search_focused {
                return self
                    .fm
                    .right_panel
                    .active_tab_mut()
                    .map(|tab| &mut tab.git_search);
            }
            if commit_focused {
                return self
                    .fm
                    .right_panel
                    .active_tab_mut()
                    .map(|tab| &mut tab.git_commit_input);
            }
        }
        if self.fm.right_panel.open && self.fm.right_panel.active_mode() == RightPanelMode::Web {
            let focused = self
                .fm
                .right_panel
                .active_tab()
                .is_some_and(|tab| tab.web_focused);
            if focused {
                return self
                    .fm
                    .right_panel
                    .active_tab_mut()
                    .map(|tab| &mut tab.web_input);
            }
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
        let had_handle = self.pane_scroll_handles.contains_key(key);
        self.chat_scroll = self.pane_scroll_handles.remove(key).unwrap_or_default();
        self.chat_scroll_spring = self
            .pane_scroll_springs
            .remove(key)
            .unwrap_or_else(|| SpringValue::new(0.0, SpringSpec::SCROLL));
        self.chat_scroll_tab_key = key.to_owned();
        if !had_handle {
            self.chat_stick_to_bottom = true;
            self.chat_scroll_bottom_frames = 0;
            self.chat_snap_bottom_frames = 3;
        }
    }

    /// 根据真实测量高度校正当前会话的滚动锚点，避免上方内容高度变化导致视口漂移。
    pub(crate) fn reconcile_chat_scroll_anchor(&mut self, key: &str) {
        if self.chat_scroll_tab_key != key || self.chat_stick_to_bottom {
            if let Some(state) = self.chat_window_anchors.get_mut(key) {
                state.reset();
            }
            return;
        }
        if !self.fm.chat_threads.contains_key(key) {
            return;
        }
        let view_index = self.fm.ensure_chat_view_index(key);
        let current_offset = f32::from(self.chat_scroll.offset().y);
        let correction = {
            let index = view_index.borrow();
            self.chat_window_anchors
                .entry(key.to_owned())
                .or_default()
                .reconcile_index(&index, current_offset)
        };
        if let Some(target) = correction {
            let max_y = f32::from(self.chat_scroll.max_offset().y).max(0.0);
            let target = target.clamp(-max_y, 0.0);
            self.chat_scroll_spring.snap_to(target);
            self.chat_scroll.set_offset(point(px(0.0), px(target)));
        }
    }

    pub(crate) fn scroll_tab_to_item(&mut self, key: &str, item_idx: usize) {
        let view_index = self.fm.ensure_chat_view_index(key);
        let index = view_index.borrow();
        if index.item_count() > crate::chat_window::WINDOW_THRESHOLD {
            let Some(raw_offset) = index.target_offset(item_idx) else {
                return;
            };
            let total = index.total_height();
            drop(index);
            if self.chat_scroll_tab_key == key {
                self.chat_stick_to_bottom = false;
                self.chat_scroll_bottom_frames = 0;
                self.chat_snap_bottom_frames = 0;
                let viewport_h = f32::from(self.chat_scroll.bounds().size.height).max(120.0);
                let max_scroll = (total - viewport_h).max(0.0);
                let target = (raw_offset + 12.0).clamp(-max_scroll, 0.0);
                self.chat_scroll_spring.snap_to(target);
                self.chat_scroll_spring.set_target(target);
                self.chat_scroll.set_offset(point(px(0.0), px(target)));
            } else if let Some(handle) = self.pane_scroll_handles.get(key) {
                let viewport_h = f32::from(handle.bounds().size.height).max(120.0);
                let max_scroll = (total - viewport_h).max(0.0);
                let target = (raw_offset + 12.0).clamp(-max_scroll, 0.0);
                handle.set_offset(point(px(0.0), px(target)));
            }
            return;
        }
        if self.chat_scroll_tab_key == key {
            self.chat_stick_to_bottom = false;
            self.chat_scroll_bottom_frames = 0;
            self.chat_snap_bottom_frames = 0;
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
        label,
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
    fn approval_modes_map_to_native_permission_modes() {
        assert_eq!(
            commands::map_approval_to_permission(ApprovalMode::AskBeforeEdit),
            PermissionMode::Manual
        );
        assert_eq!(
            commands::map_approval_to_permission(ApprovalMode::AcceptEdits),
            PermissionMode::AcceptEdits
        );
        assert_eq!(
            commands::map_approval_to_permission(ApprovalMode::PlanOnly),
            PermissionMode::ReadOnly
        );
        assert_eq!(
            commands::map_approval_to_permission(ApprovalMode::Auto),
            PermissionMode::Auto
        );
        assert_eq!(
            commands::map_approval_to_permission(ApprovalMode::FullAccess),
            PermissionMode::FullAccess
        );
        assert_eq!(PermissionMode::default(), PermissionMode::Manual);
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
