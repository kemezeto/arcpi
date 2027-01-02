use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::input::TextFieldState;

/// 进程级单调递增右侧面板标签 ID，确保不同会话的 ConPTY 终端（`right-term-{id}`）互不冲突。
static NEXT_RIGHT_PANEL_TAB_ID: AtomicU64 = AtomicU64::new(1);

pub(crate) fn next_right_panel_tab_id() -> u64 {
    NEXT_RIGHT_PANEL_TAB_ID.fetch_add(1, Ordering::Relaxed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Details,
    Compact,
    Grid,
    Columns,
    Tiles,
    Architecture,
}

impl ViewMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Details => "详细信息",
            Self::Compact => "紧凑列表",
            Self::Grid => "网格",
            Self::Columns => "分栏",
            Self::Tiles => "平铺",
            Self::Architecture => "架构",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortField {
    Name,
    Modified,
    Kind,
    Size,
}

impl SortField {
    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "名称",
            Self::Modified => "修改日期",
            Self::Kind => "类型",
            Self::Size => "大小",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDir {
    Asc,
    Desc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupMode {
    None,
    Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuxiliaryPanel {
    None,
    Preview,
    Operations,
}

/// 聊天右侧拓展面板当前视图模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RightPanelMode {
    /// 启动页（「在侧边面板里打开」）
    Launcher,
    /// 当前项目目录真实文件浏览器
    Files,
    /// 右上角首个网格按钮预留视图
    Apps,
    Terminal,
    Web,
    Git,
    Artifacts,
    SideChat,
    Requests,
}

impl RightPanelMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Launcher => "新建面板",
            Self::Files => "文件",
            Self::Apps => "看板",
            Self::Terminal => "终端",
            Self::Web => "外链",
            Self::Git => "Git",
            Self::Artifacts => "产物",
            Self::SideChat => "侧聊",
            Self::Requests => "请求",
        }
    }

    /// 文件 / 终端 / 网页支持多开标签；其余工具页优先复用已有标签。
    pub fn allows_multiple(self) -> bool {
        matches!(self, Self::Files | Self::Terminal | Self::Web)
    }
}

/// 右侧文件面板排序字段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileSortField {
    #[default]
    Name,
    Size,
    Modified,
}

impl FileSortField {
    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "名称",
            Self::Size => "大小",
            Self::Modified => "修改时间",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Size => "size",
            Self::Modified => "modified",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw {
            "size" => Self::Size,
            "modified" => Self::Modified,
            _ => Self::Name,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalDirEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub hidden: bool,
    pub modified_secs: Option<u64>,
}

/// 终端全量查找命中（绝对行号 + 行内字节范围）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalSearchMatch {
    pub line: u64,
    pub start: usize,
    pub end: usize,
}

/// 终端链接悬停反馈（画布内相对坐标 + 命中列范围）。
#[derive(Debug, Clone, PartialEq)]
pub struct TerminalLinkHover {
    pub display_row: usize,
    pub start_col: usize,
    pub end_col: usize,
    pub label: String,
    pub x: f32,
    pub y: f32,
}

/// F8 在失败命令输出里定位到的一处报错文件位置（绝对行号 + 行内列范围）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalErrorSpot {
    pub line: u64,
    pub start_col: usize,
    pub end_col: usize,
    pub path: String,
    pub file_line: usize,
    pub file_col: usize,
}

/// 终端拆分窗格中非当前激活窗格的完整可恢复状态（切换焦点时与激活字段互换）。
#[derive(Debug, Clone)]
pub struct TerminalSavedPane {
    pub pane_id: u64,
    pub term_input: TextFieldState,
    pub term_output: String,
    pub term_started: bool,
    pub term_running: bool,
    pub term_auto_started: bool,
    pub term_start_error: Option<String>,
    pub term_history: Vec<String>,
    pub term_history_idx: Option<usize>,
    pub term_exit_code: Option<i32>,
    pub term_cwd: Option<String>,
    pub term_search: TextFieldState,
    pub term_search_open: bool,
    pub term_search_focused: bool,
    pub term_shell: Option<String>,
    pub term_follow: bool,
    pub term_snapshot: Option<arcpi_contract::TerminalScreenSnapshot>,
    pub term_viewport_cells: (u16, u16),
    pub term_selection: Option<((usize, usize), (usize, usize))>,
    pub term_selecting: bool,
    pub term_ime_preedit: String,
    pub term_cell_size: (f32, f32),
    pub term_canvas_origin: (f32, f32),
    pub term_search_match_idx: usize,
    pub term_search_history: Option<arcpi_contract::TerminalHistoryText>,
    pub term_history_key: String,
    pub term_search_matches: Vec<TerminalSearchMatch>,
    pub term_search_case_sensitive: bool,
    pub term_search_whole_word: bool,
    pub term_search_regex: bool,
    pub term_search_invalid: bool,
    pub term_search_snapshot_revision: u64,
    pub term_search_refreshed_at: Option<std::time::Instant>,
    pub term_finished_blocks: std::collections::HashSet<u32>,
    pub term_unseen: bool,
    pub term_hover_link: Option<TerminalLinkHover>,
    pub term_paste_confirm: Option<String>,
    pub term_folded_blocks: std::collections::HashSet<u32>,
    pub term_restore_output: Option<String>,
    pub term_recent_output: Option<String>,
    pub term_error_spots: Vec<TerminalErrorSpot>,
    pub term_error_block: Option<u32>,
    pub term_error_idx: Option<usize>,
    pub term_images: crate::right_panel::terminal_images::TerminalImages,
}

