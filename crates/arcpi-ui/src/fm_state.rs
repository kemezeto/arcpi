use std::collections::HashMap;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarSectionId {
    Home,
    Favorites,
    RecycleBin,
    Shelf,
    ThisPc,
    Network,
}

impl SidebarSectionId {
    pub fn label(self) -> &'static str {
        match self {
            Self::Home => "主页",
            Self::Favorites => "收藏夹",
            Self::RecycleBin => "回收站",
            Self::Shelf => "暂存架",
            Self::ThisPc => "此电脑",
            Self::Network => "网络",
        }
    }
}

#[derive(Debug, Clone)]
pub struct SidebarSectionConfig {
    pub id: SidebarSectionId,
    pub visible: bool,
    pub expanded: bool,
}

#[derive(Debug, Clone)]
pub struct FolderPrefs {
    pub view: ViewMode,
    pub sort_field: SortField,
    pub sort_dir: SortDir,
    pub group_mode: GroupMode,
    pub show_modified_col: bool,
    pub show_kind_col: bool,
    pub show_size_col: bool,
}

impl Default for FolderPrefs {
    fn default() -> Self {
        Self {
            view: ViewMode::Details,
            sort_field: SortField::Name,
            sort_dir: SortDir::Asc,
            group_mode: GroupMode::None,
            show_modified_col: true,
            show_kind_col: true,
            show_size_col: true,
        }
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

#[derive(Debug, Clone)]
pub struct PaneTab {
    pub id: u64,
    pub path: String,
    pub history: Vec<String>,
    pub history_idx: usize,
    pub selected: Option<String>,
}

impl PaneTab {
    pub fn new(id: u64, path: impl Into<String>) -> Self {
        let p = path.into();
        Self {
            id,
            history: vec![p.clone()],
            history_idx: 0,
            path: p,
            selected: None,
        }
    }

    pub fn display_title(&self) -> String {
        if self.path == "D:\\" || self.path == "C:\\" {
            return self.path.clone();
        }
        self.path
            .trim_end_matches('\\')
            .rsplit('\\')
            .next()
            .unwrap_or(&self.path)
            .to_owned()
    }

    pub fn navigate(&mut self, target: String) {
        if self.path == target {
            return;
        }
        self.history.truncate(self.history_idx + 1);
        self.history.push(target.clone());
        self.history_idx = self.history.len() - 1;
        self.path = target;
        self.selected = None;
    }

    pub fn can_back(&self) -> bool {
        self.history_idx > 0
    }

    pub fn can_forward(&self) -> bool {
        self.history_idx + 1 < self.history.len()
    }

    pub fn go_back(&mut self) -> bool {
        if !self.can_back() {
            return false;
        }
        self.history_idx -= 1;
        self.path = self.history[self.history_idx].clone();
        self.selected = None;
        true
    }

    pub fn go_forward(&mut self) -> bool {
        if !self.can_forward() {
            return false;
        }
        self.history_idx += 1;
        self.path = self.history[self.history_idx].clone();
        self.selected = None;
        true
    }

    pub fn go_up(&mut self) -> bool {
        if self.path == "D:\\" || self.path == "C:\\" || self.path == "此电脑" {
            if self.path != "此电脑" {
                self.navigate("此电脑".to_owned());
                return true;
            }
            return false;
        }
        if let Some(parent) = parent_of(&self.path) {
            self.navigate(parent);
            return true;
        }
        false
    }
}

pub fn parent_of(path: &str) -> Option<String> {
    let trimmed = path.trim_end_matches('\\');
    if !trimmed.contains('\\') {
        return None;
    }
    let (parent, _) = trimmed.rsplit_once('\\')?;
    if parent.ends_with(':') {
        Some(format!("{parent}\\"))
    } else {
        Some(parent.to_owned())
    }
}

#[derive(Debug, Clone)]
pub enum UndoAction {
    RestoreCreated { parent_path: String, name: String },
    RestoreDeleted { entry: MockEntry },
}

#[derive(Debug, Clone)]
pub struct OperationLog {
    pub id: u64,
    pub label: String,
    pub detail: String,
    pub timestamp: String,
}

#[derive(Debug, Clone)]
pub struct ToastNotice {
    pub message: String,
    pub can_undo: bool,
}

#[derive(Debug, Clone)]
pub enum FmOverlay {
    SortMenu,
    ViewMenu,
    SearchOptions,
    QuickPreview { entry: MockEntry },
    NewFolderModal { input: TextFieldState },
    SettingsModal,
}

/// 仿文件管理器 Mock 状态机（独立于 arcpi-core，方便后期替换为 Agent 会话数据源）。
pub struct FmState {
    pub next_id: u64,
    pub sidebar_collapsed: bool,
    pub sidebar_sections: Vec<SidebarSectionConfig>,
    pub tabs: Vec<PaneTab>,
    pub active_tab_idx: usize,
    pub dual_pane_enabled: bool,
    pub secondary_path: String,
    pub secondary_selected: Option<String>,
    pub focused_secondary: bool,
    pub aux_panel: AuxiliaryPanel,
    pub show_hidden: bool,
    pub search_query: TextFieldState,
    pub search_focused: bool,
    pub search_include_subfolders: bool,
    pub search_folders_only: bool,
    pub folder_prefs: HashMap<String, FolderPrefs>,
    pub entries: Vec<MockEntry>,
    pub undo_stack: Vec<UndoAction>,
    pub operations: Vec<OperationLog>,
    pub toast: Option<ToastNotice>,
    pub overlay: Option<FmOverlay>,
    pub new_folder_counter: usize,
}

impl Default for FmState {
    fn default() -> Self {
        Self::new()
    }
}

impl FmState {
    pub fn new() -> Self {
        let mut prefs = HashMap::new();
        prefs.insert("D:\\".to_owned(), FolderPrefs::default());

        let tabs = vec![PaneTab::new(1, "D:\\")];
        let mut state = Self {
            next_id: 2,
            sidebar_collapsed: false,
            sidebar_sections: vec![
                SidebarSectionConfig {
                    id: SidebarSectionId::Home,
                    visible: true,
                    expanded: true,
                },
                SidebarSectionConfig {
                    id: SidebarSectionId::Favorites,
                    visible: true,
                    expanded: true,
                },
                SidebarSectionConfig {
                    id: SidebarSectionId::RecycleBin,
                    visible: true,
                    expanded: true,
                },
                SidebarSectionConfig {
                    id: SidebarSectionId::Shelf,
                    visible: true,
                    expanded: false,
                },
                SidebarSectionConfig {
                    id: SidebarSectionId::ThisPc,
                    visible: true,
                    expanded: false,
                },
                SidebarSectionConfig {
                    id: SidebarSectionId::Network,
                    visible: true,
                    expanded: true,
                },
            ],
            tabs,
            active_tab_idx: 0,
            dual_pane_enabled: false,
            secondary_path: "下载".to_owned(),
            secondary_selected: None,
            focused_secondary: false,
            aux_panel: AuxiliaryPanel::None,
            show_hidden: false,
            search_query: TextFieldState::new(""),
            search_focused: false,
            search_include_subfolders: false,
            search_folders_only: false,
            folder_prefs: prefs,
            entries: build_mock_entries(),
            undo_stack: Vec::new(),
            operations: vec![OperationLog {
                id: 1,
                label: "已就绪".to_owned(),
                detail: "Mock 数据已载入（零磁盘写入）".to_owned(),
                timestamp: "刚刚".to_owned(),
            }],
            toast: None,
            overlay: None,
            new_folder_counter: 1,
        };
        // 默认选中 D:\ 的首条以演示预览面板
        if let Some(first) = state.visible_entries_for("D:\\").first() {
            let name = first.name.clone();
            state.tabs[0].selected = Some(name);
        }
        state
    }

    pub fn active_tab(&self) -> &PaneTab {
        &self.tabs[self.active_tab_idx.min(self.tabs.len() - 1)]
    }

    pub fn active_tab_mut(&mut self) -> &mut PaneTab {
        let idx = self.active_tab_idx.min(self.tabs.len() - 1);
        &mut self.tabs[idx]
    }

    pub fn current_path(&self) -> String {
        if self.dual_pane_enabled && self.focused_secondary {
            self.secondary_path.clone()
        } else {
            self.active_tab().path.clone()
        }
    }

    pub fn prefs_for(&self, path: &str) -> FolderPrefs {
        self.folder_prefs.get(path).cloned().unwrap_or_default()
    }

    pub fn prefs_mut(&mut self, path: &str) -> &mut FolderPrefs {
        self.folder_prefs.entry(path.to_owned()).or_default()
    }

    pub fn navigate_current(&mut self, target: impl Into<String>) {
        let t = target.into();
        if self.dual_pane_enabled && self.focused_secondary {
            self.secondary_path = t;
            self.secondary_selected = None;
        } else {
            self.active_tab_mut().navigate(t);
        }
        self.search_query.value.clear();
    }

    pub fn open_new_tab(&mut self, path: impl Into<String>) {
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(PaneTab::new(id, path));
        self.active_tab_idx = self.tabs.len() - 1;
        self.focused_secondary = false;
    }

    pub fn close_tab(&mut self, idx: usize) {
        if self.tabs.len() <= 1 || idx >= self.tabs.len() {
            return;
        }
        self.tabs.remove(idx);
        if self.active_tab_idx >= self.tabs.len() {
            self.active_tab_idx = self.tabs.len() - 1;
        }
    }

    pub fn move_sidebar_section(&mut self, idx: usize, delta: isize) {
        let target = idx as isize + delta;
        if target < 0 || target as usize >= self.sidebar_sections.len() {
            return;
        }
        self.sidebar_sections.swap(idx, target as usize);
    }

    pub fn visible_entries_for(&self, path: &str) -> Vec<MockEntry> {
        let prefs = self.prefs_for(path);
        let q = self.search_query.value.trim().to_lowercase();
        let mut out: Vec<MockEntry> = self
            .entries
            .iter()
            .filter(|e| {
                let path_ok = if !q.is_empty() && self.search_include_subfolders {
                    true
                } else {
                    e.parent_path == path
                };
                if !path_ok {
                    return false;
                }
                if !self.show_hidden && e.hidden {
                    return false;
                }
                if self.search_folders_only && !e.is_dir {
                    return false;
                }
                if !q.is_empty() && !e.name.to_lowercase().contains(&q) {
                    return false;
                }
                true
            })
            .cloned()
            .collect();

        out.sort_by(|a, b| {
            // 目录始终优先（标准文件管理器行为）
            let dir_ord = b.is_dir.cmp(&a.is_dir);
            if dir_ord != std::cmp::Ordering::Equal {
                return dir_ord;
            }
            let ord = match prefs.sort_field {
                SortField::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                SortField::Modified => a.modified_rank.cmp(&b.modified_rank),
                SortField::Kind => a.kind_label.cmp(&b.kind_label),
                SortField::Size => a.size_bytes.cmp(&b.size_bytes),
            };
            match prefs.sort_dir {
                SortDir::Asc => ord,
                SortDir::Desc => ord.reverse(),
            }
        });
        out
    }

    pub fn hidden_count_for(&self, path: &str) -> usize {
        self.entries
            .iter()
            .filter(|e| e.parent_path == path && e.hidden)
            .count()
    }

    pub fn selected_entry(&self) -> Option<MockEntry> {
        let (path, sel) = if self.dual_pane_enabled && self.focused_secondary {
            (&self.secondary_path, self.secondary_selected.as_deref()?)
        } else {
            let tab = self.active_tab();
            (&tab.path, tab.selected.as_deref()?)
        };
        self.entries
            .iter()
            .find(|e| e.parent_path == *path && e.name == sel)
            .cloned()
    }

    pub fn create_mock_folder(&mut self, custom_name: Option<String>) {
        let parent = self.current_path();
        let name = custom_name
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                let n = format!("新建文件夹 {}", self.new_folder_counter);
                self.new_folder_counter += 1;
                n
            });
        let entry = MockEntry {
            name: name.clone(),
            is_dir: true,
            modified: "刚刚".to_owned(),
            modified_rank: 0,
            kind_label: "文件夹".to_owned(),
            size_bytes: 0,
            size_label: "0 B".to_owned(),
            hidden: false,
            parent_path: parent.clone(),
            summary: format!("在 {parent} 中创建的示例文件夹"),
        };
        self.entries.insert(0, entry);
        self.undo_stack.push(UndoAction::RestoreCreated {
            parent_path: parent.clone(),
            name: name.clone(),
        });
        self.record_op("新建文件夹", format!("{parent} → {name}"));
        self.toast = Some(ToastNotice {
            message: format!("已新建「{name}」"),
            can_undo: true,
        });
        if self.dual_pane_enabled && self.focused_secondary {
            self.secondary_selected = Some(name);
        } else {
            self.active_tab_mut().selected = Some(name);
        }
    }

