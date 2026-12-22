use crate::input::TextFieldState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Details,
    Compact,
    Grid,
    Columns,
    Tiles,
}

impl ViewMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Details => "详细信息",
            Self::Compact => "紧凑列表",
            Self::Grid => "网格",
            Self::Columns => "分栏",
            Self::Tiles => "平铺",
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
            Self::Web => "网页",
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalDirEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct RightPanelTab {
    pub id: u64,
    pub mode: RightPanelMode,
    pub browse_path: Option<String>,
    pub entries: Vec<LocalDirEntry>,
    pub load_error: Option<String>,
    /// 右侧终端：输入框、累积输出与运行状态。
    pub term_input: TextFieldState,
    pub term_output: String,
    pub term_started: bool,
    pub term_running: bool,
    pub term_history: Vec<String>,
    pub term_history_idx: Option<usize>,
}

impl RightPanelTab {
    pub fn new(id: u64, mode: RightPanelMode) -> Self {
        Self {
            id,
            mode,
            browse_path: None,
            entries: Vec::new(),
            load_error: None,
            term_input: TextFieldState::new("输入命令后按 Enter 执行…"),
            term_output: String::new(),
            term_started: false,
            term_running: false,
            term_history: Vec::new(),
            term_history_idx: None,
        }
    }

    /// 标签短标题；`Files` 动态显示当前目录名（未关联时显示「文件」）。
    pub fn title(&self) -> String {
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

#[derive(Debug, Clone)]
pub struct RightPanelState {
    pub open: bool,
    pub expanded: bool,
    pub custom_width: Option<f32>,
    pub next_tab_id: u64,
    pub tabs: Vec<RightPanelTab>,
    pub active_tab_idx: usize,
}

impl Default for RightPanelState {
    fn default() -> Self {
        Self {
            open: false,
            expanded: false,
            custom_width: None,
            next_tab_id: 2,
            tabs: vec![RightPanelTab::new(1, RightPanelMode::Launcher)],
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
        let id = self.next_tab_id;
        self.next_tab_id += 1;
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

/// 只读扫描指定本地目录（文件夹在前、名称不区分大小写排序，最多返回 250 项防卡顿）。
pub fn read_local_dir(dir: &std::path::Path) -> Result<Vec<LocalDirEntry>, String> {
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
        items.push(LocalDirEntry {
            name,
            path: path.to_string_lossy().to_string(),
            is_dir,
            size_bytes,
        });
    }
    items.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    items.truncate(250);
    Ok(items)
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
