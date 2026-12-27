//! 终端屏幕快照、样式与 Shell 选择契约（纯数据结构，无 IO）。

use serde::{Deserialize, Serialize};

use crate::wsl::is_safe_wsl_distro_name;

/// 右侧内置终端可启动的 Shell。
///
/// 存储值由 [`TerminalShell::as_setting`] 生成：`cmd` / `powershell` / `pwsh` / `wsl:<distro>`。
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
        match lower.as_str() {
            "cmd" | "cmd.exe" => Self::Cmd,
            "pwsh" | "pwsh.exe" => Self::Pwsh,
            "powershell" | "powershell.exe" => Self::PowerShell,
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
    }

    #[test]
    fn terminal_shell_setting_roundtrips() {
        for shell in [
            TerminalShell::Cmd,
            TerminalShell::PowerShell,
            TerminalShell::Pwsh,
            TerminalShell::Wsl("Ubuntu".to_owned()),
        ] {
            assert_eq!(TerminalShell::parse(&shell.as_setting()), shell);
        }
        assert!(TerminalShell::Wsl("Ubuntu".to_owned()).is_wsl());
        assert!(!TerminalShell::Cmd.is_wsl());
    }
}