    pub fn delete_selected_to_recycle(&mut self) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let parent = entry.parent_path.clone();
        let name = entry.name.clone();
        self.entries
            .retain(|e| !(e.parent_path == parent && e.name == name));
        self.undo_stack.push(UndoAction::RestoreDeleted {
            entry: entry.clone(),
        });
        self.record_op("移至回收站", format!("{parent} · {name}"));
        self.toast = Some(ToastNotice {
            message: format!("已移除「{name}」"),
            can_undo: true,
        });
        if self.dual_pane_enabled && self.focused_secondary {
            self.secondary_selected = None;
        } else {
            self.active_tab_mut().selected = None;
        }
    }

    pub fn undo_last(&mut self) -> bool {
        let Some(action) = self.undo_stack.pop() else {
            return false;
        };
        match action {
            UndoAction::RestoreCreated { parent_path, name } => {
                self.entries
                    .retain(|e| !(e.parent_path == parent_path && e.name == name));
                self.record_op("已撤销新建", name.clone());
                self.toast = Some(ToastNotice {
                    message: format!("已撤销新建「{name}」"),
                    can_undo: !self.undo_stack.is_empty(),
                });
            }
            UndoAction::RestoreDeleted { entry } => {
                let name = entry.name.clone();
                self.entries.push(entry);
                self.record_op("已撤销删除", name.clone());
                self.toast = Some(ToastNotice {
                    message: format!("已恢复「{name}」"),
                    can_undo: !self.undo_stack.is_empty(),
                });
            }
        }
        true
    }

    pub fn record_paste_mock(&mut self) {
        let path = self.current_path();
        self.record_op("模拟粘贴", format!("目标：{path}（纯 UI Mock）"));
        self.toast = Some(ToastNotice {
            message: "剪贴板为空（Mock 演示）".to_owned(),
            can_undo: false,
        });
    }

    fn record_op(&mut self, label: &str, detail: String) {
        let id = self.next_id;
        self.next_id += 1;
        self.operations.insert(
            0,
            OperationLog {
                id,
                label: label.to_owned(),
                detail,
                timestamp: "刚刚".to_owned(),
            },
        );
        self.operations.truncate(20);
    }
}