impl TerminalSavedPane {
    pub fn new_empty(pane_id: u64) -> Self {
        Self {
            pane_id,
            term_input: TextFieldState::new("输入命令后按 Enter 执行…"),
            term_output: String::new(),
            term_started: false,
            term_running: false,
            term_auto_started: false,
            term_start_error: None,
            term_history: Vec::new(),
            term_history_idx: None,
            term_exit_code: None,
            term_cwd: None,
            term_search: TextFieldState::new("查找终端输出…"),
            term_search_open: false,
            term_search_focused: false,
            term_shell: None,
            term_follow: true,
            term_snapshot: None,
            term_viewport_cells: (0, 0),
            term_selection: None,
            term_selecting: false,
            term_ime_preedit: String::new(),
            term_cell_size: (7.8, 19.0),
            term_canvas_origin: (0.0, 0.0),
            term_search_match_idx: 0,
            term_search_history: None,
            term_history_key: String::new(),
            term_search_matches: Vec::new(),
            term_search_case_sensitive: false,
            term_search_whole_word: false,
            term_search_regex: false,
            term_search_invalid: false,
            term_search_snapshot_revision: 0,
            term_search_refreshed_at: None,
            term_finished_blocks: std::collections::HashSet::new(),
            term_unseen: false,
            term_hover_link: None,
            term_paste_confirm: None,
            term_folded_blocks: std::collections::HashSet::new(),
            term_restore_output: None,
            term_recent_output: None,
            term_error_spots: Vec::new(),
            term_error_block: None,
            term_error_idx: None,
            term_images: crate::right_panel::terminal_images::TerminalImages::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct RightPanelTab {
    pub id: u64,
    pub mode: RightPanelMode,
    pub browse_path: Option<String>,
    pub entries: Vec<LocalDirEntry>,
    pub load_error: Option<String>,
    /// 右侧文件面板搜索框与聚焦状态。
    pub file_search: TextFieldState,
    pub file_search_focused: bool,
    /// 右侧终端：输入框、累积输出与运行状态。
    pub term_input: TextFieldState,
    pub term_output: String,
    pub term_started: bool,
    pub term_running: bool,
    /// 是否已由界面自动拉起过终端；进程退出后不再自动重启，避免 `exit` 后循环重生。
    pub term_auto_started: bool,
    /// 最近一次启动失败原因（瞬态）；有值时显示错误卡片与重试按钮。
    pub term_start_error: Option<String>,
    pub term_history: Vec<String>,
    pub term_history_idx: Option<usize>,
    pub term_exit_code: Option<i32>,
    /// 终端当前工作目录（随启动目录与成功 `cd` 更新）。
    pub term_cwd: Option<String>,
    /// 终端输出搜索框与聚焦状态。
    pub term_search: TextFieldState,
    pub term_search_open: bool,
    pub term_search_focused: bool,
    /// 每标签终端 Shell（`None` 跟随全局设置）与自动贴底开关。
    pub term_shell: Option<String>,
    pub term_follow: bool,
    /// 交互式 ConPTY 终端屏幕快照（为 `Some` 时渲染彩色 VT 网格并直通键盘输入）。
    pub term_snapshot: Option<arcpi_contract::TerminalScreenSnapshot>,
    /// 上次同步给 PTY 的 `(cols, rows)` 尺寸。
    pub term_viewport_cells: (u16, u16),
    /// PTY 画布文本选区 `((start_row, start_col), (end_row, end_col))`（瞬态）。
    pub term_selection: Option<((usize, usize), (usize, usize))>,
    pub term_selecting: bool,
    /// PTY 聚焦时的 IME 预编辑串（瞬态）。
    pub term_ime_preedit: String,
    /// 实测等宽字符单元像素尺寸 `(cell_w, cell_h)`（瞬态）。
    pub term_cell_size: (f32, f32),
    /// PTY 画布左上角窗口像素坐标 `(origin_x, origin_y)`（瞬态）。
    pub term_canvas_origin: (f32, f32),
    /// PTY 画布搜索高亮当前命中的序号（瞬态）。
    pub term_search_match_idx: usize,
    /// 终端全量查找：回滚缓冲 + 屏幕文本与匹配缓存（瞬态）。
    pub term_search_history: Option<arcpi_contract::TerminalHistoryText>,
    pub term_history_key: String,
    pub term_search_matches: Vec<TerminalSearchMatch>,
    pub term_search_case_sensitive: bool,
    pub term_search_whole_word: bool,
    pub term_search_regex: bool,
    /// 当前正则表达式是否无效（查找条展示错误状态）。
    pub term_search_invalid: bool,
    /// 上次刷新全量查找结果的快照修订号与时间（用于新输出时节流重算）。
    pub term_search_snapshot_revision: u64,
    pub term_search_refreshed_at: Option<std::time::Instant>,
    /// 已结束并处理过的命令块编号（长命令完成提醒去重）。
    pub term_finished_blocks: std::collections::HashSet<u32>,
    /// 后台终端标签是否有未查看的失败/长时间命令完成。
    pub term_unseen: bool,
    /// 链接悬停反馈（瞬态）。
    pub term_hover_link: Option<TerminalLinkHover>,
    /// 非括号粘贴模式下多行文本粘贴确认（瞬态）。
    pub term_paste_confirm: Option<String>,
    /// 拖动选区越界时的自动滚动状态 `(tab_id, 每帧行数)` 由 shell 持有。
    /// 已折叠输出的 OSC 133 命令块编号。
    pub term_folded_blocks: std::collections::HashSet<u32>,
    /// 上次退出时保存的最近输出（待下次启动时回放）。
    pub term_restore_output: Option<String>,
    /// 本次运行最近一次捕获的最近输出（供 UI 持久化）。
    pub term_recent_output: Option<String>,
    /// F8 报错位置导航：当前失败块、已识别位置与当前序号（瞬态）。
    pub term_error_spots: Vec<TerminalErrorSpot>,
    pub term_error_block: Option<u32>,
    pub term_error_idx: Option<usize>,
    /// Kitty 内联图片缓存与放置状态（瞬态）。
    pub term_images: crate::right_panel::terminal_images::TerminalImages,
    /// 终端拆分窗格：当前激活 pane_id（默认 0）、顺序、比例与其余窗格保存状态。
    pub term_pane_id: u64,
    pub term_next_pane_id: u64,
    pub term_split_axis: Option<bool>,
    pub term_pane_order: Vec<u64>,
    pub term_split_ratios: Vec<f32>,
    pub term_extra_panes: Vec<TerminalSavedPane>,
    /// 用户自定义标签标题（空/None 时回退默认标题）。
    pub title_override: Option<String>,
    /// 右侧文件面板排序/隐藏文件/截断/选中与路径编辑状态。
    pub file_sort: FileSortField,
    pub file_sort_desc: bool,
    pub show_hidden: bool,
    pub file_truncated: bool,
    pub selected_path: Option<String>,
    pub list_focused: bool,
    pub file_path_input: TextFieldState,
    pub file_path_focused: bool,
    /// 右侧 Git 面板变更搜索、提交输入、树视图与抽屉折叠状态。
    pub git_search: TextFieldState,
    pub git_search_focused: bool,
    pub git_commit_input: TextFieldState,
    pub git_commit_focused: bool,
    pub git_amend: bool,
    pub git_tree_mode: bool,
    pub git_collapsed_groups: std::collections::HashSet<String>,
    pub git_collapsed_dirs: std::collections::HashSet<String>,
    pub git_history_collapsed: bool,
    pub git_stashes_collapsed: bool,
    pub git_expanded_commit: Option<String>,
    pub git_busy_label: Option<String>,
    pub git_last_committed: Option<(String, String)>,
    pub worktrees_collapsed: bool,
    /// 右侧网页外链面板：地址输入、最近打开与错误。
    pub web_input: TextFieldState,
    pub web_focused: bool,
    pub web_history: Vec<String>,
    pub web_error: Option<String>,
    /// 右侧请求计量：当前展开的请求 ID。
    pub requests_expanded: Option<String>,
}

impl RightPanelTab {
    pub fn new(id: u64, mode: RightPanelMode) -> Self {
        Self {
            id,
            mode,
            browse_path: None,
            entries: Vec::new(),
            load_error: None,
            file_search: TextFieldState::new("搜索当前目录…"),
            file_search_focused: false,
            term_input: TextFieldState::new("输入命令后按 Enter 执行…"),
            term_output: String::new(),
            term_started: false,
            term_running: false,
            term_auto_started: false,
            term_start_error: None,
            term_history: Vec::new(),
            term_history_idx: None,
            term_exit_code: None,
            term_cwd: None,
            term_search: TextFieldState::new("查找终端输出…"),
            term_search_open: false,
            term_search_focused: false,
            term_shell: None,
            term_follow: true,
            term_snapshot: None,
            term_viewport_cells: (0, 0),
            term_selection: None,
            term_selecting: false,
            term_ime_preedit: String::new(),
            term_cell_size: (7.8, 19.0),
            term_canvas_origin: (0.0, 0.0),
            term_search_match_idx: 0,
            term_search_history: None,
            term_history_key: String::new(),
            term_search_matches: Vec::new(),
            term_search_case_sensitive: false,
            term_search_whole_word: false,
            term_search_regex: false,
            term_search_invalid: false,
            term_search_snapshot_revision: 0,
            term_search_refreshed_at: None,
            term_finished_blocks: std::collections::HashSet::new(),
            term_unseen: false,
            term_hover_link: None,
            term_paste_confirm: None,
            term_folded_blocks: std::collections::HashSet::new(),
            term_restore_output: None,
            term_recent_output: None,
            term_error_spots: Vec::new(),
            term_error_block: None,
            term_error_idx: None,
            term_images: crate::right_panel::terminal_images::TerminalImages::default(),
            term_pane_id: 0,
            term_next_pane_id: 1,
            term_split_axis: None,
            term_pane_order: Vec::new(),
            term_split_ratios: Vec::new(),
            term_extra_panes: Vec::new(),
            title_override: None,
            file_sort: FileSortField::default(),
            file_sort_desc: false,
            show_hidden: false,
            file_truncated: false,
            selected_path: None,
            list_focused: false,
            file_path_input: TextFieldState::new("输入目录路径后按 Enter 前往…"),
            file_path_focused: false,
            git_search: TextFieldState::new("搜索变更文件…"),
            git_search_focused: false,
            git_commit_input: TextFieldState::new("提交信息（Ctrl+Enter 提交）"),
            git_commit_focused: false,
            git_amend: false,
            git_tree_mode: false,
            git_collapsed_groups: std::collections::HashSet::new(),
            git_collapsed_dirs: std::collections::HashSet::new(),
            git_history_collapsed: true,
            git_stashes_collapsed: true,
            git_expanded_commit: None,
            git_busy_label: None,
            git_last_committed: None,
            worktrees_collapsed: false,
            web_input: TextFieldState::new("输入 http(s) 地址后按 Enter 打开…"),
            web_focused: false,
            web_history: Vec::new(),
            web_error: None,
            requests_expanded: None,
        }
    }

    /// 标签短标题；`Files` 动态显示当前目录名，`Terminal` 追加当前工作目录名。
    pub fn title(&self) -> String {
        if let Some(title) = self
            .title_override
            .as_deref()
            .map(str::trim)
            .filter(|title| !title.is_empty())
        {
            return title.to_owned();
        }
        if self.mode == RightPanelMode::Terminal {
            if let Some(ref cwd) = self.term_cwd {
                if let Some(name) = std::path::Path::new(cwd)
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .filter(|s| !s.is_empty())
                {
                    return format!("终端 · {name}");
                }
            }
        }
        if self.mode == RightPanelMode::Files {
            if let Some(ref p) = self.browse_path {
                let name = std::path::Path::new(p)
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .filter(|s| !s.is_empty());
                if let Some(n) = name {
                    return n;
                }
            }
        }
        self.mode.label().to_owned()
    }
}

impl RightPanelTab {
    pub fn save_active_terminal_pane(&self) -> TerminalSavedPane {
        TerminalSavedPane {
            pane_id: self.term_pane_id,
            term_input: self.term_input.clone(),
            term_output: self.term_output.clone(),
            term_started: self.term_started,
            term_running: self.term_running,
            term_auto_started: self.term_auto_started,
            term_start_error: self.term_start_error.clone(),
            term_history: self.term_history.clone(),
            term_history_idx: self.term_history_idx,
            term_exit_code: self.term_exit_code,
            term_cwd: self.term_cwd.clone(),
            term_search: self.term_search.clone(),
            term_search_open: self.term_search_open,
            term_search_focused: self.term_search_focused,
            term_shell: self.term_shell.clone(),
            term_follow: self.term_follow,
            term_snapshot: self.term_snapshot.clone(),
            term_viewport_cells: self.term_viewport_cells,
            term_selection: self.term_selection,
            term_selecting: self.term_selecting,
            term_ime_preedit: self.term_ime_preedit.clone(),
            term_cell_size: self.term_cell_size,
            term_canvas_origin: self.term_canvas_origin,
            term_search_match_idx: self.term_search_match_idx,
            term_search_history: self.term_search_history.clone(),
            term_history_key: self.term_history_key.clone(),
            term_search_matches: self.term_search_matches.clone(),
            term_search_case_sensitive: self.term_search_case_sensitive,
            term_search_whole_word: self.term_search_whole_word,
            term_search_regex: self.term_search_regex,
            term_search_invalid: self.term_search_invalid,
            term_search_snapshot_revision: self.term_search_snapshot_revision,
            term_search_refreshed_at: self.term_search_refreshed_at,
            term_finished_blocks: self.term_finished_blocks.clone(),
            term_unseen: self.term_unseen,
            term_hover_link: self.term_hover_link.clone(),
            term_paste_confirm: self.term_paste_confirm.clone(),
            term_folded_blocks: self.term_folded_blocks.clone(),
            term_restore_output: self.term_restore_output.clone(),
            term_recent_output: self.term_recent_output.clone(),
            term_error_spots: self.term_error_spots.clone(),
            term_error_block: self.term_error_block,
            term_error_idx: self.term_error_idx,
            term_images: self.term_images.clone(),
        }
    }

    pub fn load_terminal_pane(&mut self, pane: TerminalSavedPane) {
        self.term_pane_id = pane.pane_id;
        self.term_input = pane.term_input;
        self.term_output = pane.term_output;
        self.term_started = pane.term_started;
        self.term_running = pane.term_running;
        self.term_auto_started = pane.term_auto_started;
        self.term_start_error = pane.term_start_error;
        self.term_history = pane.term_history;
        self.term_history_idx = pane.term_history_idx;
        self.term_exit_code = pane.term_exit_code;
        self.term_cwd = pane.term_cwd;
        self.term_search = pane.term_search;
        self.term_search_open = pane.term_search_open;
        self.term_search_focused = pane.term_search_focused;
        self.term_shell = pane.term_shell;
        self.term_follow = pane.term_follow;
        self.term_snapshot = pane.term_snapshot;
        self.term_viewport_cells = pane.term_viewport_cells;
        self.term_selection = pane.term_selection;
        self.term_selecting = pane.term_selecting;
        self.term_ime_preedit = pane.term_ime_preedit;
        self.term_cell_size = pane.term_cell_size;
        self.term_canvas_origin = pane.term_canvas_origin;
        self.term_search_match_idx = pane.term_search_match_idx;
        self.term_search_history = pane.term_search_history;
        self.term_history_key = pane.term_history_key;
        self.term_search_matches = pane.term_search_matches;
        self.term_search_case_sensitive = pane.term_search_case_sensitive;
        self.term_search_whole_word = pane.term_search_whole_word;
        self.term_search_regex = pane.term_search_regex;
        self.term_search_invalid = pane.term_search_invalid;
        self.term_search_snapshot_revision = pane.term_search_snapshot_revision;
        self.term_search_refreshed_at = pane.term_search_refreshed_at;
        self.term_finished_blocks = pane.term_finished_blocks;
        self.term_unseen = pane.term_unseen;
        self.term_hover_link = pane.term_hover_link;
        self.term_paste_confirm = pane.term_paste_confirm;
        self.term_folded_blocks = pane.term_folded_blocks;
        self.term_restore_output = pane.term_restore_output;
        self.term_recent_output = pane.term_recent_output;
        self.term_error_spots = pane.term_error_spots;
        self.term_error_block = pane.term_error_block;
        self.term_error_idx = pane.term_error_idx;
        self.term_images = pane.term_images;
    }

    pub fn is_terminal_split(&self) -> bool {
        self.mode == RightPanelMode::Terminal && self.term_pane_order.len() > 1
    }

    pub fn terminal_pane_ids(&self) -> Vec<u64> {
        if self.term_pane_order.is_empty() {
            vec![self.term_pane_id]
        } else {
            self.term_pane_order.clone()
        }
    }
}

#[derive(Debug, Clone)]
pub struct RightPanelState {
    pub open: bool,
    pub expanded: bool,
    /// 独享模式：隐藏主对话区与分隔线，保留侧边栏与全宽右侧面板（如纯终端视图）。
    pub solo_mode: bool,
    pub custom_width: Option<f32>,
    pub next_tab_id: u64,
    pub tabs: Vec<RightPanelTab>,
    pub active_tab_idx: usize,
}

impl Default for RightPanelState {
    fn default() -> Self {
        let id = next_right_panel_tab_id();
        Self {
            open: false,
            expanded: false,
            solo_mode: false,
            custom_width: None,
            next_tab_id: id + 1,
            tabs: vec![RightPanelTab::new(id, RightPanelMode::Launcher)],
            active_tab_idx: 0,
        }
    }
}

impl RightPanelState {
    pub fn active_tab(&self) -> Option<&RightPanelTab> {
        self.tabs.get(self.active_tab_idx)
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut RightPanelTab> {
        self.tabs.get_mut(self.active_tab_idx)
    }

    pub fn active_mode(&self) -> RightPanelMode {
        self.active_tab()
            .map(|t| t.mode)
            .unwrap_or(RightPanelMode::Launcher)
    }

    pub(crate) fn alloc_tab(&mut self, mode: RightPanelMode) -> usize {
        let id = next_right_panel_tab_id();
        self.next_tab_id = id + 1;
        self.tabs.push(RightPanelTab::new(id, mode));
        self.active_tab_idx = self.tabs.len() - 1;
        self.active_tab_idx
    }

    pub(crate) fn ensure_non_empty(&mut self) {
        if self.tabs.is_empty() {
            self.alloc_tab(RightPanelMode::Launcher);
        } else if self.active_tab_idx >= self.tabs.len() {
            self.active_tab_idx = self.tabs.len() - 1;
        }
    }
}

/// O(1) 零克隆交换当前与目标会话的右侧边栏状态，避免标签切换时串用或全量重建。
pub(crate) fn swap_right_panel_for_session(
    current: &mut RightPanelState,
    store: &mut std::collections::HashMap<String, RightPanelState>,
    old_key: Option<&str>,
    new_key: &str,
) {
    let prev = std::mem::take(current);
    if let Some(old) = old_key.filter(|k| !k.is_empty()) {
        store.insert(old.to_owned(), prev);
    }
    if !new_key.is_empty() {
        *current = store.remove(new_key).unwrap_or_default();
    }
}

/// 只读扫描指定本地目录（文件夹在前、名称不区分大小写排序，最多返回 250 项防卡顿），
/// 第二个返回值表示目录项数超过上限而被截断。
pub fn read_local_dir_limited(dir: &std::path::Path) -> Result<(Vec<LocalDirEntry>, bool), String> {
    read_local_dir_with_limit(dir, 250)
}

/// 按指定上限只读扫描本地目录。
pub fn read_local_dir_with_limit(
    dir: &std::path::Path,
    max_entries: usize,
) -> Result<(Vec<LocalDirEntry>, bool), String> {
    if !dir.exists() {
        return Err(format!("目录不存在：{}", dir.display()));
    }
    let read = std::fs::read_dir(dir).map_err(|e| format!("无法读取目录：{e}"))?;
    let mut items = Vec::new();
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        let meta = entry.metadata().ok();
        let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
        let size_bytes = if is_dir {
            0
        } else {
            meta.as_ref().map_or(0, |m| m.len())
        };
        let hidden = name.starts_with('.') || windows_hidden(meta.as_ref());
        let modified_secs = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs());
        items.push(LocalDirEntry {
            name,
            path: path.to_string_lossy().to_string(),
            is_dir,
            size_bytes,
            hidden,
            modified_secs,
        });
    }
    items.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| cmp_name_ignore_case(&a.name, &b.name))
    });
    let max_entries = max_entries.max(1);
    let truncated = items.len() > max_entries;
    items.truncate(max_entries);
    Ok((items, truncated))
}

