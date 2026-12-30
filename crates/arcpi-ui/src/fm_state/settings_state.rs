//! 设置页分类与设置状态（自 `fm_state.rs` 拆分）。

use super::*;

/// 设置页「主机环境」类目（智能体 / 拓展 / 模型API / 开发工具 / 权限）当前选中的主机作用域。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SettingsHostScope {
    #[default]
    Local,
    Wsl(String),
    Remote(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsCategory {
    #[default]
    General,
    Appearance,
    Chat,
    Notifications,
    Shortcuts,
    Account,
    Browser,
    Remote,
    Agents,
    Extensions,
    ModelApi,
    Memory,
    Bots,
    DevTools,
    Permissions,
    Usage,
    Storage,
    Updates,
    About,
}
impl SettingsCategory {
    pub const GROUPS: [&'static [Self]; 3] = [
        &[
            Self::General,
            Self::Appearance,
            Self::Chat,
            Self::Notifications,
            Self::Shortcuts,
            Self::Account,
            Self::Browser,
        ],
        &[
            Self::Remote,
            Self::Agents,
            Self::Extensions,
            Self::ModelApi,
            Self::Memory,
            Self::Bots,
            Self::DevTools,
            Self::Permissions,
            Self::Usage,
            Self::Storage,
        ],
        &[Self::Updates, Self::About],
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::General => "通用",
            Self::Appearance => "外观",
            Self::Chat => "对话",
            Self::Notifications => "通知",
            Self::Shortcuts => "快捷键",
            Self::Account => "账号",
            Self::Browser => "浏览器",
            Self::Remote => "远程控制",
            Self::Agents => "智能体",
            Self::Extensions => "拓展",
            Self::ModelApi => "模型API",
            Self::Memory => "记忆",
            Self::Bots => "Bots",
            Self::DevTools => "开发工具",
            Self::Permissions => "权限",
            Self::Usage => "用量",
            Self::Storage => "存储",
            Self::Updates => "更新",
            Self::About => "关于",
        }
    }

    /// 是否为按主机独立管理的设置分类（显示顶部主机作用域切换条）。
    pub fn is_host_scoped(self) -> bool {
        matches!(
            self,
            Self::Agents | Self::Extensions | Self::ModelApi | Self::DevTools | Self::Permissions
        )
    }

    /// 尚未接入真实能力的占位分类，在设置侧栏中隐藏以减少噪音。
    pub fn is_placeholder(self) -> bool {
        matches!(self, Self::Memory | Self::Bots)
    }

    pub fn keywords(self) -> &'static str {
        match self {
            Self::General => "通用 语言 启动 后台 托盘 悬浮球 悬浮窗 桌面 重置",
            Self::Appearance => "外观 主题 暗色 浅色 柔灰 字号 侧栏",
            Self::Chat => "对话 流式 markdown 换行",
            Self::Notifications => "通知 审批 声音 提示",
            Self::Shortcuts => "快捷键 键位 ctrl",
            Self::Account => "账号 登录 同步",
            Self::Browser => "浏览器 链接 预览",
            Self::Remote => "远程控制 安卓 android 配对 手机 remote wsl ssh 主机",
            Self::Agents => "智能体 claude codex pi cli",
            Self::Extensions => "拓展 扩展 extensions mcp skill skills 技能 工具 同步",
            Self::ModelApi => "模型 api key 端点",
            Self::Memory => "记忆 上下文 知识",
            Self::Bots => "bots 机器人 自动化",
            Self::DevTools => "开发工具 日志 终端 调试",
            Self::Permissions => "权限 审批 安全 manual",
            Self::Usage => "用量 token 配额 统计",
            Self::Storage => "存储 sqlite 数据库 缓存",
            Self::Updates => "更新 版本 检查",
            Self::About => "关于 arcpi 许可 agpl-3.0 agpl",
        }
    }

    pub fn all() -> Vec<Self> {
        Self::GROUPS.into_iter().flatten().copied().collect()
    }
}
#[derive(Debug, Clone)]
pub struct SettingsState {
    pub active: SettingsCategory,
    pub search: TextFieldState,
    pub search_focused: bool,
    pub tab_strip_place: TabStripPlace,
    pub launch_on_startup: bool,
    pub show_tray_icon: bool,
    pub keep_running_in_bg: bool,
    /// 主窗口最小化后在桌面右下角显示项目 Logo 悬浮球。
    pub show_floating_ball: bool,
    pub stream_markdown: bool,
    pub enter_to_send: bool,
    pub notify_on_approval: bool,
    pub notify_on_complete: bool,
    pub browser_open_external: bool,
    pub remote_wsl_auto_detect: bool,
    /// 是否启用 Android 远程访问（持久化偏好；启动时按此尝试启动远程服务）。
    pub remote_enabled: bool,
    /// 是否允许远程服务监听局域网/虚拟网卡地址（默认仅 127.0.0.1）。
    pub remote_allow_lan: bool,
    /// 远程服务监听端口（默认 `4567`，范围 `1024..=65535`）。
    pub remote_port: u16,
    /// 局域网模式下绑定的指定 IPv4（`None` 表示全部网卡 `0.0.0.0`）。
    pub remote_bind_ip: Option<String>,
    /// 自托管加密中继地址（`http://host:4568`）。
    pub remote_relay_url: Option<String>,
    /// 自托管加密中继访问密钥（导出设置时自动脱敏）。
    pub remote_relay_key: Option<String>,
    /// 远程访问服务/配对/设备的瞬态展示状态（不持久化）。
    pub remote: crate::remote_ui::RemoteAccessUiState,
    pub remember_memory_across_sessions: bool,
    pub auto_check_updates: bool,
    pub reduce_motion: bool,
    /// 右侧终端使用的 shell：`cmd` / `powershell` / `pwsh` / `wsl:<distro>`。
    pub terminal_shell: String,
    /// 右侧终端字号（px，10.0..=22.0；Ctrl+= / Ctrl+- / Ctrl+0 调整）。
    pub terminal_font_size: f32,
    /// 终端字体连字（Cascadia Mono 等支持连字的字体）。
    pub terminal_ligatures: bool,
    /// P0/P1 扩展设置项。
    pub ext: crate::settings_extras::ExtendedSettings,
    /// 最近一次本地存储空间扫描缓存（瞬态，不持久化）。
    pub storage_scan: Option<crate::settings_extras::StorageScanReport>,
    /// 最近一次探测到的系统 Git CLI 版本文本（瞬态）。
    pub git_cli_status: Option<String>,
    /// 全部重置按钮的二次确认武装状态（瞬态）。
    pub confirm_reset_all: bool,
    /// 已归档会话删除二次确认目标 `(project_id, session_id)`（瞬态）。
    pub confirm_delete_archived: Option<(u64, u64)>,
    /// Git Diff 预览是否展开全部行（瞬态）。
    pub git_diff_expanded: bool,
    /// 最近一次点击复制的控件 ID 与时间，用于 1.5s 对勾态反馈（瞬态）。
    pub copied_feedback: Option<(String, Instant)>,
    /// 主机环境类设置当前选中的作用域（瞬态，默认本机）。
    pub host_scope: SettingsHostScope,
    /// 「拓展（MCP & Skills）」聚合状态（瞬态，按需加载）。
    pub extensions: crate::extensions_state::ExtensionsUiState,
}
impl Default for SettingsState {
    fn default() -> Self {
        Self {
            active: SettingsCategory::General,
            search: TextFieldState::new("查找设置"),
            search_focused: false,
            tab_strip_place: TabStripPlace::TitleBar,
            launch_on_startup: true,
            show_tray_icon: true,
            keep_running_in_bg: true,
            show_floating_ball: true,
            stream_markdown: true,
            enter_to_send: true,
            notify_on_approval: true,
            notify_on_complete: true,
            browser_open_external: true,
            remote_wsl_auto_detect: true,
            remote_enabled: false,
            remote_allow_lan: false,
            remote_port: 4567,
            remote_bind_ip: None,
            remote_relay_url: None,
            remote_relay_key: None,
            remote: crate::remote_ui::RemoteAccessUiState::default(),
            remember_memory_across_sessions: true,
            auto_check_updates: true,
            reduce_motion: false,
            terminal_shell: "powershell".to_owned(),
            terminal_font_size: 13.0,
            terminal_ligatures: false,
            ext: crate::settings_extras::ExtendedSettings::default(),
            storage_scan: None,
            git_cli_status: None,
            confirm_reset_all: false,
            confirm_delete_archived: None,
            git_diff_expanded: false,
            copied_feedback: None,
            host_scope: SettingsHostScope::Local,
            extensions: crate::extensions_state::ExtensionsUiState::default(),
        }
    }
}
impl SettingsState {
    pub fn matches_query(&self, cat: SettingsCategory) -> bool {
        let q = self.search.value.trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        cat.label().to_lowercase().contains(&q) || cat.keywords().to_lowercase().contains(&q)
    }

    pub fn filtered_groups(&self) -> Vec<Vec<SettingsCategory>> {
        SettingsCategory::GROUPS
            .into_iter()
            .map(|group| {
                group
                    .iter()
                    .copied()
                    .filter(|c| self.matches_query(*c))
                    .collect::<Vec<_>>()
            })
            .filter(|g| !g.is_empty())
            .collect()
    }
}
