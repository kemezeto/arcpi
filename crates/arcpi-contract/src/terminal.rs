//! 终端屏幕快照、样式与 Shell 选择契约（纯数据结构，无 IO）。

use serde::{Deserialize, Serialize};

use crate::wsl::is_safe_wsl_distro_name;

/// 右侧内置终端可启动的 Shell。
///
/// 存储值由 [`TerminalShell::as_setting`] 生成：`cmd` / `powershell` / `pwsh` / `wsl:<distro>` /
/// `git-bash` / `msys2-bash` / `nu` / `unix:<shell>`。
/// 未知值统一回退到 [`TerminalShell::PowerShell`]，避免把任意可执行文件名注入子进程。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum TerminalShell {
    Cmd,
    #[default]
    PowerShell,
    /// 显式使用 PowerShell 7（`pwsh.exe`）；不可用时由适配器报错，不静默回退。
    Pwsh,
    /// 指定 WSL 发行版的默认登录 Shell。
    Wsl(String),
    /// Git Bash（`bash.exe --login -i`）。
    GitBash,
    /// MSYS2 自带 bash（`msys64\usr\bin\bash.exe --login -i`）。
    Msys2Bash,
    /// Nushell（`nu`）。
    Nu,
    /// Unix 常见交互 Shell（`sh / bash / zsh / fish / nu / pwsh`）。
    Unix(String),
}

impl TerminalShell {
    /// 解析设置值并做白名单校验；无法识别时回退到 PowerShell。
    pub fn parse(raw: &str) -> Self {
        let raw = raw.trim();
        let lower = raw.to_ascii_lowercase();
        if lower.starts_with("wsl:") {
            let distro = raw[4..].trim();
            if !distro.is_empty() && is_safe_wsl_distro_name(distro) {
                return Self::Wsl(distro.to_owned());
            }
            return Self::PowerShell;
        }
        if lower.starts_with("unix:") {
            let name = raw[5..].trim().to_ascii_lowercase();
            if matches!(
                name.as_str(),
                "sh" | "bash" | "zsh" | "fish" | "nu" | "pwsh"
            ) {
                return Self::Unix(name);
            }
            return Self::PowerShell;
        }
        match lower.as_str() {
            "cmd" | "cmd.exe" => Self::Cmd,
            "pwsh" | "pwsh.exe" => Self::Pwsh,
            "powershell" | "powershell.exe" => Self::PowerShell,
            "git-bash" | "gitbash" | "git_bash" => Self::GitBash,
            "msys2-bash" | "msys2" | "msys2_bash" => Self::Msys2Bash,
            "nu" | "nushell" | "nu.exe" => Self::Nu,
            _ => Self::PowerShell,
        }
    }

    /// 持久化 / 比较用的规范字符串。
    pub fn as_setting(&self) -> String {
        match self {
            Self::Cmd => "cmd".to_owned(),
            Self::PowerShell => "powershell".to_owned(),
            Self::Pwsh => "pwsh".to_owned(),
            Self::Wsl(distro) => format!("wsl:{distro}"),
            Self::GitBash => "git-bash".to_owned(),
            Self::Msys2Bash => "msys2-bash".to_owned(),
            Self::Nu => "nu".to_owned(),
            Self::Unix(name) => format!("unix:{name}"),
        }
    }

    pub fn is_wsl(&self) -> bool {
        matches!(self, Self::Wsl(_))
    }
}

/// 终端前景色 / 背景色表示。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TerminalColor {
    #[default]
    Default,
    /// ANSI 16 色或 xterm 256 色调色板索引。
    Indexed(u8),
    /// 24-bit TrueColor RGB。
    Rgb(u8, u8, u8),
}

/// 终端下划线样式（SGR `4:n`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TerminalUnderlineStyle {
    #[default]
    None,
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

/// 终端单元格文字样式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TerminalStyle {
    pub fg: TerminalColor,
    pub bg: TerminalColor,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub inverse: bool,
    /// 下划线样式（与 `underline` 同步；旧快照缺省时按 `underline` 推断为单线）。
    #[serde(default)]
    pub underline_style: TerminalUnderlineStyle,
    /// 下划线颜色（SGR 58）；`Default` 表示与前景色相同。
    #[serde(default)]
    pub underline_color: TerminalColor,
    /// 删除线（SGR 9）。
    #[serde(default)]
    pub strike: bool,
    /// 隐藏（SGR 8）。
    #[serde(default)]
    pub hidden: bool,
    /// 闪烁（SGR 5/6）。
    #[serde(default)]
    pub blink: bool,
    /// OSC 8 超链接编号；0 表示没有。
    #[serde(default)]
    pub link: u16,
}