/// 只读扫描指定本地目录（兼容旧调用，不返回截断标记）。
pub fn read_local_dir(dir: &std::path::Path) -> Result<Vec<LocalDirEntry>, String> {
    read_local_dir_limited(dir).map(|(items, _)| items)
}

fn cmp_name_ignore_case(a: &str, b: &str) -> std::cmp::Ordering {
    if a.is_ascii() && b.is_ascii() {
        return a
            .bytes()
            .map(|byte| byte.to_ascii_lowercase())
            .cmp(b.bytes().map(|byte| byte.to_ascii_lowercase()));
    }
    a.chars()
        .flat_map(char::to_lowercase)
        .cmp(b.chars().flat_map(char::to_lowercase))
}

fn contains_ignore_case(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let nb = needle_lower.as_bytes();
        return haystack
            .as_bytes()
            .windows(nb.len())
            .any(|w| w.eq_ignore_ascii_case(nb));
    }
    haystack.to_lowercase().contains(needle_lower)
}

/// 按右侧文件面板的搜索、隐藏文件与排序设置生成可见条目。
pub fn visible_right_panel_entries(tab: &RightPanelTab) -> Vec<LocalDirEntry> {
    let query = tab.file_search.value.trim().to_lowercase();
    let mut entries: Vec<LocalDirEntry> = tab
        .entries
        .iter()
        .filter(|entry| tab.show_hidden || !entry.hidden)
        .filter(|entry| contains_ignore_case(&entry.name, &query))
        .cloned()
        .collect();
    entries.sort_by(|a, b| {
        let dir_order = b.is_dir.cmp(&a.is_dir);
        if dir_order != std::cmp::Ordering::Equal {
            return dir_order;
        }
        let field_order = match tab.file_sort {
            FileSortField::Name => cmp_name_ignore_case(&a.name, &b.name),
            FileSortField::Size => a.size_bytes.cmp(&b.size_bytes),
            FileSortField::Modified => a.modified_secs.cmp(&b.modified_secs),
        };
        let field_order = if tab.file_sort_desc {
            field_order.reverse()
        } else {
            field_order
        };
        field_order.then_with(|| cmp_name_ignore_case(&a.name, &b.name))
    });
    entries
}

