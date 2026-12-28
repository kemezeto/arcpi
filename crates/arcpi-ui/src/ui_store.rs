use std::collections::BTreeMap;
use std::path::Path;

use arcpi_contract::{
    AppError, AppErrorCode, AppResult, PermissionMode, PinState, ProfileId, SessionId,
};
use arcpi_core::{AppCore, LayoutStateRecord};
use serde::{Deserialize, Serialize};

use crate::fm_state::{
    FmState, FolderPrefs, GroupMode, HostKind, RightPanelMode, RightPanelTab,
    SessionLaunchSnapshot, SessionSortMode, SettingsState, SortDir, SortField, TabKind,
    TabStripPlace, UndoAction, ViewMode,
};
use crate::live_session::ensure_space_and_profile;

pub const UI_STATE_KEY: &str = "ui_state";

/// 可序列化的设置页偏好（排除搜索框等瞬态字段）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PersistedSettings {
    /// 设置结构版本；缺失表示旧版本（用于一次性迁移终端默认 Shell）。
    #[serde(default)]
    pub settings_version: Option<u32>,
    pub tab_strip_place: String,
    pub launch_on_startup: bool,
    pub show_tray_icon: bool,
    pub keep_running_in_bg: bool,
    pub show_floating_ball: bool,
    pub stream_markdown: bool,
    pub enter_to_send: bool,
    pub notify_on_approval: bool,
    pub notify_on_complete: bool,
    pub browser_open_external: bool,
    pub remote_wsl_auto_detect: bool,
    pub remote_enabled: bool,
    pub remote_allow_lan: bool,
    pub remote_port: u16,
    pub remote_bind_ip: Option<String>,
    pub remote_relay_url: Option<String>,
    pub remote_relay_key: Option<String>,
    pub remember_memory_across_sessions: bool,
    pub auto_check_updates: bool,
    pub reduce_motion: bool,
    pub terminal_shell: String,
    pub terminal_font_size: f32,
    pub terminal_ligatures: bool,
    pub ext: crate::settings_extras::ExtendedSettings,
}

impl Default for PersistedSettings {
    fn default() -> Self {
        snapshot_settings(&SettingsState::default())
    }
}

fn tab_strip_place_str(place: TabStripPlace) -> &'static str {
    match place {
        TabStripPlace::TitleBar => "title_bar",
        TabStripPlace::OwnRow => "own_row",
    }
}

fn parse_tab_strip_place(raw: &str) -> Option<TabStripPlace> {
    match raw {
        "title_bar" => Some(TabStripPlace::TitleBar),
        "own_row" => Some(TabStripPlace::OwnRow),
        _ => None,
    }
}

fn session_sort_str(mode: SessionSortMode) -> &'static str {
    match mode {
        SessionSortMode::RecentActive => "recent_active",
        SessionSortMode::CreatedTime => "created_time",
        SessionSortMode::Name => "name",
        SessionSortMode::Custom => "custom",
    }
}

fn parse_session_sort(raw: &str) -> Option<SessionSortMode> {
    match raw {
        "recent_active" => Some(SessionSortMode::RecentActive),
        "created_time" => Some(SessionSortMode::CreatedTime),
        "name" => Some(SessionSortMode::Name),
        "custom" => Some(SessionSortMode::Custom),
        _ => None,
    }
}

pub fn snapshot_settings(settings: &SettingsState) -> PersistedSettings {
    PersistedSettings {
        settings_version: Some(2),
        tab_strip_place: tab_strip_place_str(settings.tab_strip_place).to_owned(),
        launch_on_startup: settings.launch_on_startup,
        show_tray_icon: settings.show_tray_icon,
        keep_running_in_bg: settings.keep_running_in_bg,
        show_floating_ball: settings.show_floating_ball,
        stream_markdown: settings.stream_markdown,
        enter_to_send: settings.enter_to_send,
        notify_on_approval: settings.notify_on_approval,
        notify_on_complete: settings.notify_on_complete,
        browser_open_external: settings.browser_open_external,
        remote_wsl_auto_detect: settings.remote_wsl_auto_detect,
        remote_enabled: settings.remote_enabled,
        remote_allow_lan: settings.remote_allow_lan,
        remote_port: settings.remote_port,
        remote_bind_ip: settings.remote_bind_ip.clone(),
        remote_relay_url: settings.remote_relay_url.clone(),
        remote_relay_key: settings.remote_relay_key.clone(),
        remember_memory_across_sessions: settings.remember_memory_across_sessions,
        auto_check_updates: settings.auto_check_updates,
        reduce_motion: settings.reduce_motion,
        terminal_shell: settings.terminal_shell.clone(),
        terminal_font_size: settings.terminal_font_size,
        terminal_ligatures: settings.terminal_ligatures,
        ext: settings.ext.clone(),
    }
}

/// 导出不含任何敏感信息的设置 JSON 文本。
pub fn export_settings_json(settings: &SettingsState) -> AppResult<String> {
    let mut snap = snapshot_settings(settings);
    snap.remote_relay_key = None;
    serde_json::to_string_pretty(&snap)
        .map_err(|e| AppError::new(AppErrorCode::DbWriteFailed, format!("序列化设置失败：{e}")))
}

/// 从 JSON 文本校验并应用设置（兼容旧版本缺省字段）。
pub fn import_settings_json(raw: &str, settings: &mut SettingsState) -> AppResult<()> {
    let parsed: PersistedSettings = serde_json::from_str(raw).map_err(|e| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("设置文件格式无效：{e}"),
        )
    })?;
    apply_settings(settings, &parsed);
    Ok(())
}

pub fn apply_settings(settings: &mut SettingsState, persisted: &PersistedSettings) {
    if let Some(place) = parse_tab_strip_place(&persisted.tab_strip_place) {
        settings.tab_strip_place = place;
    }
    settings.launch_on_startup = persisted.launch_on_startup;
    settings.show_tray_icon = persisted.show_tray_icon;
    settings.keep_running_in_bg = persisted.keep_running_in_bg;
    settings.show_floating_ball = persisted.show_floating_ball;
    settings.stream_markdown = persisted.stream_markdown;
    settings.enter_to_send = persisted.enter_to_send;
    settings.notify_on_approval = persisted.notify_on_approval;
    settings.notify_on_complete = persisted.notify_on_complete;
    settings.browser_open_external = persisted.browser_open_external;
    settings.remote_wsl_auto_detect = persisted.remote_wsl_auto_detect;
    settings.remote_enabled = persisted.remote_enabled;
    settings.remote_allow_lan = persisted.remote_allow_lan && persisted.remote_enabled;
    settings.remote_port = if persisted.remote_port >= 1024 {
        persisted.remote_port
    } else {
        4567
    };
    settings.remote_bind_ip = persisted
        .remote_bind_ip
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "0.0.0.0")
        .map(ToOwned::to_owned);
    settings.remote_relay_url = persisted
        .remote_relay_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    settings.remote_relay_key = persisted
        .remote_relay_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    settings.remember_memory_across_sessions = persisted.remember_memory_across_sessions;
    settings.auto_check_updates = persisted.auto_check_updates;
    settings.reduce_motion = persisted.reduce_motion;
    let settings_version = persisted.settings_version.unwrap_or(1);
    let normalized_shell = crate::right_panel::terminal_pty::normalize_terminal_shell_setting(
        &persisted.terminal_shell,
    );
    settings.terminal_shell = if settings_version < 2 && persisted.terminal_shell == "cmd" {
        // 旧版本默认是 cmd；升级后一次性把未显式改过的默认值迁移到 PowerShell。
        "powershell".to_owned()
    } else {
        normalized_shell
    };
    settings.terminal_font_size =
        crate::right_panel::terminal_pty::clamp_terminal_font_size(persisted.terminal_font_size);
    settings.terminal_ligatures = persisted.terminal_ligatures;
    settings.ext = persisted.ext.clone();
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ProjectUiPrefs {
    pub pinned_local: bool,
    pub pinned_global: bool,
    pub archived: bool,
    pub session_sort: String,
    pub show_archived_sessions: bool,
}

