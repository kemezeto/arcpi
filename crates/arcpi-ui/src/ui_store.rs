use std::collections::BTreeMap;
use std::path::Path;

use arcpi_contract::{
    AppError, AppErrorCode, AppResult, PermissionMode, PinState, ProfileId, SessionId,
};
use arcpi_core::{AppCore, LayoutStateRecord};
use serde::{Deserialize, Serialize};

use crate::fm_state::{
    ApprovalMode, FmState, FolderPrefs, GroupMode, HostKind, ProjectSortMode, RightPanelMode,
    RightPanelTab, SessionLaunchSnapshot, SessionSortMode, SettingsState, SidebarSectionId,
    SortDir, SortField, TabKind, TabStripPlace, UndoAction, ViewMode,
};
use crate::host_registry::HostFilter;
use crate::live_session::ensure_space_and_profile;

pub const UI_STATE_KEY: &str = "ui_state";

mod mutations;
mod restore;
mod settings;

pub use mutations::*;
pub use restore::*;
pub use settings::*;
use settings::{parse_session_sort, session_sort_str};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ProjectUiPrefs {
    pub pinned_local: bool,
    pub pinned_global: bool,
    pub archived: bool,
    pub session_sort: String,
    pub show_archived_sessions: bool,
    #[serde(default)]
    pub expanded: Option<bool>,
}

impl Default for ProjectUiPrefs {
    fn default() -> Self {
        Self {
            pinned_local: false,
            pinned_global: false,
            archived: false,
            session_sort: "recent_active".to_owned(),
            show_archived_sessions: false,
            expanded: None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct PersistedSidebarSection {
    pub id: String,
    pub visible: bool,
    pub expanded: bool,
}

fn approval_mode_str(mode: ApprovalMode) -> &'static str {
    match mode {
        ApprovalMode::AskBeforeEdit => "ask_before_edit",
        ApprovalMode::AcceptEdits => "accept_edits",
        ApprovalMode::PlanOnly => "plan_only",
        ApprovalMode::Auto => "auto",
        ApprovalMode::FullAccess => "full_access",
    }
}

fn parse_approval_mode(raw: &str) -> Option<ApprovalMode> {
    match raw {
        "ask_before_edit" => Some(ApprovalMode::AskBeforeEdit),
        "accept_edits" => Some(ApprovalMode::AcceptEdits),
        "plan_only" => Some(ApprovalMode::PlanOnly),
        "auto" => Some(ApprovalMode::Auto),
        "full_access" => Some(ApprovalMode::FullAccess),
        _ => None,
    }
}

fn host_kind_str(host: HostKind) -> &'static str {
    match host {
        HostKind::ThisPc => "this_pc",
        HostKind::Wsl => "wsl",
    }
}

fn parse_host_kind(raw: &str) -> Option<HostKind> {
    match raw {
        "this_pc" => Some(HostKind::ThisPc),
        "wsl" => Some(HostKind::Wsl),
        _ => None,
    }
}

fn sidebar_section_id_str(id: SidebarSectionId) -> &'static str {
    match id {
        SidebarSectionId::Home => "home",
        SidebarSectionId::Favorites => "favorites",
        SidebarSectionId::Bot => "bot",
        SidebarSectionId::ThisPc => "this_pc",
        SidebarSectionId::Wsl => "wsl",
    }
}

fn parse_sidebar_section_id(raw: &str) -> Option<SidebarSectionId> {
    match raw {
        "home" => Some(SidebarSectionId::Home),
        "favorites" => Some(SidebarSectionId::Favorites),
        "bot" => Some(SidebarSectionId::Bot),
        "this_pc" => Some(SidebarSectionId::ThisPc),
        "wsl" => Some(SidebarSectionId::Wsl),
        _ => None,
    }
}

fn host_filter_str(filter: &HostFilter) -> String {
    match filter {
        HostFilter::All => "all".to_owned(),
        HostFilter::Local => "local".to_owned(),
        HostFilter::WslAll => "wsl_all".to_owned(),
        HostFilter::WslDistro(d) => format!("wsl:{d}"),
        HostFilter::Remote(id) => format!("remote:{id}"),
    }
}

fn parse_host_filter(raw: &str) -> Option<HostFilter> {
    match raw {
        "all" => Some(HostFilter::All),
        "local" => Some(HostFilter::Local),
        "wsl_all" => Some(HostFilter::WslAll),
        other => {
            if let Some(d) = other.strip_prefix("wsl:") {
                (!d.trim().is_empty()).then(|| HostFilter::WslDistro(d.to_owned()))
            } else if let Some(id) = other.strip_prefix("remote:") {
                (!id.trim().is_empty()).then(|| HostFilter::Remote(id.to_owned()))
            } else {
                None
            }
        }
    }
}