/// 将目录路径拆为可点击面包屑 `(完整路径, 展示标签)`。
pub fn path_crumbs(path: &str) -> Vec<(String, String)> {
    use std::path::{Component, Path, PathBuf};
    let p = Path::new(path);
    let mut acc = PathBuf::new();
    let mut out: Vec<(String, String)> = Vec::new();
    for comp in p.components() {
        acc.push(comp.as_os_str());
        let label = match comp {
            Component::Prefix(prefix) => prefix.as_os_str().to_string_lossy().into_owned(),
            Component::RootDir => std::path::MAIN_SEPARATOR.to_string(),
            Component::CurDir => ".".to_owned(),
            Component::ParentDir => "..".to_owned(),
            Component::Normal(part) => part.to_string_lossy().into_owned(),
        };
        if matches!(comp, Component::RootDir) {
            if let Some(last) = out.last_mut() {
                if last.1.ends_with(':') {
                    last.0 = acc.to_string_lossy().into_owned();
                    continue;
                }
            }
        }
        out.push((acc.to_string_lossy().into_owned(), label));
    }
    if out.is_empty() {
        out.push((path.to_owned(), path.to_owned()));
    }
    out
}

pub fn format_file_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockEntry {
    pub name: String,
    pub is_dir: bool,
    pub modified: String,
    pub modified_rank: u32,
    pub kind_label: String,
    pub size_bytes: u64,
    pub size_label: String,
    pub hidden: bool,
    pub parent_path: String,
    pub summary: String,
}