/// 同样式连续字符片段，便于 UI 按 run 批量绘制。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TerminalRun {
    pub text: String,
    pub style: TerminalStyle,
}

/// 单行终端快照。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TerminalRowSnapshot {
    pub runs: Vec<TerminalRun>,
    pub wrapped: bool,
}

/// 终端光标形状（DECSCUSR）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TerminalCursorShape {
    #[default]
    Block,
    Underline,
    Bar,
}

/// 回滚缓冲 + 屏幕的纯文本行（供终端全量查找）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TerminalHistoryLine {
    pub text: String,
    pub wrapped: bool,
}

/// 一段历史的文本快照；`start_line` 是第一条的绝对行号。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TerminalHistoryText {
    pub start_line: u64,
    pub lines: Vec<TerminalHistoryLine>,
}

/// OSC 8 超链接编号到地址的映射（快照内只保留当前屏幕仍引用的链接）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalLinkEntry {
    pub id: u16,
    pub url: String,
}

/// 终端内联图片来源格式（Kitty 图形协议）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TerminalImageFormat {
    Rgb,
    #[default]
    Rgba,
    Png,
}

/// Kitty 图形协议中的图片放置位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TerminalImagePlacement {
    pub image_id: u32,
    pub placement_id: u32,
    pub alt: bool,
    pub line: u64,
    pub col: u16,
    pub cols: u16,
    pub rows: u16,
    pub fit_cells: bool,
    pub src_x: u32,
    pub src_y: u32,
    pub src_w: u32,
    pub src_h: u32,
    pub cell_x: u16,
    pub cell_y: u16,
    pub z: i32,
}

/// Kitty 图形协议删除操作。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TerminalImageDelete {
    All {
        alt: bool,
        free: bool,
    },
    ById {
        id: u32,
        placement_id: u32,
        free: bool,
    },
    AtCursor {
        alt: bool,
        line: u64,
        col: u16,
        free: bool,
    },
    AtCell {
        alt: bool,
        line: u64,
        col: u16,
        z: Option<i32>,
        free: bool,
    },
    ByCol {
        alt: bool,
        col: u16,
        free: bool,
    },
    ByRow {
        alt: bool,
        line: u64,
        free: bool,
    },
    ByZ {
        alt: bool,
        z: i32,
        free: bool,
    },
    ClearScreen {
        alt: bool,
    },
}

/// 终端图形协议事件（由运行时的 VT 仿真产生，供 UI 解码与绘制）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TerminalGraphicsEvent {
    Transmit {
        id: u32,
        format: TerminalImageFormat,
        compressed: bool,
        width: u32,
        height: u32,
        data: Vec<u8>,
        placement: Option<TerminalImagePlacement>,
    },
    Place(TerminalImagePlacement),
    Delete(TerminalImageDelete),
}

/// 终端运行时事件（不进入屏幕快照，按需从运行时取出）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TerminalRuntimeEvent {
    /// OSC 7 当前工作目录（已从 `file://` 解码）。
    Cwd(String),
    /// 响铃（BEL）。
    Bell,
    /// 程序请求发送系统通知（OSC 9 / 777）。
    Notify { title: String, body: String },
    /// 程序请求写入剪贴板（OSC 52，已解码）。
    Clipboard(String),
    /// OSC 8 超链接定义。
    Link { id: u16, url: String },
    /// Kitty 图形协议事件（图片传输 / 放置 / 删除）。
    Graphics(TerminalGraphicsEvent),
}

/// 终端程序状态（OSC 7501）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TerminalStatusState {
    #[default]
    Idle,
    Working,
    Done,
    Blocked,
    Error,
}

impl TerminalStatusState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Working => "working",
            Self::Done => "done",
            Self::Blocked => "blocked",
            Self::Error => "error",
        }
    }
}

/// 程序停在 Blocked 时需要的用户操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TerminalStatusKind {
    Permission,
    Question,
    Auth,
}

/// 终端程序报告的状态（OSC 7501）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TerminalProgramStatus {
    pub state: TerminalStatusState,
    pub kind: Option<TerminalStatusKind>,
    pub progress: Option<u8>,
    pub app: Option<String>,
    pub title: Option<String>,
    pub msg: Option<String>,
}