impl Default for ProjectUiPrefs {
    fn default() -> Self {
        Self {
            pinned_local: false,
            pinned_global: false,
            archived: false,
            session_sort: "recent_active".to_owned(),
            show_archived_sessions: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PersistedRightPanelTab {
    pub mode: String,
    pub browse_path: Option<String>,
    pub file_sort: String,
    pub file_sort_desc: bool,
    pub show_hidden: bool,
    pub worktrees_collapsed: bool,
    pub web_history: Vec<String>,
    pub term_shell: Option<String>,
    pub term_recent_output: Option<String>,
    pub title_override: Option<String>,
}

impl Default for PersistedRightPanelTab {
    fn default() -> Self {
        Self {
            mode: right_panel_mode_str(RightPanelMode::Launcher).to_owned(),
            browse_path: None,
            file_sort: "name".to_owned(),
            file_sort_desc: false,
            show_hidden: false,
            worktrees_collapsed: false,
            web_history: Vec::new(),
            term_shell: None,
            term_recent_output: None,
            title_override: None,
        }
    }
}

fn right_panel_mode_str(mode: RightPanelMode) -> &'static str {
    match mode {
        RightPanelMode::Launcher => "launcher",
        RightPanelMode::Files => "files",
        RightPanelMode::Apps => "apps",
        RightPanelMode::Terminal => "terminal",
        RightPanelMode::Web => "web",
        RightPanelMode::Git => "git",
        RightPanelMode::Artifacts => "artifacts",
        RightPanelMode::SideChat => "side_chat",
        RightPanelMode::Requests => "requests",
    }
}

fn parse_right_panel_mode(raw: &str) -> Option<RightPanelMode> {
    match raw {
        "launcher" => Some(RightPanelMode::Launcher),
        "files" => Some(RightPanelMode::Files),
        "apps" => Some(RightPanelMode::Apps),
        "terminal" => Some(RightPanelMode::Terminal),
        "web" => Some(RightPanelMode::Web),
        "git" => Some(RightPanelMode::Git),
        "artifacts" => Some(RightPanelMode::Artifacts),
        "side_chat" => Some(RightPanelMode::SideChat),
        "requests" => Some(RightPanelMode::Requests),
        _ => None,
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct PersistedSessionLaunch {
    pub profile_id: Option<String>,
    pub model: Option<String>,
    pub permission: Option<String>,
    pub effort: Option<String>,
    pub fast_mode: Option<bool>,
    pub ultracode: Option<bool>,
}

fn permission_str(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Manual => "manual",
        PermissionMode::AcceptEdits => "accept_edits",
        PermissionMode::ReadOnly => "read_only",
        PermissionMode::Auto => "auto",
        PermissionMode::FullAccess => "full_access",
    }
}

fn parse_permission_mode(raw: &str) -> Option<PermissionMode> {
    match raw {
        "manual" => Some(PermissionMode::Manual),
        "accept_edits" => Some(PermissionMode::AcceptEdits),
        "read_only" => Some(PermissionMode::ReadOnly),
        "auto" => Some(PermissionMode::Auto),
        "full_access" => Some(PermissionMode::FullAccess),
        _ => None,
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PersistedSessionTelemetry {
    pub live_model: Option<String>,
    pub context_window: Option<u64>,
    pub last_input_tokens: u64,
    pub last_output_tokens: u64,
    pub last_cache_read: u64,
    pub last_cache_creation: u64,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub total_cache_read: u64,
    pub total_cache_creation: u64,
    pub speed_readings: Vec<(u64, u64)>,
    pub turn_speed_tokens: u64,
    pub turn_speed_ms: u64,
    pub turn_speed_requests: u32,
    pub session_speed_tokens: u64,
    pub session_speed_ms: u64,
    pub session_speed_requests: u32,
    pub last_request_ms: u64,
    pub last_first_token_ms: Option<u64>,
    pub total_cost_microusd: Option<u64>,
    pub recent_requests: Vec<arcpi_contract::RequestMetric>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PersistedFolderPrefs {
    pub view: String,
    pub sort_field: String,
    pub sort_dir: String,
    pub group_mode: String,
    pub show_modified_col: bool,
    pub show_kind_col: bool,
    pub show_size_col: bool,
    pub modified_col_w: f32,
    pub kind_col_w: f32,
    pub size_col_w: f32,
}

impl Default for PersistedFolderPrefs {
    fn default() -> Self {
        Self::from_prefs(&FolderPrefs::default())
    }
}

impl PersistedFolderPrefs {
    pub fn from_prefs(prefs: &FolderPrefs) -> Self {
        Self {
            view: match prefs.view {
                ViewMode::Details => "details",
                ViewMode::Compact => "compact",
                ViewMode::Grid => "grid",
                ViewMode::Columns => "columns",
                ViewMode::Tiles => "tiles",
                ViewMode::Architecture => "architecture",
            }
            .to_owned(),
            sort_field: match prefs.sort_field {
                SortField::Name => "name",
                SortField::Modified => "modified",
                SortField::Kind => "kind",
                SortField::Size => "size",
            }
            .to_owned(),
            sort_dir: match prefs.sort_dir {
                SortDir::Asc => "asc",
                SortDir::Desc => "desc",
            }
            .to_owned(),
            group_mode: match prefs.group_mode {
                GroupMode::None => "none",
                GroupMode::Kind => "kind",
            }
            .to_owned(),
            show_modified_col: prefs.show_modified_col,
            show_kind_col: prefs.show_kind_col,
            show_size_col: prefs.show_size_col,
            modified_col_w: prefs.modified_col_w,
            kind_col_w: prefs.kind_col_w,
            size_col_w: prefs.size_col_w,
        }
    }

    pub fn to_prefs(&self) -> FolderPrefs {
        FolderPrefs {
            view: match self.view.as_str() {
                "compact" => ViewMode::Compact,
                "grid" => ViewMode::Grid,
                "columns" => ViewMode::Columns,
                "tiles" => ViewMode::Tiles,
                "architecture" => ViewMode::Architecture,
                _ => ViewMode::Details,
            },
            sort_field: match self.sort_field.as_str() {
                "modified" => SortField::Modified,
                "kind" => SortField::Kind,
                "size" => SortField::Size,
                _ => SortField::Name,
            },
            sort_dir: match self.sort_dir.as_str() {
                "desc" => SortDir::Desc,
                _ => SortDir::Asc,
            },
            group_mode: match self.group_mode.as_str() {
                "kind" => GroupMode::Kind,
                _ => GroupMode::None,
            },
            show_modified_col: self.show_modified_col,
            show_kind_col: self.show_kind_col,
            show_size_col: self.show_size_col,
            modified_col_w: self.modified_col_w.clamp(90.0, 240.0),
            kind_col_w: self.kind_col_w.clamp(80.0, 220.0),
            size_col_w: self.size_col_w.clamp(64.0, 160.0),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PersistedUiState {
    pub settings: PersistedSettings,
    pub sidebar_width: Option<f32>,
    pub dual_pane_enabled: bool,
    pub secondary_path: String,
    pub secondary_history: Vec<String>,
    pub secondary_history_idx: usize,
    pub folder_prefs: BTreeMap<String, PersistedFolderPrefs>,
    pub right_panel_open: bool,
    pub right_panel_expanded: bool,
    #[serde(default)]
    pub right_panel_solo: bool,
    pub right_panel_width: Option<f32>,
    pub right_panel_tabs: Vec<PersistedRightPanelTab>,
    pub right_panel_active_tab: usize,
    pub tiled_pane_tabs: Vec<String>,
    pub pane_ratios: Vec<f32>,
    pub maximized_pane_tab: Option<String>,
    pub project_prefs: BTreeMap<String, ProjectUiPrefs>,
    pub session_launch: BTreeMap<String, PersistedSessionLaunch>,
    pub session_telemetry: BTreeMap<String, PersistedSessionTelemetry>,
    pub pending_agent_handoffs: BTreeMap<String, String>,
    pub wsl_agent_versions: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)]
    pub pinned_favorite_sessions: Vec<crate::pinned_favorites::PinnedFavoriteSession>,
}

pub fn snapshot_ui_state(fm: &FmState, sidebar_width: f32) -> PersistedUiState {
    let mut project_prefs = BTreeMap::new();
    for project in &fm.host_projects {
        project_prefs.insert(
            project.path.clone(),
            ProjectUiPrefs {
                pinned_local: project.pinned_local,
                pinned_global: project.pinned_global,
                archived: project.archived,
                session_sort: session_sort_str(project.session_sort).to_owned(),
                show_archived_sessions: project.show_archived_sessions,
            },
        );
    }
    PersistedUiState {
        settings: snapshot_settings(&fm.settings),
        sidebar_width: Some(sidebar_width),
        dual_pane_enabled: fm.dual_pane_enabled,
        secondary_path: fm.secondary_path.clone(),
        secondary_history: fm.secondary_history.clone(),
        secondary_history_idx: fm.secondary_history_idx,
        folder_prefs: fm
            .folder_prefs
            .iter()
            .map(|(path, prefs)| (path.clone(), PersistedFolderPrefs::from_prefs(prefs)))
            .collect(),
        right_panel_open: fm.right_panel.open,
        right_panel_expanded: fm.right_panel.expanded,
        right_panel_solo: fm.right_panel.open && fm.right_panel.solo_mode,
        right_panel_width: fm.right_panel.custom_width,
        right_panel_tabs: fm
            .right_panel
            .tabs
            .iter()
            .map(|tab| PersistedRightPanelTab {
                mode: right_panel_mode_str(tab.mode).to_owned(),
                browse_path: tab.browse_path.clone(),
                file_sort: tab.file_sort.as_str().to_owned(),
                file_sort_desc: tab.file_sort_desc,
                show_hidden: tab.show_hidden,
                worktrees_collapsed: tab.worktrees_collapsed,
                web_history: tab.web_history.clone(),
                term_shell: tab.term_shell.clone(),
                term_recent_output: tab
                    .term_recent_output
                    .clone()
                    .or_else(|| tab.term_restore_output.clone()),
                title_override: tab.title_override.clone(),
            })
            .collect(),
        right_panel_active_tab: fm.right_panel.active_tab_idx,
        tiled_pane_tabs: fm
            .tiled_panes
            .iter()
            .filter_map(|id| {
                fm.tabs
                    .iter()
                    .find(|tab| tab.id == *id)
                    .map(|tab| tab.chat_key().to_owned())
            })
            .collect(),
        pane_ratios: fm.pane_ratios.clone(),
        maximized_pane_tab: fm.maximized_pane.and_then(|id| {
            fm.tabs
                .iter()
                .find(|tab| tab.id == id)
                .map(|tab| tab.chat_key().to_owned())
        }),
        project_prefs,
        session_launch: fm
            .launch_snapshots
            .iter()
            .map(|(key, snapshot)| {
                (
                    key.clone(),
                    PersistedSessionLaunch {
                        profile_id: snapshot
                            .profile_id
                            .as_ref()
                            .map(|id| id.as_str().to_owned()),
                        model: snapshot.model.clone(),
                        permission: snapshot.permission.map(permission_str).map(str::to_owned),
                        effort: snapshot.effort.clone(),
                        fast_mode: snapshot.fast_mode,
                        ultracode: snapshot.ultracode,
                    },
                )
            })
            .collect(),
        session_telemetry: fm
            .telemetry_snapshots
            .iter()
            .map(|(key, t)| {
                (
                    key.clone(),
                    PersistedSessionTelemetry {
                        live_model: t.live_model.clone(),
                        context_window: t.context_window,
                        last_input_tokens: t.last_input_tokens,
                        last_output_tokens: t.last_output_tokens,
                        last_cache_read: t.last_cache_read,
                        last_cache_creation: t.last_cache_creation,
                        total_input_tokens: t.total_input_tokens,
                        total_output_tokens: t.total_output_tokens,
                        total_cache_read: t.total_cache_read,
                        total_cache_creation: t.total_cache_creation,
                        speed_readings: t.speed_readings.clone(),
                        turn_speed_tokens: t.turn_speed_tokens,
                        turn_speed_ms: t.turn_speed_ms,
                        turn_speed_requests: t.turn_speed_requests,
                        session_speed_tokens: t.session_speed_tokens,
                        session_speed_ms: t.session_speed_ms,
                        session_speed_requests: t.session_speed_requests,
                        last_request_ms: t.last_request_ms,
                        last_first_token_ms: t.last_first_token_ms,
                        total_cost_microusd: t.total_cost_microusd,
                        recent_requests: t.recent_requests.iter().take(50).cloned().collect(),
                    },
                )
            })
            .collect(),
        pending_agent_handoffs: fm
            .pending_agent_handoff
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
        wsl_agent_versions: fm.wsl_agent_versions.clone(),
        pinned_favorite_sessions: fm.pinned_favorite_sessions.clone(),
    }
}

/// 构建 `layout_state` 记录：panes 保存最多 4 个已打开的真实会话标签。
pub fn build_layout_record(fm: &FmState, sidebar_width: f32) -> LayoutStateRecord {
    let mut panes: Vec<SessionId> = Vec::new();
    let ordered_tabs: Vec<&crate::fm_state::PaneTab> = if fm.is_split_active() {
        fm.tiled_panes
            .iter()
            .filter_map(|id| fm.tabs.iter().find(|tab| tab.id == *id))
            .collect()
    } else {
        fm.tabs.iter().collect()
    };
    for tab in ordered_tabs {
        if let Some(session_id) = fm.tab_db_session_id(tab) {
            if panes.len() >= 4 {
                break;
            }
            if !panes.contains(&session_id) {
                panes.push(session_id);
            }
        }
    }
    let active_session = fm
        .tabs
        .get(fm.active_tab_idx)
        .and_then(|tab| fm.tab_db_session_id(tab));
    let mut split_ratios = vec![sidebar_width];
    if fm.is_split_active() {
        split_ratios.extend(fm.pane_ratios.iter().copied());
    }
    LayoutStateRecord {
        active_space_id: fm.active_space_id(),
        sidebar_collapsed: fm.sidebar_collapsed,
        panes,
        split_ratios,
        maximized_pane_id: active_session,
        updated_at: 0,
    }
}

pub fn persist_ui_state_json(
    core: &mut AppCore,
    ui_json: &str,
    layout: &LayoutStateRecord,
) -> AppResult<()> {
    core.set_setting(UI_STATE_KEY, ui_json)?;
    core.save_layout(layout)?;
    Ok(())
}

pub fn persist_ui_state(
    core: &mut AppCore,
    ui: &PersistedUiState,
    layout: &LayoutStateRecord,
) -> AppResult<()> {
    let json = serde_json::to_string(ui).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("序列化 UI 状态失败: {err}"),
        )
    })?;
    persist_ui_state_json(core, &json, layout)
}

pub struct LoadedUi {
    pub ui: PersistedUiState,
    pub layout: LayoutStateRecord,
}

pub fn load_persisted(core: &AppCore) -> LoadedUi {
    let ui = core
        .get_setting(UI_STATE_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<PersistedUiState>(&raw).ok())
        .unwrap_or_default();
    let layout = core.get_layout().unwrap_or_default();
    LoadedUi { ui, layout }
}

pub struct RestoredUi {
    pub sidebar_width: Option<f32>,
}

/// 启动时清理占位标签（对齐 Kettu 方案）：
/// - 若已恢复到真实会话标签，移除默认 `D:\` 与多余 `新对话`，保留原焦点会话；
/// - 若未恢复到任何会话，移除默认 `D:\`，仅保留一个干净的 `新对话` 页。
pub fn finalize_startup_tabs(fm: &mut FmState) {
    let is_dummy_d = |tab: &crate::fm_state::PaneTab| {
        tab.id == 1 && tab.kind == TabKind::Workspace && tab.path == "D:\\" && tab.agent.is_none()
    };
    let has_session = fm
        .tabs
        .iter()
        .any(|tab| tab.kind == TabKind::Workspace && tab.agent.is_some());
    let active_id = fm.active_tab().id;
    if has_session {
        fm.tabs
            .retain(|tab| !is_dummy_d(tab) && tab.kind != TabKind::NewChat);
    } else {
        fm.tabs.retain(|tab| !is_dummy_d(tab));
        if fm.tabs.is_empty() {
            let id = fm.next_id;
            fm.next_id += 1;
            fm.tabs.push(crate::fm_state::PaneTab::new_chat(id));
            fm.active_tab_idx = 0;
            fm.last_chat_tab_id = Some(id);
            fm.clear_split();
            fm.focused_secondary = false;
            fm.settings_open = false;
            return;
        }
    }
    fm.active_tab_idx = fm
        .tabs
        .iter()
        .position(|tab| tab.id == active_id)
        .unwrap_or(0);
    fm.prune_split_panes();
}

/// 启动时恢复设置页偏好、侧栏分组状态与上次打开的会话标签。
pub fn restore_ui_state(core: &AppCore, fm: &mut FmState) -> RestoredUi {
    let loaded = load_persisted(core);
    apply_settings(&mut fm.settings, &loaded.ui.settings);
    fm.dual_pane_enabled = loaded.ui.dual_pane_enabled;
    if !loaded.ui.secondary_path.is_empty() {
        fm.secondary_path = loaded.ui.secondary_path.clone();
    }
    if !loaded.ui.secondary_history.is_empty() {
        fm.secondary_history = loaded.ui.secondary_history.clone();
        fm.secondary_history_idx = loaded
            .ui
            .secondary_history_idx
            .min(fm.secondary_history.len() - 1);
    }
    for (path, prefs) in &loaded.ui.folder_prefs {
        fm.folder_prefs.insert(path.clone(), prefs.to_prefs());
    }
    fm.sidebar_collapsed = loaded.layout.sidebar_collapsed;

    for project in &mut fm.host_projects {
        if let Some(prefs) = loaded.ui.project_prefs.get(&project.path) {
            project.pinned_local = prefs.pinned_local;
            project.pinned_global = prefs.pinned_global;
            project.archived = prefs.archived;
            if let Some(sort) = parse_session_sort(&prefs.session_sort) {
                project.session_sort = sort;
            }
            project.show_archived_sessions = prefs.show_archived_sessions;
        }
    }

    for session_id in loaded.layout.panes.iter().take(4) {
        if core.get_session(session_id).ok().flatten().is_none() {
            continue;
        }
        if let Some((project_name, title, agent)) = fm.find_project_session_by_db_id(session_id) {
            let _ = fm.open_session_tab_with_core(&project_name, &title, &agent, session_id, core);
        }
    }

    if let Some(active) = &loaded.layout.maximized_pane_id {
        if core.get_session(active).ok().flatten().is_some() {
            if let Some((project_name, title, agent)) = fm.find_project_session_by_db_id(active) {
                if fm
                    .open_session_tab_with_core(&project_name, &title, &agent, active, core)
                    .is_ok()
                {
                    if let Some(idx) = fm.tabs.iter().position(|tab| {
                        tab.kind == TabKind::Workspace && tab.chat_key() == active.as_str()
                    }) {
                        fm.active_tab_idx = idx;
                    }
                }
            }
        }
    }

    for (key, persisted) in &loaded.ui.session_launch {
        let snapshot = SessionLaunchSnapshot {
            profile_id: persisted.profile_id.as_deref().map(ProfileId::from_raw),
            model: persisted.model.clone(),
            permission: persisted
                .permission
                .as_deref()
                .and_then(parse_permission_mode),
            effort: persisted.effort.clone(),
            fast_mode: persisted.fast_mode,
            ultracode: persisted.ultracode,
            fork_session: false,
        };
        fm.launch_snapshots.insert(key.clone(), snapshot);
        fm.apply_launch_snapshot_to_thread(key);
    }

    fm.pending_agent_handoff = loaded
        .ui
        .pending_agent_handoffs
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();

    fm.wsl_agent_versions = loaded.ui.wsl_agent_versions.clone();
    fm.pinned_favorite_sessions = loaded.ui.pinned_favorite_sessions.clone();

    for (key, p) in &loaded.ui.session_telemetry {
        let tel = crate::fm_state::SessionTelemetry {
            live_model: p.live_model.clone(),
            context_window: p.context_window,
            last_input_tokens: p.last_input_tokens,
            last_output_tokens: p.last_output_tokens,
            last_cache_read: p.last_cache_read,
            last_cache_creation: p.last_cache_creation,
            total_input_tokens: p.total_input_tokens,
            total_output_tokens: p.total_output_tokens,
            total_cache_read: p.total_cache_read,
            total_cache_creation: p.total_cache_creation,
            speed_readings: p.speed_readings.clone(),
            turn_speed_tokens: p.turn_speed_tokens,
            turn_speed_ms: p.turn_speed_ms,
            turn_speed_requests: p.turn_speed_requests,
            session_speed_tokens: p.session_speed_tokens,
            session_speed_ms: p.session_speed_ms,
            session_speed_requests: p.session_speed_requests,
            last_request_ms: p.last_request_ms,
            last_first_token_ms: p.last_first_token_ms,
            first_token_at: None,
            total_cost_microusd: p.total_cost_microusd,
            recent_requests: p.recent_requests.clone(),
            requests_drawer_open: false,
        };
        fm.telemetry_snapshots.insert(key.clone(), tel);
        fm.apply_telemetry_snapshot_to_thread(key);
    }

    // 右侧拓展栏状态与标签在激活会话恢复之后再应用，确保挂在最终激活会话上且 Files 能读到项目目录
    fm.right_panel.open = loaded.ui.right_panel_open;
    fm.right_panel.expanded = loaded.ui.right_panel_expanded;
    fm.right_panel.solo_mode = fm.right_panel.open && loaded.ui.right_panel_solo;
    fm.right_panel.custom_width = loaded.ui.right_panel_width;
    if !loaded.ui.right_panel_tabs.is_empty() {
        let mut tabs = Vec::new();
        for persisted in &loaded.ui.right_panel_tabs {
            let Some(mode) = parse_right_panel_mode(&persisted.mode) else {
                continue;
            };
            // 未接入的占位标签不再恢复到界面（保持入口与内容一致）。
            if matches!(
                mode,
                RightPanelMode::Apps | RightPanelMode::Artifacts | RightPanelMode::SideChat
            ) {
                continue;
            }
            let mut tab = RightPanelTab::new(tabs.len() as u64 + 1, mode);
            tab.browse_path = persisted.browse_path.clone();
            tab.file_sort = crate::fm_state::FileSortField::parse(&persisted.file_sort);
            tab.file_sort_desc = persisted.file_sort_desc;
            tab.show_hidden = persisted.show_hidden;
            tab.worktrees_collapsed = persisted.worktrees_collapsed;
            tab.web_history = persisted.web_history.clone();
            let legacy_terminal_default = loaded.ui.settings.settings_version.unwrap_or(1) < 2;
            tab.term_shell =
                if legacy_terminal_default && persisted.term_shell.as_deref() == Some("cmd") {
                    None
                } else {
                    persisted
                        .term_shell
                        .as_deref()
                        .map(crate::right_panel::terminal_pty::normalize_terminal_shell_setting)
                };
            tab.term_restore_output = persisted.term_recent_output.clone();
            tab.term_recent_output = persisted.term_recent_output.clone();
            tab.title_override = persisted.title_override.clone();
            tabs.push(tab);
        }
        if !tabs.is_empty() {
            let active = loaded.ui.right_panel_active_tab.min(tabs.len() - 1);
            fm.right_panel.next_tab_id = tabs.len() as u64 + 1;
            fm.right_panel.tabs = tabs;
            for idx in 0..fm.right_panel.tabs.len() {
                fm.right_panel.active_tab_idx = idx;
                if fm.right_panel.active_mode() == RightPanelMode::Files {
                    let target = fm
                        .right_panel
                        .active_tab()
                        .and_then(|tab| tab.browse_path.clone());
                    fm.refresh_right_panel_files(target);
                }
            }
            fm.right_panel.active_tab_idx = active;
        }
    }

    // 恢复左右分屏标签与比例（必须在会话标签恢复后按线程键匹配）
    if loaded.ui.tiled_pane_tabs.len() >= 2 {
        let mut ids: Vec<u64> = Vec::new();
        for key in &loaded.ui.tiled_pane_tabs {
            if let Some(tab) = fm
                .tabs
                .iter()
                .find(|tab| tab.chat_key() == key.as_str() || &tab.path == key)
            {
                if !ids.contains(&tab.id) {
                    ids.push(tab.id);
                }
            }
        }
        if ids.len() >= 2 {
            fm.tiled_panes = ids;
            fm.pane_ratios = loaded.ui.pane_ratios.clone();
            fm.normalize_pane_ratios();
            fm.maximized_pane = loaded
                .ui
                .maximized_pane_tab
                .as_deref()
                .and_then(|key| {
                    fm.tabs
                        .iter()
                        .find(|tab| tab.chat_key() == key || tab.path == key)
                        .map(|tab| tab.id)
                })
                .filter(|id| fm.tiled_panes.contains(id));
            let active_id = fm.active_tab().id;
            if fm.tiled_panes.contains(&active_id) {
                fm.focus_pane_tab(active_id);
            } else if let Some(first) = fm.tiled_panes.first().copied() {
                fm.focus_pane_tab(first);
            }
        }
    }

    RestoredUi {
        sidebar_width: loaded
            .layout
            .split_ratios
            .first()
            .copied()
            .filter(|width| width.is_finite() && *width >= 120.0),
    }
}

fn project_index(fm: &FmState, project_id: u64) -> Option<usize> {
    fm.host_projects.iter().position(|p| p.id == project_id)
}

/// 添加项目并同步 Space（此电脑真实目录与本机 WSL UNC 目录）。
pub fn add_project(
    core: &mut AppCore,
    fm: &mut FmState,
    host: HostKind,
    raw_input: String,
) -> Option<u64> {
    let id = fm.add_host_project(host, raw_input)?;
    let info = fm
        .host_projects
        .iter()
        .find(|p| p.id == id)
        .map(|p| (p.path.clone(), p.name.clone()));
    if let Some((path, name)) = info {
        let valid_dir = match host {
            HostKind::ThisPc => Path::new(&path).is_dir(),
            HostKind::Wsl => arcpi_contract::wsl_target_for_path(&path).is_some(),
        };
        if valid_dir {
            match ensure_space_and_profile(core, &path, &name) {
                Ok((space_id, _)) => {
                    if let Some(project) = fm.host_projects.iter_mut().find(|p| p.id == id) {
                        project.db_space_id = Some(space_id);
                    }
                }
                Err(err) => {
                    tracing::warn!(error = %err.message, "persist project space failed");
                }
            }
        }
    }
    Some(id)
}

pub fn rename_project(
    core: &mut AppCore,
    fm: &mut FmState,
    project_id: u64,
    new_name: String,
) -> bool {
    let Some(idx) = project_index(fm, project_id) else {
        return false;
    };
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return false;
    }
    let host = fm.host_projects[idx].host;
    let path = fm.host_projects[idx].path.clone();
    let mut space_id = fm.host_projects[idx].db_space_id.clone();
    let valid_dir = match host {
        HostKind::ThisPc => Path::new(&path).is_dir(),
        HostKind::Wsl => arcpi_contract::wsl_target_for_path(&path).is_some(),
    };
    if space_id.is_none() && valid_dir {
        match ensure_space_and_profile(core, &path, trimmed) {
            Ok((created, _)) => {
                space_id = Some(created.clone());
                fm.host_projects[idx].db_space_id = Some(created);
            }
            Err(err) => {
                tracing::warn!(error = %err.message, "ensure project space on rename failed");
            }
        }
    }
    if let Some(space_id) = &space_id {
        if let Err(err) = core.rename_space(space_id, trimmed) {
            tracing::warn!(error = %err.message, "persist project rename failed");
            return false;
        }
    }
    fm.rename_host_project(project_id, new_name)
}

pub fn delete_project(core: &mut AppCore, fm: &mut FmState, project_id: u64) {
    let Some(idx) = project_index(fm, project_id) else {
        return;
    };
    let space_id = fm.host_projects[idx].db_space_id.clone();
    if let Some(space_id) = &space_id {
        if let Err(err) = core.soft_delete_space(space_id) {
            tracing::warn!(error = %err.message, "persist project delete failed");
            return;
        }
    }
    fm.delete_host_project(project_id);
}

pub fn rename_session(
    core: &mut AppCore,
    fm: &mut FmState,
    project_id: u64,
    session_id: u64,
    new_title: String,
) -> bool {
    let trimmed = new_title.trim();
    if trimmed.is_empty() {
        return false;
    }
    if let Some(db_id) = fm.session_db_id_in_project(project_id, session_id) {
        if let Err(err) = core.rename_session(&db_id, trimmed) {
            tracing::warn!(error = %err.message, "persist session rename failed");
            return false;
        }
    }
    fm.rename_session(project_id, session_id, new_title)
}

pub fn toggle_session_pin(core: &mut AppCore, fm: &mut FmState, project_id: u64, session_id: u64) {
    let Some(current_pinned) = fm
        .host_projects
        .iter()
        .find(|p| p.id == project_id)
        .and_then(|p| p.sessions.iter().find(|s| s.id == session_id))
        .map(|s| s.pinned)
    else {
        return;
    };
    let next_pinned = !current_pinned;
    if let Some(db_id) = fm.session_db_id_in_project(project_id, session_id) {
        let pin_state = if next_pinned {
            PinState::Pinned
        } else {
            PinState::Today
        };
        if let Err(err) = core.set_session_pin_state(&db_id, pin_state) {
            tracing::warn!(error = %err.message, "persist session pin failed");
            return;
        }
    }
    fm.toggle_session_pin(project_id, session_id);
}

pub fn toggle_session_archive(
    core: &mut AppCore,
    fm: &mut FmState,
    project_id: u64,
    session_id: u64,
) {
    let Some(current_archived) = fm
        .host_projects
        .iter()
        .find(|p| p.id == project_id)
        .and_then(|p| p.sessions.iter().find(|s| s.id == session_id))
        .map(|s| s.archived)
    else {
        return;
    };
    let next_archived = !current_archived;
    if let Some(db_id) = fm.session_db_id_in_project(project_id, session_id) {
        let result = if next_archived {
            core.archive_session(&db_id)
        } else {
            core.restore_session(&db_id)
        };
        if let Err(err) = result {
            tracing::warn!(error = %err.message, "persist session archive failed");
            return;
        }
    }
    fm.toggle_session_archive(project_id, session_id);
}

pub fn delete_session(core: &mut AppCore, fm: &mut FmState, project_id: u64, session_id: u64) {
    let db_id = fm.session_db_id_in_project(project_id, session_id);
    if let Some(db_id) = &db_id {
        if let Err(err) = core.soft_delete_session(db_id) {
            tracing::warn!(error = %err.message, "persist session delete failed");
            return;
        }
    }
    fm.delete_session(project_id, session_id);
}

/// 撤销后同步数据库状态（`fm.undo_last` 已完成内存回滚）。
pub fn apply_undo(core: &mut AppCore, fm: &FmState, action: &UndoAction) {
    match action {
        UndoAction::RestoreDeletedProject { project } => {
            if let Some(space_id) = &project.db_space_id {
                if let Err(err) = core.restore_space(space_id) {
                    tracing::warn!(error = %err.message, "restore project space failed");
                }
            }
        }
        UndoAction::RestoreArchivedSession {
            project_id,
            session_id,
        } => {
            if let Some(db_id) = fm.session_db_id_in_project(*project_id, *session_id) {
                if let Err(err) = core.restore_session(&db_id) {
                    tracing::warn!(error = %err.message, "restore archived session failed");
                }
            }
        }
        UndoAction::RestoreDeletedSession { session, .. } => {
            if let Some(db_id) = &session.db_session_id {
                if let Err(err) = core.restore_deleted_session(db_id) {
                    tracing::warn!(error = %err.message, "restore deleted session failed");
                }
            }
        }
        UndoAction::RestoreArchivedProject { .. } => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fm_state::FileSortField;
    use crate::live_session::ClaudeLiveStore;

    fn cwd_string() -> String {
        std::env::current_dir()
            .expect("cwd")
            .to_string_lossy()
            .into_owned()
    }

    fn create_persisted_session(core: &mut AppCore, cwd: &str, title: &str) -> SessionId {
        let mut store = ClaudeLiveStore::new();
        store
            .create_claude_session(core, cwd, "arcpi", title)
            .expect("create session")
            .id
    }

    #[test]
    fn right_panel_solo_mode_persists_and_clears_on_close() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let mut fm = FmState::new();
        fm.toggle_right_panel_solo();
        assert!(fm.right_panel.open);
        assert!(fm.right_panel.solo_mode);
        assert_eq!(fm.right_panel.active_mode(), RightPanelMode::Launcher);

        let ui = snapshot_ui_state(&fm, 260.0);
        let layout = build_layout_record(&fm, 260.0);
        persist_ui_state(&mut core, &ui, &layout).expect("persist solo state");

        let mut restored = FmState::new();
        let _ = restore_ui_state(&core, &mut restored);
        assert!(restored.right_panel.open);
        assert!(restored.right_panel.solo_mode);

        restored.close_right_panel();
        assert!(!restored.right_panel.open);
        assert!(!restored.right_panel.solo_mode);

        restored.toggle_right_panel_solo();
        assert!(restored.right_panel.solo_mode);
        while !restored.right_panel.tabs.is_empty() {
            restored.close_right_panel_tab(0);
        }
        assert!(!restored.right_panel.open);
        assert!(!restored.right_panel.solo_mode);
    }

    #[test]
    fn pinned_favorite_sessions_persist_and_deduplicate() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let mut fm = FmState::new();
        let fav = crate::pinned_favorites::PinnedFavoriteSession {
            chat_key: "arcpi/测试会话".to_owned(),
            title: "测试会话".to_owned(),
            agent: "Claude Code".to_owned(),
            project_name: "arcpi".to_owned(),
            db_session_id: None,
        };
        assert!(fm.pin_session_to_favorites(fav.clone()));
        assert!(!fm.pin_session_to_favorites(fav.clone()));
        assert!(fm.is_session_pinned_to_favorites("arcpi/测试会话"));
        assert_eq!(fm.pinned_favorite_sessions.len(), 1);

        let ui = snapshot_ui_state(&fm, 260.0);
        let layout = build_layout_record(&fm, 260.0);
        persist_ui_state(&mut core, &ui, &layout).expect("persist pinned favorites");

        let mut restored = FmState::new();
        let _ = restore_ui_state(&core, &mut restored);
        assert_eq!(restored.pinned_favorite_sessions, vec![fav]);
        assert!(restored.unpin_session_from_favorites("arcpi/测试会话"));
        assert!(restored.pinned_favorite_sessions.is_empty());
    }

    #[test]
    fn settings_layout_and_ui_prefs_roundtrip() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let cwd = cwd_string();
        let mut fm = FmState::new();
        let pid =
            add_project(&mut core, &mut fm, HostKind::ThisPc, cwd.clone()).expect("add project");
        let space = core
            .find_space_by_root_dir(&cwd)
            .expect("find space")
            .expect("space created");
        assert_eq!(
            fm.host_projects
                .iter()
                .find(|p| p.id == pid)
                .expect("project")
                .db_space_id
                .as_ref(),
            Some(&space.id)
        );

        let session_id = create_persisted_session(&mut core, &cwd, "持久化测试");
        fm.restore_sessions_from_core(&core);
        let (project_name, title, agent) = fm
            .find_project_session_by_db_id(&session_id)
            .expect("sidebar session");
        fm.open_session_tab_with_core(&project_name, &title, &agent, &session_id, &core)
            .expect("open session tab");

        fm.settings.stream_markdown = false;
        fm.settings.reduce_motion = true;
        fm.settings.tab_strip_place = TabStripPlace::OwnRow;
        fm.dual_pane_enabled = true;
        fm.sidebar_collapsed = true;
        fm.right_panel.open = true;
        fm.right_panel.expanded = true;
        fm.right_panel.custom_width = Some(512.0);
        let mut files_tab = RightPanelTab::new(1, RightPanelMode::Files);
        files_tab.file_sort = FileSortField::Modified;
        files_tab.file_sort_desc = true;
        files_tab.show_hidden = true;
        let mut git_tab = RightPanelTab::new(2, RightPanelMode::Git);
        git_tab.worktrees_collapsed = true;
        let mut web_tab = RightPanelTab::new(3, RightPanelMode::Web);
        web_tab.web_history = vec!["https://example.com".to_owned()];
        web_tab.term_shell = Some("powershell".to_owned());
        fm.right_panel.tabs = vec![files_tab, git_tab, web_tab];
        fm.right_panel.active_tab_idx = 1;
        if let Some(project) = fm.host_projects.iter_mut().find(|p| p.id == pid) {
            project.archived = true;
            project.pinned_local = true;
            project.session_sort = SessionSortMode::Name;
        }

        fm.secondary_path = cwd.clone();
        fm.secondary_history = vec![cwd.clone(), "C:\\".to_owned()];
        fm.secondary_history_idx = 1;
        let prefs = FolderPrefs {
            view: ViewMode::Grid,
            sort_field: SortField::Size,
            sort_dir: SortDir::Desc,
            modified_col_w: 182.0,
            kind_col_w: 155.0,
            size_col_w: 120.0,
            ..FolderPrefs::default()
        };
        fm.folder_prefs.insert(cwd.clone(), prefs);
        let ui = snapshot_ui_state(&fm, 321.0);
        let layout = build_layout_record(&fm, 321.0);
        assert!(layout.panes.contains(&session_id));
        assert_eq!(layout.maximized_pane_id.as_ref(), Some(&session_id));
        persist_ui_state(&mut core, &ui, &layout).expect("persist");

        let mut fm2 = FmState::new();
        fm2.restore_sessions_from_core(&core);
        let restored = restore_ui_state(&core, &mut fm2);
        assert_eq!(restored.sidebar_width, Some(321.0));
        assert!(!fm2.settings.stream_markdown);
        assert!(fm2.settings.reduce_motion);
        assert_eq!(fm2.settings.tab_strip_place, TabStripPlace::OwnRow);
        assert!(fm2.dual_pane_enabled);
        assert!(fm2.sidebar_collapsed);
        assert!(fm2.right_panel.open);
        assert_eq!(fm2.right_panel.custom_width, Some(512.0));
        let modes: Vec<RightPanelMode> = fm2.right_panel.tabs.iter().map(|tab| tab.mode).collect();
        assert_eq!(
            modes,
            vec![
                RightPanelMode::Files,
                RightPanelMode::Git,
                RightPanelMode::Web
            ]
        );
        assert!(fm2.right_panel.expanded);
        assert_eq!(fm2.right_panel.active_tab_idx, 1);
        assert_eq!(fm2.right_panel.tabs[0].file_sort, FileSortField::Modified);
        assert!(fm2.right_panel.tabs[0].file_sort_desc);
        assert!(fm2.right_panel.tabs[0].show_hidden);
        assert!(fm2.right_panel.tabs[1].worktrees_collapsed);
        assert_eq!(
            fm2.right_panel.tabs[2].web_history,
            vec!["https://example.com".to_owned()]
        );
        assert_eq!(
            fm2.right_panel.tabs[2].term_shell.as_deref(),
            Some("powershell")
        );
        // 文件标签页从会话所属项目目录恢复并重新列出内容
        let files_tab = &fm2.right_panel.tabs[0];
        assert_eq!(files_tab.browse_path.as_deref(), Some(cwd.as_str()));
        assert!(files_tab.load_error.is_none());
        let restored_project = fm2
            .host_projects
            .iter()
            .find(|p| p.db_space_id.as_ref() == Some(&space.id))
            .expect("restored project");
        assert!(restored_project.archived);
        assert!(restored_project.pinned_local);
        assert_eq!(restored_project.session_sort, SessionSortMode::Name);
        assert!(fm2.tabs.iter().any(|tab| {
            tab.kind == TabKind::Workspace && tab.path == format!("{project_name}/{title}")
        }));
    }

    #[test]
    fn wsl_project_space_persists_and_restores_as_wsl_host() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let mut fm = FmState::new();
        let wsl_root = r"\\wsl.localhost\Ubuntu-24.04\home\dev\arcpi";
        let pid = add_project(&mut core, &mut fm, HostKind::Wsl, wsl_root.to_owned())
            .expect("add wsl project");
        let space = core
            .find_space_by_root_dir(wsl_root)
            .expect("find wsl space")
            .expect("wsl space created");
        let project = fm
            .host_projects
            .iter()
            .find(|p| p.id == pid)
            .expect("wsl project");
        assert_eq!(project.host, HostKind::Wsl);
        assert_eq!(project.db_space_id.as_ref(), Some(&space.id));

        let session_id = create_persisted_session(&mut core, wsl_root, "WSL 持久化测试");
        let mut fm2 = FmState::new();
        fm2.restore_sessions_from_core(&core);
        let restored = fm2
            .host_projects
            .iter()
            .find(|p| p.db_space_id.as_ref() == Some(&space.id))
            .expect("restored wsl project");
        assert_eq!(restored.host, HostKind::Wsl);
        assert_eq!(restored.path, wsl_root);
        let (project_name, title, agent) = fm2
            .find_project_session_by_db_id(&session_id)
            .expect("wsl sidebar session");
        fm2.open_session_tab_with_core(&project_name, &title, &agent, &session_id, &core)
            .expect("open wsl session tab");
        assert_eq!(fm2.active_space_id(), Some(space.id));
    }