impl MockEntry {
    pub fn full_path(&self) -> String {
        if self.parent_path.ends_with('\\') {
            format!("{}{}", self.parent_path, self.name)
        } else {
            format!("{}\\{}", self.parent_path, self.name)
        }
    }
}

pub(crate) fn recursive_search_entries(
    root: &std::path::Path,
    query: &str,
    show_hidden: bool,
    folders_only: bool,
    depth: usize,
    limit: usize,
    out: &mut Vec<MockEntry>,
) {
    let query_lower = query.to_lowercase();
    recursive_search_entries_inner(
        root,
        &query_lower,
        show_hidden,
        folders_only,
        depth,
        limit,
        out,
    );
}

fn recursive_search_entries_inner(
    root: &std::path::Path,
    query_lower: &str,
    show_hidden: bool,
    folders_only: bool,
    depth: usize,
    limit: usize,
    out: &mut Vec<MockEntry>,
) {
    if depth > 3 || out.len() >= limit {
        return;
    }
    let Ok(read) = std::fs::read_dir(root) else {
        return;
    };
    for entry in read.flatten() {
        if out.len() >= limit {
            break;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let is_dir = meta.is_dir();
        if is_dir && matches!(name.as_str(), ".git" | "node_modules" | "target" | "dist") {
            continue;
        }
        let (modified, modified_rank) = format_modified_label(meta.modified().ok());
        let hidden = name.starts_with('.') || windows_hidden(Some(&meta));
        if contains_ignore_case(&name, query_lower)
            && (!folders_only || is_dir)
            && (show_hidden || !hidden)
        {
            let kind_label = if is_dir {
                "文件夹".to_owned()
            } else {
                path.extension()
                    .and_then(|ext| ext.to_str())
                    .map(|ext| format!("{} 文件", ext.to_ascii_uppercase()))
                    .unwrap_or_else(|| "文件".to_owned())
            };
            let size_bytes = if is_dir { 0 } else { meta.len() };
            let size_label = format_file_size(size_bytes);
            let summary = if is_dir {
                format!("文件夹 · {}", path.display())
            } else {
                format!("{} · {}", size_label, path.display())
            };
            out.push(MockEntry {
                name,
                is_dir,
                modified,
                modified_rank,
                kind_label,
                size_bytes,
                size_label,
                hidden,
                parent_path: root.to_string_lossy().to_string(),
                summary,
            });
        }
        if is_dir {
            recursive_search_entries_inner(
                &path,
                query_lower,
                show_hidden,
                folders_only,
                depth + 1,
                limit,
                out,
            );
        }
    }
}

pub(crate) fn format_modified_label(time: Option<SystemTime>) -> (String, u32) {
    let Some(time) = time else {
        return ("—".to_owned(), 0);
    };
    let secs = time
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(secs);
    let age = now.saturating_sub(secs);
    let label = if age < 60 {
        "刚刚".to_owned()
    } else if age < 3600 {
        format!("{} 分钟前", age / 60)
    } else if age < 86_400 {
        format!("{} 小时前", age / 3600)
    } else {
        format!("{} 天前", age / 86_400)
    };
    (label, secs.min(u64::from(u32::MAX)) as u32)
}

fn windows_hidden(meta: Option<&std::fs::Metadata>) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        meta.is_some_and(|m| m.file_attributes() & 0x2 != 0)
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        false
    }
}