fn dir(parent: &str, name: &str, modified: &str, rank: u32, bytes: u64, size: &str) -> MockEntry {
    MockEntry {
        name: name.to_owned(),
        is_dir: true,
        modified: modified.to_owned(),
        modified_rank: rank,
        kind_label: "文件夹".to_owned(),
        size_bytes: bytes,
        size_label: size.to_owned(),
        hidden: false,
        parent_path: parent.to_owned(),
        summary: format!("示例工作区目录 · {size} · 最近修改 {modified}"),
    }
}

fn hidden_dir(parent: &str, name: &str, modified: &str, rank: u32, size: &str) -> MockEntry {
    MockEntry {
        hidden: true,
        ..dir(parent, name, modified, rank, 1024, size)
    }
}

fn file_item(
    parent: &str,
    name: &str,
    modified: &str,
    rank: u32,
    kind: &str,
    bytes: u64,
    size: &str,
) -> MockEntry {
    MockEntry {
        name: name.to_owned(),
        is_dir: false,
        modified: modified.to_owned(),
        modified_rank: rank,
        kind_label: kind.to_owned(),
        size_bytes: bytes,
        size_label: size.to_owned(),
        hidden: false,
        parent_path: parent.to_owned(),
        summary: format!("{kind} · {size} · 修改于 {modified}"),
    }
}