    #[test]
    fn split_pane_layout_persists_and_restores() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let cwd = cwd_string();
        let mut fm = FmState::new();
        add_project(&mut core, &mut fm, HostKind::ThisPc, cwd.clone()).expect("add project");
        let first = create_persisted_session(&mut core, &cwd, "分屏一");
        let second = create_persisted_session(&mut core, &cwd, "分屏二");
        fm.restore_sessions_from_core(&core);
        for session_id in [&first, &second] {
            let (project_name, title, agent) = fm
                .find_project_session_by_db_id(session_id)
                .expect("sidebar session");
            fm.open_session_tab_with_core(&project_name, &title, &agent, session_id, &core)
                .expect("open tab");
        }
        let first_tab = fm
            .tabs
            .iter()
            .find(|tab| tab.chat_key() == first.as_str())
            .expect("first tab")
            .id;
        let second_tab = fm
            .tabs
            .iter()
            .find(|tab| tab.chat_key() == second.as_str())
            .expect("second tab")
            .id;
        fm.start_split_with(first_tab, second_tab);
        fm.pane_ratios = vec![0.3, 0.7];
        fm.toggle_maximized_pane(first_tab);
        let ui = snapshot_ui_state(&fm, 300.0);
        let layout = build_layout_record(&fm, 300.0);
        assert_eq!(layout.panes, vec![first.clone(), second.clone()]);
        assert!(layout.split_ratios.len() >= 3);
        persist_ui_state(&mut core, &ui, &layout).expect("persist");