fn project_sort_str(mode: ProjectSortMode) -> &'static str {
    match mode {
        ProjectSortMode::Recent => "recent",
        ProjectSortMode::Manual => "manual",
    }
}

fn parse_project_sort(raw: &str) -> Option<ProjectSortMode> {
    match raw {
        "recent" => Some(ProjectSortMode::Recent),
        "manual" => Some(ProjectSortMode::Manual),
        _ => None,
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

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct PersistedNewChatDraft {
    pub agent: Option<String>,
    pub model_name: Option<String>,
    pub model_explicit: bool,
    pub effort: Option<String>,
    pub fast_mode: bool,
    pub ultracode: bool,
    #[serde(default)]
    pub approval: Option<String>,
    #[serde(default)]
    pub host: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PersistedUiState {
    pub settings: PersistedSettings,
    #[serde(default)]
    pub new_chat: PersistedNewChatDraft,
    #[serde(default)]
    pub claude_models: Vec<arcpi_contract::AgentModelInfo>,
    #[serde(default)]
    pub codex_models: Vec<arcpi_contract::AgentModelInfo>,
    #[serde(default)]
    pub pi_models: Vec<arcpi_contract::AgentModelInfo>,
    #[serde(default)]
    pub extra_agent_models: std::collections::BTreeMap<String, Vec<arcpi_contract::AgentModelInfo>>,
    #[serde(default)]
    pub claude_commands: Vec<arcpi_contract::AgentCommandInfo>,
    #[serde(default)]
    pub codex_commands: Vec<arcpi_contract::AgentCommandInfo>,
    #[serde(default)]
    pub pi_commands: Vec<arcpi_contract::AgentCommandInfo>,
    #[serde(default)]
    pub extra_agent_commands:
        std::collections::BTreeMap<String, Vec<arcpi_contract::AgentCommandInfo>>,
    #[serde(default)]
    pub sidebar_sections: Vec<PersistedSidebarSection>,
    #[serde(default)]
    pub collapsed_remote_peers: Vec<String>,
    #[serde(default)]
    pub sidebar_host_filter: Option<String>,
    #[serde(default)]
    pub this_pc_sort: Option<String>,
    #[serde(default)]
    pub wsl_sort: Option<String>,
    #[serde(default)]
    pub show_hidden: bool,
    #[serde(default)]
    pub composer_height: f32,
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
    pub remote_peers: Vec<arcpi_host::RemotePeerRecord>,
    #[serde(default)]
    pub pinned_favorite_sessions: Vec<crate::pinned_favorites::PinnedFavoriteSession>,
    #[serde(default)]
    pub floating_ball_pos: Option<(f32, f32)>,
    #[serde(default)]
    pub onboarding: crate::onboarding_ui::OnboardingState,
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
                expanded: Some(project.expanded),
            },
        );
    }
    let mut collapsed_remote_peers: Vec<String> =
        fm.collapsed_remote_peers.iter().cloned().collect();
    collapsed_remote_peers.sort();
    PersistedUiState {
        settings: snapshot_settings(&fm.settings),
        new_chat: PersistedNewChatDraft {
            agent: Some(fm.new_chat.agent.clone()),
            model_name: Some(fm.new_chat.model_name.clone()),
            model_explicit: fm.new_chat.model_explicit,
            effort: Some(fm.new_chat.effort.cli_value().to_owned()),
            fast_mode: fm.new_chat.fast_mode,
            ultracode: fm.new_chat.ultracode,
            approval: Some(approval_mode_str(fm.new_chat.approval).to_owned()),
            host: Some(host_kind_str(fm.new_chat.host).to_owned()),
        },
        claude_models: fm.claude_models.clone(),
        codex_models: fm.codex_models.clone(),
        pi_models: fm.pi_models.clone(),
        extra_agent_models: fm.extra_agent_models.clone(),
        claude_commands: fm.claude_commands.clone(),
        codex_commands: fm.codex_commands.clone(),
        pi_commands: fm.pi_commands.clone(),
        extra_agent_commands: fm.extra_agent_commands.clone(),
        sidebar_sections: fm
            .sidebar_sections
            .iter()
            .map(|s| PersistedSidebarSection {
                id: sidebar_section_id_str(s.id).to_owned(),
                visible: s.visible,
                expanded: s.expanded,
            })
            .collect(),
        collapsed_remote_peers,
        sidebar_host_filter: Some(host_filter_str(&fm.sidebar_host_filter)),
        this_pc_sort: Some(project_sort_str(fm.this_pc_sort).to_owned()),
        wsl_sort: Some(project_sort_str(fm.wsl_sort).to_owned()),
        show_hidden: fm.show_hidden,
        composer_height: fm.composer_height,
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
        remote_peers: fm.persisted_remote_peers.clone(),
        pinned_favorite_sessions: fm.pinned_favorite_sessions.clone(),
        floating_ball_pos: fm.floating_ball_pos,
        onboarding: fm.onboarding.clone(),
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

    #[test]
    fn remote_peers_persist_roundtrip() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let mut fm = FmState::new();
        fm.persisted_remote_peers = vec![arcpi_host::RemotePeerRecord {
            host_id: "host-abc".to_owned(),
            name: "MacBook-Pro".to_owned(),
            os: "macos".to_owned(),
            arch: "aarch64".to_owned(),
            public_key: "pub-abc".to_owned(),
            addresses: vec!["192.168.1.20:4567".to_owned()],
            relay_url: None,
        }];
        let ui = snapshot_ui_state(&fm, 240.0);
        let layout = build_layout_record(&fm, 240.0);
        persist_ui_state(&mut core, &ui, &layout).expect("persist ui");

        let mut restored = FmState::new();
        let _ = restore_ui_state(&core, &mut restored);
        assert_eq!(restored.persisted_remote_peers.len(), 1);
        assert_eq!(restored.persisted_remote_peers[0].name, "MacBook-Pro");
        assert_eq!(restored.persisted_remote_peers[0].os, "macos");
    }

    #[test]
    fn new_chat_model_and_effort_persist_across_restart() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let mut fm = FmState::new();
        fm.new_chat.agent = "Claude".to_owned();
        fm.new_chat.model_name = "opus".to_owned();
        fm.new_chat.model_explicit = true;
        fm.new_chat.effort = crate::fm_state::EffortLevel::High;
        fm.new_chat.fast_mode = true;
        fm.new_chat.ultracode = true;

        let ui = snapshot_ui_state(&fm, 240.0);
        let layout = build_layout_record(&fm, 240.0);
        let ui_json = serde_json::to_string(&ui).expect("serialize ui");
        persist_ui_state_json(&mut core, &ui_json, &layout).expect("persist ui");

        let mut restored = FmState::new();
        let _ = restore_ui_state(&core, &mut restored);
        assert_eq!(restored.new_chat.agent, "Claude");
        assert_eq!(restored.new_chat.model_name, "opus");
        assert!(restored.new_chat.model_explicit);
        assert_eq!(restored.new_chat.effort, crate::fm_state::EffortLevel::High);
        assert!(restored.new_chat.fast_mode);
        assert!(restored.new_chat.ultracode);
    }

    #[test]
    fn cached_model_catalogs_persist_and_seed_restored_threads() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let mut fm = FmState::new();
        let claude_entry = arcpi_contract::AgentModelInfo {
            value: "opus".to_owned(),
            display_name: "Opus Custom".to_owned(),
            resolved_model: Some("claude-opus-custom".to_owned()),
            ..Default::default()
        };
        let codex_entry = arcpi_contract::AgentModelInfo {
            value: "gpt-5-codex".to_owned(),
            display_name: "GPT-5 Codex".to_owned(),
            ..Default::default()
        };
        let pi_entry = arcpi_contract::AgentModelInfo {
            value: "pi-fast".to_owned(),
            display_name: "Pi Fast".to_owned(),
            ..Default::default()
        };
        let gemini_entry = arcpi_contract::AgentModelInfo {
            value: "gemini-2.5-pro".to_owned(),
            display_name: "Gemini 2.5 Pro".to_owned(),
            ..Default::default()
        };
        fm.claude_models = vec![claude_entry.clone()];
        fm.codex_models = vec![codex_entry.clone()];
        fm.pi_models = vec![pi_entry.clone()];
        fm.extra_agent_models
            .insert("gemini".to_owned(), vec![gemini_entry.clone()]);

        let ui = snapshot_ui_state(&fm, 240.0);
        let layout = build_layout_record(&fm, 240.0);
        let ui_json = serde_json::to_string(&ui).expect("serialize ui");
        persist_ui_state_json(&mut core, &ui_json, &layout).expect("persist ui");

        let mut restored = FmState::new();
        let _ = restore_ui_state(&core, &mut restored);
        assert_eq!(restored.claude_models, vec![claude_entry.clone()]);
        assert_eq!(restored.codex_models, vec![codex_entry]);
        assert_eq!(restored.pi_models, vec![pi_entry]);
        assert_eq!(
            restored.models_for_agent(arcpi_contract::AgentKind::Gemini),
            std::slice::from_ref(&gemini_entry)
        );

        let mut thread = crate::fm_state::ChatThread::sample_for("hi");
        thread.agent_label = "Claude Code".to_owned();
        thread.model_catalog.clear();
        restored.chat_threads.insert("sid-seed".to_owned(), thread);
        restored.apply_launch_snapshot_to_thread("sid-seed");
        assert_eq!(
            restored.chat_threads.get("sid-seed").unwrap().model_catalog,
            vec![claude_entry]
        );
    }

    #[test]
    fn full_ui_preferences_and_commands_persist_across_restart() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let mut fm = FmState::new();
        fm.new_chat.approval = ApprovalMode::AcceptEdits;
        fm.new_chat.host = HostKind::Wsl;
        fm.sidebar_sections.reverse();
        fm.sidebar_sections[0].visible = false;
        fm.sidebar_sections[1].expanded = false;
        if let Some(proj) = fm.host_projects.first_mut() {
            proj.expanded = false;
        }
        let target_proj_path = fm.host_projects.first().map(|p| p.path.clone());
        fm.collapsed_remote_peers.insert("peer-b".to_owned());
        fm.collapsed_remote_peers.insert("peer-a".to_owned());
        fm.sidebar_host_filter = HostFilter::WslDistro("Ubuntu".to_owned());
        fm.this_pc_sort = ProjectSortMode::Recent;
        fm.wsl_sort = ProjectSortMode::Recent;
        fm.show_hidden = true;
        fm.composer_height = 160.0;
        fm.onboarding = crate::onboarding_ui::OnboardingState {
            welcome_completed: true,
            checklist_dismissed: false,
            explored_model_or_panel: true,
            explored_extensions_or_remote: false,
        };
        let cmd = arcpi_contract::AgentCommandInfo {
            name: "review".to_owned(),
            description: "Review changes".to_owned(),
            source: Some("project".to_owned()),
            ..Default::default()
        };
        fm.claude_commands = vec![cmd.clone()];

        let ui = snapshot_ui_state(&fm, 240.0);
        let layout = build_layout_record(&fm, 240.0);
        let ui_json = serde_json::to_string(&ui).expect("serialize ui");
        persist_ui_state_json(&mut core, &ui_json, &layout).expect("persist ui");

        let mut restored = FmState::new();
        let _ = restore_ui_state(&core, &mut restored);
        assert_eq!(restored.new_chat.approval, ApprovalMode::AcceptEdits);
        assert_eq!(restored.new_chat.host, HostKind::Wsl);
        assert_eq!(restored.sidebar_sections[0].id, fm.sidebar_sections[0].id);
        assert!(!restored.sidebar_sections[0].visible);
        assert!(!restored.sidebar_sections[1].expanded);
        if let Some(path) = target_proj_path {
            let p = restored
                .host_projects
                .iter()
                .find(|p| p.path == path)
                .expect("restored project");
            assert!(!p.expanded);
        }
        assert!(restored.collapsed_remote_peers.contains("peer-a"));
        assert!(restored.collapsed_remote_peers.contains("peer-b"));
        assert_eq!(
            restored.sidebar_host_filter,
            HostFilter::WslDistro("Ubuntu".to_owned())
        );
        assert_eq!(restored.this_pc_sort, ProjectSortMode::Recent);
        assert_eq!(restored.wsl_sort, ProjectSortMode::Recent);
        assert!(restored.show_hidden);
        assert!((restored.composer_height - 160.0).abs() < 0.01);
        assert_eq!(restored.onboarding, fm.onboarding);
        assert_eq!(restored.claude_commands, vec![cmd.clone()]);

        let mut thread = crate::fm_state::ChatThread::sample_for("hi");
        thread.agent_label = "Claude Code".to_owned();
        thread.commands.clear();
        restored.chat_threads.insert("sid-cmd".to_owned(), thread);
        restored.apply_launch_snapshot_to_thread("sid-cmd");
        assert_eq!(
            restored.chat_threads.get("sid-cmd").unwrap().commands,
            vec![cmd]
        );
    }
}