fn build_mock_entries() -> Vec<MockEntry> {
    let mb = 1024 * 1024u64;
    let gb = 1024 * mb;
    vec![
        // 1:1 参考图 D:\ 目录清单
        dir("D:\\", "_SolidSQUAD_", "3月7日", 307, 51 * mb, "51 MB"),
        dir("D:\\", "ArcMD", "12月18日", 1218, 60 * mb, "60 MB"),
        dir("D:\\", "autohotkey", "12月3日", 1203, 13 * mb, "13 MB"),
        dir("D:\\", "blender", "11月24日", 1124, 961 * mb, "961 MB"),
        dir("D:\\", "ccdesk", "12月17日", 1217, 0, "0 B"),
        dir("D:\\", "DBX", "12月14日", 1214, 93 * mb, "93 MB"),
        dir("D:\\", "EVCapture", "12月8日", 1208, 145 * mb, "145 MB"),
        dir(
            "D:\\",
            "HEU_KMS_Activator_v64.0.0",
            "8月1日",
            801,
            5 * mb,
            "5.1 MB",
        ),
        dir("D:\\", "influxdb3", "3月30日", 330, 50 * mb, "50 MB"),
        dir("D:\\", "jianyin", "12月10日", 1210, 404 * mb, "404 MB"),
        dir("D:\\", "JianyingPro", "12月2日", 1202, 3 * gb, "3.3 GB"),
        dir("D:\\", "JianyingPro Drafts", "12月10日", 1210, mb, "1.2 MB"),
        dir("D:\\", "khealtheye", "11月6日", 1106, 93 * mb, "93 MB"),
        dir("D:\\", "kuttu", "12月18日", 1218, 586 * mb, "586 MB"),
        dir("D:\\", "linux", "12月16日", 1216, 0, "0 B"),
        dir("D:\\", "magpie", "今天 13:25", 1300, 117 * mb, "117 MB"),
        dir("D:\\", "minerU", "12月16日", 1216, 0, "0 B"),
        dir("D:\\", "obs-studio", "12月16日", 1216, 234 * 1024, "234 KB"),
        dir("D:\\", "postgresql", "11月24日", 1124, 313 * mb, "313 MB"),
        dir("D:\\", "Program Files", "7月23日", 723, 923 * mb, "923 MB"),
        dir("D:\\", "ProgramData", "3月17日", 317, 2 * gb, "1.6 GB"),
        dir("D:\\", "Sanpin", "3月7日", 307, gb, "1.2 GB"),
        dir("D:\\", "SOLIDWORKS Corp", "3月7日", 307, 22 * gb, "22 GB"),
        dir("D:\\", "SOLIDWORKS Data", "3月7日", 307, 454 * mb, "454 MB"),
        dir("D:\\", "temp", "11月20日", 1120, 0, "0 B"),
        // 5 个隐藏项（Ctrl+H 显示）
        hidden_dir("D:\\", "$RECYCLE.BIN", "3月7日", 307, "4 KB"),
        hidden_dir("D:\\", "System Volume Information", "3月7日", 307, "0 B"),
        hidden_dir("D:\\", ".git", "今天 15:30", 1350, "2.4 MB"),
        hidden_dir("D:\\", ".cache", "12月19日", 1219, "18 MB"),
        hidden_dir("D:\\", "pagefile.sys", "今天 09:00", 1290, "4.0 GB"),
        // 其他导航节点示例数据
        dir(
            "主页",
            "Claude Code 工作区",
            "今天 16:10",
            1400,
            12 * mb,
            "12 MB",
        ),
        dir("主页", "Codex 审查空间", "今天 15:40", 1380, 4 * mb, "4 MB"),
        dir("主页", "Pi 轻量实验", "昨天", 1200, 2 * mb, "2 MB"),
        dir("桌面", "ArcPi 快捷方式", "今天 15:00", 1350, 0, "0 B"),
        file_item(
            "桌面",
            "需求说明 v1.0.md",
            "今天 15:22",
            1360,
            "Markdown 文档",
            14200,
            "14 KB",
        ),
        dir("下载", "rustup", "今天 15:30", 1370, 12 * mb, "12 MB"),
        file_item(
            "下载",
            "ai-dev-playbook.zip",
            "今天 15:18",
            1355,
            "ZIP 压缩包",
            4 * mb,
            "4.2 MB",
        ),
        file_item(
            "文档",
            "架构设计.md",
            "今天 15:25",
            1365,
            "Markdown 文档",
            18500,
            "18 KB",
        ),
        file_item(
            "文档",
            "PRD.md",
            "今天 15:22",
            1362,
            "Markdown 文档",
            24000,
            "24 KB",
        ),
        file_item(
            "图片",
            "layout-reference.png",
            "今天 16:22",
            1410,
            "PNG 图片",
            320 * 1024,
            "320 KB",
        ),
        file_item(
            "音乐",
            "focus-lofi.mp3",
            "12月1日",
            1201,
            "MP3 音频",
            6 * mb,
            "6.1 MB",
        ),
        file_item(
            "视频",
            "demo-capture.mp4",
            "12月8日",
            1208,
            "MP4 视频",
            48 * mb,
            "48 MB",
        ),
        dir(
            "此电脑",
            "本地磁盘 (C:)",
            "今天 09:00",
            1290,
            180 * gb,
            "180 GB",
        ),
        dir(
            "此电脑",
            "数据磁盘 (D:)",
            "今天 13:25",
            1300,
            32 * gb,
            "32 GB",
        ),
        dir("回收站", "旧构建缓存", "昨天", 1200, 120 * mb, "120 MB"),
        dir(
            "暂存架",
            "待分发上下文",
            "今天 14:10",
            1320,
            48 * 1024,
            "48 KB",
        ),
        dir("网络", "Local-NAS", "12月10日", 1210, 0, "网络位置"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fm_state_remembers_view_and_sort_per_folder() {
        let mut state = FmState::new();
        state.prefs_mut("D:\\").view = ViewMode::Grid;
        state.prefs_mut("D:\\").sort_field = SortField::Size;
        state.prefs_mut("D:\\").sort_dir = SortDir::Desc;

        assert_eq!(state.prefs_for("D:\\").view, ViewMode::Grid);
        assert_eq!(state.prefs_for("D:\\").sort_field, SortField::Size);
        assert_eq!(state.prefs_for("文档").view, ViewMode::Details);
        assert_eq!(state.prefs_for("文档").sort_field, SortField::Name);
    }

    #[test]
    fn fm_state_hidden_toggle_and_undo_create_work() {
        let mut state = FmState::new();
        let without_hidden = state.visible_entries_for("D:\\").len();
        assert_eq!(state.hidden_count_for("D:\\"), 5);
        state.show_hidden = true;
        assert_eq!(state.visible_entries_for("D:\\").len(), without_hidden + 5);

        state.create_mock_folder(Some("test-dir".to_owned()));
        assert!(state
            .visible_entries_for("D:\\")
            .iter()
            .any(|e| e.name == "test-dir"));
        assert!(state.undo_last());
        assert!(!state
            .visible_entries_for("D:\\")
            .iter()
            .any(|e| e.name == "test-dir"));
    }

    #[test]
    fn fm_state_sidebar_sections_reorder_and_tabs_manage() {
        let mut state = FmState::new();
        let first = state.sidebar_sections[0].id;
        let second = state.sidebar_sections[1].id;
        state.move_sidebar_section(0, 1);
        assert_eq!(state.sidebar_sections[0].id, second);
        assert_eq!(state.sidebar_sections[1].id, first);

        state.open_new_tab("文档");
        assert_eq!(state.tabs.len(), 2);
        assert_eq!(state.current_path(), "文档");
        state.close_tab(1);
        assert_eq!(state.tabs.len(), 1);
    }
}