        let mut fm2 = FmState::new();
        fm2.restore_sessions_from_core(&core);
        restore_ui_state(&core, &mut fm2);
        assert_eq!(fm2.tiled_panes.len(), 2);
        let keys: Vec<String> = fm2
            .tiled_panes
            .iter()
            .filter_map(|id| fm2.tabs.iter().find(|tab| tab.id == *id))
            .map(|tab| tab.chat_key().to_owned())
            .collect();
        assert_eq!(
            keys,
            vec![first.as_str().to_owned(), second.as_str().to_owned()]
        );
        assert!((fm2.pane_ratios[0] - 0.3).abs() < 0.001);
        assert!((fm2.pane_ratios[1] - 0.7).abs() < 0.001);
        assert_eq!(
            fm2.maximized_pane,
            Some(
                *fm2.tiled_panes
                    .iter()
                    .find(|id| fm2
                        .tabs
                        .iter()
                        .any(|tab| tab.id == **id && tab.chat_key() == first.as_str()))
                    .expect("first restored pane")
            )
        );
    }

    #[test]
    fn sidebar_project_ops_persist_and_undo() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let cwd = cwd_string();
        let mut fm = FmState::new();
        let pid =
            add_project(&mut core, &mut fm, HostKind::ThisPc, cwd.clone()).expect("add project");
        let space = core
            .find_space_by_root_dir(&cwd)
            .expect("find")
            .expect("exists");

        assert!(rename_project(
            &mut core,
            &mut fm,
            pid,
            "重命名后的项目".to_owned()
        ));
        assert_eq!(
            core.get_space(&space.id)
                .expect("get")
                .expect("exists")
                .name,
            "重命名后的项目"
        );

        delete_project(&mut core, &mut fm, pid);
        assert!(core.get_space(&space.id).expect("get").is_none());
        assert!(!fm.host_projects.iter().any(|p| p.id == pid));
        let action = fm.undo_last().expect("undo delete project");
        assert!(matches!(action, UndoAction::RestoreDeletedProject { .. }));
        apply_undo(&mut core, &fm, &action);
        assert!(core.get_space(&space.id).expect("get").is_some());
        assert!(fm.host_projects.iter().any(|p| p.id == pid));
    }

    #[test]
    fn sidebar_session_ops_persist_and_undo() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let cwd = cwd_string();
        let mut fm = FmState::new();
        let pid =
            add_project(&mut core, &mut fm, HostKind::ThisPc, cwd.clone()).expect("add project");
        let session_id = create_persisted_session(&mut core, &cwd, "原会话");
        fm.restore_sessions_from_core(&core);

        let ui_session_id = fm
            .host_projects
            .iter()
            .find(|p| p.id == pid)
            .and_then(|p| {
                p.sessions
                    .iter()
                    .find(|s| s.db_session_id.as_ref() == Some(&session_id))
                    .map(|s| s.id)
            })
            .expect("session in project");

        assert!(rename_session(
            &mut core,
            &mut fm,
            pid,
            ui_session_id,
            "新标题".to_owned()
        ));
        assert_eq!(
            core.get_session(&session_id)
                .expect("get")
                .expect("exists")
                .title,
            "新标题"
        );

        toggle_session_pin(&mut core, &mut fm, pid, ui_session_id);
        assert_eq!(
            core.get_session(&session_id)
                .expect("get")
                .expect("exists")
                .pin_state,
            PinState::Pinned
        );

        toggle_session_archive(&mut core, &mut fm, pid, ui_session_id);
        assert!(core
            .get_session(&session_id)
            .expect("get")
            .expect("exists")
            .archived_at
            .is_some());
        let action = fm.undo_last().expect("undo archive");
        assert!(matches!(action, UndoAction::RestoreArchivedSession { .. }));
        apply_undo(&mut core, &fm, &action);
        assert!(core
            .get_session(&session_id)
            .expect("get")
            .expect("exists")
            .archived_at
            .is_none());

        delete_session(&mut core, &mut fm, pid, ui_session_id);
        assert!(core.get_session(&session_id).expect("get").is_none());
        let action = fm.undo_last().expect("undo delete");
        assert!(matches!(action, UndoAction::RestoreDeletedSession { .. }));
        apply_undo(&mut core, &fm, &action);
        assert!(core.get_session(&session_id).expect("get").is_some());
        assert_eq!(
            core.get_session(&session_id)
                .expect("get")
                .expect("exists")
                .title,
            "新标题"
        );
    }

    #[test]
    fn project_ui_prefs_snapshot_roundtrip() {
        let mut fm = FmState::new();
        if let Some(project) = fm.host_projects.first_mut() {
            project.archived = true;
            project.pinned_global = true;
        }
        let prefs = snapshot_ui_state(&fm, 300.0).project_prefs;
        let first = fm.host_projects.first().expect("mock project");
        let saved = prefs.get(&first.path).expect("project prefs");
        assert!(saved.archived);
        assert!(saved.pinned_global);
    }

    #[test]
    fn same_title_sessions_use_distinct_session_thread_keys() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let cwd = cwd_string();
        let first = create_persisted_session(&mut core, &cwd, "同名会话");
        let second = create_persisted_session(&mut core, &cwd, "同名会话");
        assert_ne!(first, second);

        let mut fm = FmState::new();
        fm.restore_sessions_from_core(&core);
        for session_id in [&first, &second] {
            let (project_name, title, agent) = fm
                .find_project_session_by_db_id(session_id)
                .expect("sidebar session");
            fm.open_session_tab_with_core(&project_name, &title, &agent, session_id, &core)
                .expect("open persisted session");
        }
        assert!(fm.chat_threads.contains_key(first.as_str()));
        assert!(fm.chat_threads.contains_key(second.as_str()));
        assert_eq!(fm.active_tab().chat_key(), second.as_str());
        let session_tabs = fm
            .tabs
            .iter()
            .filter(|tab| tab.kind == TabKind::Workspace && tab.agent.is_some())
            .count();
        assert_eq!(session_tabs, 2);
    }

    #[test]
    fn terminal_shell_setting_roundtrips_and_normalizes_unknown_values() {
        let mut settings = SettingsState::default();
        assert_eq!(settings.terminal_shell, "powershell");
        assert_eq!(settings.terminal_font_size, 13.0);
        let persisted = PersistedSettings {
            terminal_shell: "powershell".to_owned(),
            terminal_font_size: 16.0,
            terminal_ligatures: true,
            ..Default::default()
        };
        apply_settings(&mut settings, &persisted);
        assert_eq!(settings.terminal_shell, "powershell");
        assert_eq!(settings.terminal_font_size, 16.0);
        assert!(settings.terminal_ligatures);
        assert_eq!(snapshot_settings(&settings).terminal_shell, "powershell");
        assert_eq!(snapshot_settings(&settings).terminal_font_size, 16.0);
        assert!(snapshot_settings(&settings).terminal_ligatures);

        let bad = PersistedSettings {
            terminal_shell: "cmd.exe & calc".to_owned(),
            terminal_font_size: 99.0,
            terminal_ligatures: false,
            ..Default::default()
        };
        apply_settings(&mut settings, &bad);
        assert_eq!(settings.terminal_shell, "powershell");
        assert_eq!(settings.terminal_font_size, 22.0);

        let wsl = PersistedSettings {
            terminal_shell: "wsl:Ubuntu".to_owned(),
            terminal_font_size: 1.0,
            terminal_ligatures: true,
            ..Default::default()
        };
        apply_settings(&mut settings, &wsl);
        assert_eq!(settings.terminal_shell, "wsl:Ubuntu");
        assert_eq!(settings.terminal_font_size, 10.0);
        assert!(settings.terminal_ligatures);
    }

    #[test]
    fn floating_ball_setting_defaults_on_and_roundtrips() {
        let mut settings = SettingsState::default();
        assert!(settings.show_floating_ball);
        let legacy: PersistedSettings =
            serde_json::from_str("{}").expect("deserialize legacy settings");
        assert!(legacy.show_floating_ball);

        settings.show_floating_ball = false;
        let json = export_settings_json(&settings).expect("export settings");
        let mut restored = SettingsState::default();
        import_settings_json(&json, &mut restored).expect("import settings");
        assert!(!restored.show_floating_ball);
        restored.reset_all();
        assert!(restored.show_floating_ball);
    }

    #[test]
    fn legacy_settings_migrate_cmd_default_to_powershell_once() {
        let persisted: PersistedSettings = serde_json::from_str(r#"{"terminal_shell":"cmd"}"#)
            .expect("deserialize legacy settings");
        assert_eq!(persisted.settings_version, None);
        let mut settings = SettingsState::default();
        apply_settings(&mut settings, &persisted);
        assert_eq!(settings.terminal_shell, "powershell");
        assert_eq!(settings.terminal_font_size, 13.0);

        let explicit = PersistedSettings {
            settings_version: Some(2),
            terminal_shell: "cmd".to_owned(),
            terminal_ligatures: false,
            ..Default::default()
        };
        apply_settings(&mut settings, &explicit);
        assert_eq!(settings.terminal_shell, "cmd");
    }

    #[test]
    fn hidden_placeholder_right_panel_tabs_are_not_restored() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let mut fm = FmState::new();
        fm.right_panel.open = true;
        fm.right_panel.tabs = vec![
            RightPanelTab::new(1, RightPanelMode::Apps),
            RightPanelTab::new(2, RightPanelMode::Terminal),
            RightPanelTab::new(3, RightPanelMode::Requests),
        ];
        fm.right_panel.active_tab_idx = 1;
        let ui = snapshot_ui_state(&fm, 300.0);
        let layout = build_layout_record(&fm, 300.0);
        persist_ui_state(&mut core, &ui, &layout).expect("persist");
        let mut fm2 = FmState::new();
        restore_ui_state(&core, &mut fm2);
        let modes: Vec<RightPanelMode> = fm2.right_panel.tabs.iter().map(|t| t.mode).collect();
        assert!(!modes.contains(&RightPanelMode::Apps));
        assert!(modes.contains(&RightPanelMode::Terminal));
        assert!(modes.contains(&RightPanelMode::Requests));
    }

    #[test]
    fn pending_agent_handoffs_persist_roundtrip() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let mut fm = FmState::new();
        fm.pending_agent_handoff
            .insert("thread-key-1".to_owned(), "Claude Code".to_owned());
        let ui = snapshot_ui_state(&fm, 300.0);
        let layout = build_layout_record(&fm, 300.0);
        persist_ui_state(&mut core, &ui, &layout).expect("persist");

        let mut restored = FmState::new();
        restore_ui_state(&core, &mut restored);
        assert_eq!(
            restored
                .pending_agent_handoff
                .get("thread-key-1")
                .map(String::as_str),
            Some("Claude Code")
        );
    }

    #[test]
    fn session_launch_snapshot_persists_and_applies_to_restored_thread() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let cwd = cwd_string();
        let session_id = create_persisted_session(&mut core, &cwd, "快照会话");
        let mut fm = FmState::new();
        fm.restore_sessions_from_core(&core);
        let (project_name, title, agent) = fm
            .find_project_session_by_db_id(&session_id)
            .expect("sidebar session");
        fm.open_session_tab_with_core(&project_name, &title, &agent, &session_id, &core)
            .expect("open session");
        let key = session_id.as_str().to_owned();
        let profile_id = ProfileId::from_raw("profile-snapshot-1");
        fm.set_session_launch_snapshot(
            &key,
            SessionLaunchSnapshot {
                profile_id: Some(profile_id.clone()),
                model: Some("gpt-5.3-codex".to_owned()),
                permission: Some(PermissionMode::AcceptEdits),
                effort: Some("high".to_owned()),
                fast_mode: Some(true),
                ultracode: Some(false),
                fork_session: false,
            },
        );
        let ui = snapshot_ui_state(&fm, 300.0);
        let layout = build_layout_record(&fm, 300.0);
        persist_ui_state(&mut core, &ui, &layout).expect("persist");

        let mut fm2 = FmState::new();
        fm2.restore_sessions_from_core(&core);
        restore_ui_state(&core, &mut fm2);
        let snapshot = fm2.launch_snapshots.get(&key).expect("snapshot restored");
        assert_eq!(snapshot.profile_id.as_ref(), Some(&profile_id));
        assert_eq!(snapshot.model.as_deref(), Some("gpt-5.3-codex"));
        assert_eq!(snapshot.permission, Some(PermissionMode::AcceptEdits));
        assert_eq!(snapshot.effort.as_deref(), Some("high"));
        assert_eq!(snapshot.fast_mode, Some(true));
        assert_eq!(snapshot.ultracode, Some(false));
        let thread = fm2.chat_threads.get(&key).expect("restored thread");
        assert_eq!(thread.launch_model.as_deref(), Some("gpt-5.3-codex"));
        assert_eq!(thread.launch_permission, Some(PermissionMode::AcceptEdits));
        assert_eq!(thread.launch_effort.as_deref(), Some("high"));
        assert_eq!(thread.launch_fast_mode, Some(true));
    }

    #[test]
    fn finalize_startup_tabs_drops_dummy_d_and_extra_new_chat() {
        // 无历史会话时，去掉默认 D:\，只保留单个新对话
        let mut empty = FmState::new();
        finalize_startup_tabs(&mut empty);
        assert_eq!(empty.tabs.len(), 1);
        assert_eq!(empty.tabs[0].kind, TabKind::NewChat);

        // 有恢复的真实会话时，同时去掉 D:\ 和多余新对话，保留会话焦点
        let mut restored = FmState::new();
        restored.open_new_chat_tab(None);
        restored.open_session_tab("arcpi", "分析本项目", "Claude");
        let expected_id = restored.active_tab().id;
        finalize_startup_tabs(&mut restored);
        assert_eq!(restored.tabs.len(), 1);
        assert_eq!(restored.active_tab().id, expected_id);
        assert_eq!(restored.active_tab().agent.as_deref(), Some("Claude"));
    }

    #[test]
    fn session_telemetry_persists_and_restores_across_restart() {
        let mut core = AppCore::open_in_memory().expect("core");
        let mut fm = FmState::new();
        let key = "sess-tel-1".to_owned();
        fm.telemetry_snapshots.insert(
            key.clone(),
            crate::fm_state::SessionTelemetry {
                live_model: Some("claude-opus-5.5".to_owned()),
                context_window: Some(1_000_000),
                last_input_tokens: 1_000,
                last_output_tokens: 314,
                last_cache_read: 138_000,
                last_cache_creation: 2_000,
                total_input_tokens: 1_000,
                total_output_tokens: 314,
                total_cache_read: 138_000,
                total_cache_creation: 2_000,
                speed_readings: vec![(314, 18_300)],
                turn_speed_tokens: 314,
                turn_speed_ms: 18_300,
                turn_speed_requests: 1,
                session_speed_tokens: 314,
                session_speed_ms: 18_300,
                session_speed_requests: 1,
                last_request_ms: 18_300,
                last_first_token_ms: Some(14_900),
                first_token_at: None,
                total_cost_microusd: Some(42_000),
                recent_requests: Vec::new(),
                requests_drawer_open: false,
            },
        );
        let ui = snapshot_ui_state(&fm, 260.0);
        let layout = build_layout_record(&fm, 260.0);
        persist_ui_state(&mut core, &ui, &layout).expect("save ui");

        let mut fm2 = FmState::new();
        let _ = fm2
            .chat_threads
            .entry(key.clone())
            .or_insert_with(|| crate::fm_state::ChatThread::live_for("hi"));
        let _ = restore_ui_state(&core, &mut fm2);
        let t = fm2.ensure_chat_thread(&key);
        assert_eq!(t.telemetry.live_model.as_deref(), Some("claude-opus-5.5"));
        assert_eq!(t.context_pct, 14);
        assert_eq!(t.tok_per_sec, 17);
        assert_eq!(t.telemetry.speed_readings.len(), 1);
    }

    #[test]
    fn settings_export_import_and_reset_all_roundtrip() {
        let s = SettingsState {
            enter_to_send: false,
            ext: crate::settings_extras::ExtendedSettings {
                code_block_wrap: true,
                notify_on_error: false,
                new_session_workspace: crate::settings_extras::NewSessionWorkspace::Worktree,
                ..Default::default()
            },
            ..Default::default()
        };
        let json = export_settings_json(&s).expect("export json");

        let mut restored = SettingsState::default();
        import_settings_json(&json, &mut restored).expect("import json");
        assert!(!restored.enter_to_send);
        assert!(restored.ext.code_block_wrap);
        assert!(!restored.ext.notify_on_error);
        assert_eq!(
            restored.ext.new_session_workspace,
            crate::settings_extras::NewSessionWorkspace::Worktree
        );
        assert!(import_settings_json("not-json", &mut restored).is_err());

        restored.active = crate::fm_state::SettingsCategory::Storage;
        restored.reset_all();
        assert_eq!(restored.active, crate::fm_state::SettingsCategory::Storage);
        assert!(restored.enter_to_send);
        assert!(!restored.ext.code_block_wrap);
        assert!(restored.ext.notify_on_error);
    }

    #[test]
    fn remote_access_settings_roundtrip_and_lan_requires_enabled() {
        let mut settings = SettingsState::default();
        assert!(!settings.remote_enabled);
        assert!(!settings.remote_allow_lan);
        assert_eq!(settings.remote_port, 4567);
        settings.remote_enabled = true;
        settings.remote_allow_lan = true;
        settings.remote_port = 9567;
        let json = export_settings_json(&settings).expect("export settings");
        let mut restored = SettingsState::default();
        import_settings_json(&json, &mut restored).expect("import settings");
        assert!(restored.remote_enabled);
        assert!(restored.remote_allow_lan);
        assert_eq!(restored.remote_port, 9567);

        let mut legacy: PersistedSettings = serde_json::from_str("{}").expect("legacy defaults");
        assert!(!legacy.remote_enabled);
        assert!(!legacy.remote_allow_lan);
        assert_eq!(legacy.remote_port, 4567);
        legacy.remote_enabled = false;
        legacy.remote_allow_lan = true;
        legacy.remote_port = 80;
        apply_settings(&mut restored, &legacy);
        assert!(!restored.remote_enabled);
        assert!(!restored.remote_allow_lan);
        assert_eq!(restored.remote_port, 4567);

        restored.remote_enabled = true;
        restored.remote_allow_lan = true;
        restored.remote_port = 14567;
        restored.reset_all();
        assert!(!restored.remote_enabled);
        assert!(!restored.remote_allow_lan);
        assert_eq!(restored.remote_port, 4567);
    }

    #[test]
    fn persisted_ui_state_snapshot_is_deterministic_with_multiple_entries() {
        let mut fm = FmState::new();
        for i in 0..4 {
            let path = format!(r"C:\proj_{i}");
            fm.add_host_project(HostKind::ThisPc, path.clone());
            fm.folder_prefs.insert(path.clone(), FolderPrefs::default());
            fm.launch_snapshots.insert(
                format!("key_{i}"),
                SessionLaunchSnapshot {
                    profile_id: Some(ProfileId::from_raw(format!("prof_{i}"))),
                    model: Some(format!("model-{i}")),
                    permission: Some(PermissionMode::Manual),
                    effort: Some("medium".to_owned()),
                    fast_mode: Some(i % 2 == 0),
                    ultracode: Some(false),
                    fork_session: false,
                },
            );
            fm.telemetry_snapshots.insert(
                format!("key_{i}"),
                crate::fm_state::SessionTelemetry {
                    live_model: Some(format!("claude-{i}")),
                    total_input_tokens: 100 * i as u64,
                    ..Default::default()
                },
            );
            fm.pending_agent_handoff
                .insert(format!("key_{i}"), format!("handoff_{i}"));
        }
        let baseline =
            serde_json::to_string(&snapshot_ui_state(&fm, 240.0)).expect("serialize baseline");
        for _ in 0..20 {
            let next =
                serde_json::to_string(&snapshot_ui_state(&fm, 240.0)).expect("serialize repeat");
            assert_eq!(next, baseline);
        }
    }

    #[test]
    fn wsl_agent_versions_persist_roundtrip_without_touching_local_profiles() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let mut fm = FmState::new();
        fm.wsl_agent_versions
            .entry("Ubuntu-24.04".to_owned())
            .or_default()
            .insert("claude".to_owned(), "2.1.332 (Claude Code)".to_owned());
        fm.wsl_agent_versions
            .entry("Ubuntu-24.04".to_owned())
            .or_default()
            .insert("codex".to_owned(), "未安装".to_owned());

        let ui = snapshot_ui_state(&fm, 240.0);
        let layout = build_layout_record(&fm, 240.0);
        persist_ui_state(&mut core, &ui, &layout).expect("persist ui");

        let mut restored = FmState::new();
        let _ = restore_ui_state(&core, &mut restored);
        let versions = restored
            .wsl_agent_versions
            .get("Ubuntu-24.04")
            .expect("restored ubuntu versions");
        assert_eq!(
            versions.get("claude").map(String::as_str),
            Some("2.1.332 (Claude Code)")
        );
        assert_eq!(versions.get("codex").map(String::as_str), Some("未安装"));
        assert!(restored
            .profiles
            .iter()
            .all(|p| p.detected_version.is_none()));
    }
}