/// 读取小型文本文件预览（限制字节数，二进制或超限返回 None）。
pub fn read_text_preview(path: &str, max_bytes: usize) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() as usize > max_bytes {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    let text = String::from_utf8(bytes).ok()?;
    Some(text)
}

/// 读取真实本地目录并转换为工作区展示条目（目录不存在/不可读时返回错误）。返回 `(条目, 是否截断)`。
pub(crate) fn real_entries_for_path_limited(path: &str) -> Result<(Vec<MockEntry>, bool), String> {
    let dir = std::path::Path::new(path);
    if !dir.exists() {
        return Err("目录不存在或已被移除".to_owned());
    }
    if !dir.is_dir() {
        return Err("目标不是目录".to_owned());
    }
    let (local_entries, truncated) = read_local_dir_with_limit(dir, 1000)?;
    let entries = local_entries
        .into_iter()
        .map(|local| {
            let entry_path = std::path::Path::new(&local.path);
            let modified_time = local
                .modified_secs
                .map(|secs| UNIX_EPOCH + std::time::Duration::from_secs(secs));
            let (modified, modified_rank) = format_modified_label(modified_time);
            let hidden = local.hidden;
            let kind_label = if local.is_dir {
                "文件夹".to_owned()
            } else {
                entry_path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .map(|ext| format!("{} 文件", ext.to_ascii_uppercase()))
                    .unwrap_or_else(|| "文件".to_owned())
            };
            let size_label = format_file_size(local.size_bytes);
            let summary = if local.is_dir {
                format!("文件夹 · {}", local.path)
            } else {
                format!("{} · {}", size_label, local.path)
            };
            MockEntry {
                name: local.name,
                is_dir: local.is_dir,
                modified,
                modified_rank,
                kind_label,
                size_bytes: local.size_bytes,
                size_label,
                hidden,
                parent_path: path.to_owned(),
                summary,
            }
        })
        .collect();
    Ok((entries, truncated))
}