/// shell 集成（OSC 133）划分的一条命令块；行号是绝对行号。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalBlock {
    pub id: u32,
    pub prompt: u64,
    pub command: u64,
    pub output: Option<u64>,
    pub end: Option<u64>,
    pub exit: Option<i32>,
    pub duration_ms: Option<u32>,
    pub text: String,
    pub cwd: String,
}

impl TerminalBlock {
    pub fn running(&self) -> bool {
        self.output.is_some() && self.exit.is_none()
    }
}

/// 终端可见屏幕完整快照（主屏 / 备用屏 / 回滚视图统一表示）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TerminalScreenSnapshot {
    pub cols: u16,
    pub rows: u16,
    pub cursor_col: u16,
    pub cursor_row: u16,
    pub cursor_visible: bool,
    #[serde(default)]
    pub cursor_shape: TerminalCursorShape,
    #[serde(default)]
    pub revision: u64,
    pub alt_screen: bool,
    pub bracketed_paste: bool,
    pub title: Option<String>,
    pub scrollback_len: usize,
    pub scroll_offset: usize,
    /// 当前终端模式位（如 `APP_CURSOR`、`ALT_SCREEN`、`BRACKETED_PASTE`）。
    pub modes_bits: u32,
    /// 当前程序启用的键盘协议标志位（Kitty 键盘协议 + `modifyOtherKeys`）。
    pub keyboard_flags: u8,
    pub lines: Vec<TerminalRowSnapshot>,
    /// 当前屏幕引用的 OSC 8 超链接地址。
    #[serde(default)]
    pub links: Vec<TerminalLinkEntry>,
    /// 当前可见第一行的绝对行号（用于把 OSC 133 命令块映射到屏幕行）。
    #[serde(default)]
    pub first_line: u64,
    /// shell 集成报告的命令块（OSC 133）。
    #[serde(default)]
    pub blocks: Vec<TerminalBlock>,
    /// 程序报告的状态（OSC 7501）。
    #[serde(default)]
    pub program_status: Option<TerminalProgramStatus>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_shell_parses_and_normalizes_known_values() {
        assert_eq!(TerminalShell::parse("cmd"), TerminalShell::Cmd);
        assert_eq!(
            TerminalShell::parse("PowerShell"),
            TerminalShell::PowerShell
        );
        assert_eq!(TerminalShell::parse("pwsh.exe"), TerminalShell::Pwsh);
        assert_eq!(
            TerminalShell::parse("wsl:Ubuntu"),
            TerminalShell::Wsl("Ubuntu".to_owned())
        );
        assert_eq!(
            TerminalShell::parse(" WSL:Ubuntu-22.04 "),
            TerminalShell::Wsl("Ubuntu-22.04".to_owned())
        );
    }

    #[test]
    fn terminal_shell_rejects_unsafe_wsl_and_unknown_values() {
        assert_eq!(
            TerminalShell::parse("wsl:../evil"),
            TerminalShell::PowerShell
        );
        assert_eq!(TerminalShell::parse("wsl:"), TerminalShell::PowerShell);
        assert_eq!(
            TerminalShell::parse("evil.exe & calc"),
            TerminalShell::PowerShell
        );
        assert_eq!(TerminalShell::parse(""), TerminalShell::PowerShell);
        assert_eq!(TerminalShell::parse("unix:evil"), TerminalShell::PowerShell);
        assert_eq!(
            TerminalShell::parse("unix:zsh"),
            TerminalShell::Unix("zsh".to_owned())
        );
        assert_eq!(TerminalShell::parse("git-bash"), TerminalShell::GitBash);
    }

    #[test]
    fn terminal_shell_setting_roundtrips() {
        for shell in [
            TerminalShell::Cmd,
            TerminalShell::PowerShell,
            TerminalShell::Pwsh,
            TerminalShell::Wsl("Ubuntu".to_owned()),
            TerminalShell::GitBash,
            TerminalShell::Msys2Bash,
            TerminalShell::Nu,
            TerminalShell::Unix("zsh".to_owned()),
        ] {
            assert_eq!(TerminalShell::parse(&shell.as_setting()), shell);
        }
        assert!(TerminalShell::Wsl("Ubuntu".to_owned()).is_wsl());
        assert!(!TerminalShell::Cmd.is_wsl());
    }
}
