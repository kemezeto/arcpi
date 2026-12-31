//! 浮层、弹窗与确认操作的纯状态类型（自 `fm_state.rs` 拆分）。

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MentionTarget {
    NewChat,
    Chat,
}

#[derive(Debug, Clone)]
pub enum FmOverlay {
    SortMenu,
    ViewMenu,
    WorkspaceMenu,
    SearchOptions,
    LayoutMenu,
    NewChatAttachMenu,
    NewChatApprovalMenu,
    NewChatModelMenu,
    SidebarSearchPopup,
    SidebarHostMenu,
    NewChatProfileMenu,
    NewChatHostMenu,
    NewChatProjectMenu,
    ChatGitMenu,
    ChatSpeedMenu,
    ChatContextMenu,
    ChatMoreMenu,
    RightPanelNewTabMenu,
    TopTabMenu {
        idx: usize,
    },
    FavoriteSessionMenu {
        chat_key: String,
    },
    RightPanelTabMenu {
        idx: usize,
    },
    RightPanelTabListMenu,
    RightPanelFileMenu {
        path: String,
        name: String,
        is_dir: bool,
    },
    RightPanelFilesMenu {
        tab_id: u64,
    },
    RightPanelTerminalShellMenu {
        tab_id: u64,
    },
    RightPanelTerminalMenu {
        tab_id: u64,
    },
    HostSortMenu {
        host: HostKind,
    },
    ProjectMenu {
        project_id: u64,
        sort_submenu_open: bool,
    },
    SessionMenu {
        project_id: u64,
        session_id: u64,
    },
    RenameSessionModal {
        project_id: u64,
        session_id: u64,
        input: TextFieldState,
    },
    RenameRightPanelTabModal {
        idx: usize,
        input: TextFieldState,
    },
    AddProjectModal {
        host: HostKind,
        input: TextFieldState,
    },
    RenameProjectModal {
        project_id: u64,
        input: TextFieldState,
    },
    CommandPalette {
        input: TextFieldState,
        selected: usize,
    },
    OnboardingWelcome {
        step: u8,
    },
    QuickPreview {
        entry: MockEntry,
        preview: Option<String>,
    },
    FileEntryMenu {
        entry: MockEntry,
        x: f32,
        y: f32,
    },
    NewFolderModal {
        input: TextFieldState,
    },
    ConfirmSessionAction {
        project_id: u64,
        session_id: u64,
        action: SessionConfirmAction,
    },
    ConfirmGitAction {
        repo_path: String,
        title: String,
        detail: String,
        confirm_label: String,
        action: GitConfirmKind,
    },
    ProfileEditorModal(Box<ProfileEditorState>),
    McpEditorModal(Box<crate::extensions_state::McpEditorModalState>),
    McpConnectorInstallModal(Box<crate::extensions_state::ConnectorInstallModalState>),
    McpImportJsonModal(crate::extensions_state::McpImportJsonModalState),
    NewSkillModal(crate::extensions_state::NewSkillModalState),
    AgentInstallModal(AgentInstallModalState),
    PathMentionMenu {
        target: MentionTarget,
        query: String,
        entries: Vec<String>,
        selected: usize,
        start_byte: usize,
    },
    ForwardToSessionMenu {
        text: String,
    },
    ApprovalTextInput {
        tab_key: String,
        approval_id: String,
        question_idx: usize,
        title: String,
        secret: bool,
        input: TextFieldState,
    },
    ImageLightbox {
        path: std::path::PathBuf,
        label: String,
    },
    ShortcutsHelp,
}

/// Agent 模板编辑弹窗状态。
#[derive(Debug, Clone)]
pub struct ProfileEditorState {
    pub profile_id: Option<ProfileId>,
    pub kind: AgentKind,
    pub name: TextFieldState,
    pub executable: TextFieldState,
    pub model: TextFieldState,
    pub extra_args: TextFieldState,
    pub permission_mode: PermissionMode,
    pub focus: usize,
    pub error: Option<String>,
}

/// 安装前置依赖的异步探测状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallDepStatus {
    Checking,
    Available(String),
    Missing,
}

/// 对话启动遇到 `ProfileExecNotFound` 时保存的引导上下文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingCliContext {
    pub kind: AgentKind,
    pub profile_id: Option<ProfileId>,
    pub wsl_distro: Option<String>,
    pub error: String,
}

/// Agent 安装确认弹窗状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentInstallModalState {
    pub kind: AgentKind,
    pub profile_id: Option<ProfileId>,
    pub wsl_distro: Option<String>,
    pub selected_route_id: String,
}

/// 运行中会话需要二次确认的归档/删除操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionConfirmAction {
    Archive,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitConfirmKind {
    DiscardFile { rel_path: String, untracked: bool },
    DiscardGroup { files: Vec<(String, bool)> },
    DropStash { stash_ref: String },
}