/// 读取真实本地目录并转换为工作区展示条目（目录不存在/不可读时返回 None）。
pub(crate) fn real_entries_for_path(path: &str) -> Option<Vec<MockEntry>> {
    real_entries_for_path_limited(path)
        .ok()
        .map(|(entries, _)| entries)
}

/// 为右侧文件面板中的任意本地文件构建快速预览条目（仅用于只读预览）。
pub fn preview_entry_for_path(path: &str) -> Option<MockEntry> {
    let file_path = std::path::Path::new(path);
    let meta = std::fs::metadata(file_path).ok()?;
    let name = file_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())?;
    let parent = file_path
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let is_dir = meta.is_dir();
    let (modified, modified_rank) = format_modified_label(meta.modified().ok());
    let hidden = name.starts_with('.') || windows_hidden(Some(&meta));
    let kind_label = if is_dir {
        "文件夹".to_owned()
    } else {
        file_path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| format!("{} 文件", ext.to_ascii_uppercase()))
            .unwrap_or_else(|| "文件".to_owned())
    };
    let size_bytes = if is_dir { 0 } else { meta.len() };
    let size_label = format_file_size(size_bytes);
    let summary = if is_dir {
        format!("文件夹 · {path}")
    } else {
        format!("{} · {path}", size_label)
    };
    Some(MockEntry {
        name,
        is_dir,
        modified,
        modified_rank,
        kind_label,
        size_bytes,
        size_label,
        hidden,
        parent_path: parent,
        summary,
    })
}

#[cfg(test)]
mod right_panel_entries_tests {
    use super::*;

    fn entry(name: &str, is_dir: bool, size: u64, hidden: bool, modified: u64) -> LocalDirEntry {
        LocalDirEntry {
            name: name.to_owned(),
            path: format!("C:/demo/{name}"),
            is_dir,
            size_bytes: size,
            hidden,
            modified_secs: Some(modified),
        }
    }

    #[test]
    fn visible_entries_filter_sort_and_hide_dotfiles() {
        let mut tab = RightPanelTab::new(1, RightPanelMode::Files);
        tab.entries = vec![
            entry("zeta.txt", false, 10, false, 300),
            entry(".env", false, 1, true, 100),
            entry("src", true, 0, false, 200),
            entry("alpha.txt", false, 30, false, 200),
        ];
        let names = |entries: Vec<LocalDirEntry>| -> Vec<String> {
            entries.into_iter().map(|e| e.name).collect()
        };
        assert_eq!(
            names(visible_right_panel_entries(&tab)),
            vec!["src", "alpha.txt", "zeta.txt"]
        );
        tab.show_hidden = true;
        assert!(names(visible_right_panel_entries(&tab)).contains(&".env".to_owned()));
        tab.show_hidden = false;
        tab.file_sort = FileSortField::Size;
        tab.file_sort_desc = true;
        assert_eq!(
            names(visible_right_panel_entries(&tab)),
            vec!["src", "alpha.txt", "zeta.txt"]
        );
        tab.file_sort = FileSortField::Modified;
        tab.file_sort_desc = true;
        assert_eq!(
            names(visible_right_panel_entries(&tab)),
            vec!["src", "zeta.txt", "alpha.txt"]
        );
        tab.file_search.set_value("ALP");
        assert_eq!(names(visible_right_panel_entries(&tab)), vec!["alpha.txt"]);
    }

    #[test]
    fn file_sort_field_roundtrips_through_str() {
        for field in [
            FileSortField::Name,
            FileSortField::Size,
            FileSortField::Modified,
        ] {
            assert_eq!(FileSortField::parse(field.as_str()), field);
        }
        assert_eq!(FileSortField::parse("unknown"), FileSortField::Name);
    }
}

#[cfg(test)]
mod terminal_pane_tests {
    use super::*;
    use crate::fm_state::RightPanelMode;

    #[test]
    fn terminal_saved_pane_swaps_fields_and_runtime_ids_are_pane_aware() {
        assert_eq!(crate::shell::terminal_runtime_id(7, 0), "right-term-7");
        assert_eq!(crate::shell::terminal_runtime_id(7, 3), "right-term-7-p3");

        let mut tab = RightPanelTab::new(5, RightPanelMode::Terminal);
        tab.term_cwd = Some("C:\\alpha".to_owned());
        tab.term_pane_id = 0;
        tab.term_pane_order = vec![0, 1];
        tab.term_split_axis = Some(true);
        assert!(tab.is_terminal_split());
        let saved = tab.save_active_terminal_pane();
        assert_eq!(saved.pane_id, 0);
        assert_eq!(saved.term_cwd.as_deref(), Some("C:\\alpha"));

        let mut second = TerminalSavedPane::new_empty(1);
        second.term_cwd = Some("C:\\beta".to_owned());
        second.pane_id = 1;
        tab.load_terminal_pane(second);
        assert_eq!(tab.term_pane_id, 1);
        assert_eq!(tab.term_cwd.as_deref(), Some("C:\\beta"));

        tab.term_pane_order.clear();
        tab.term_pane_order.push(tab.term_pane_id);
        assert!(!tab.is_terminal_split());
        assert_eq!(tab.terminal_pane_ids(), vec![1]);
    }
}
