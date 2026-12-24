//! 终端文本处理：ANSI 清理、输出筛选与 `cd` 工作目录跟踪（零依赖）。

use std::path::{Component, Path, PathBuf};

/// 清理 ANSI 转义序列（CSI / OSC / 单字符 ESC），终端面板只展示安全纯文本。
pub fn strip_ansi_sequences(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\u{1b}' {
            out.push(ch);
            continue;
        }
        match chars.peek().copied() {
            Some('[') => {
                chars.next();
                for next in chars.by_ref() {
                    if ('\u{40}'..='\u{7e}').contains(&next) {
                        break;
                    }
                }
            }
            Some(']') => {
                chars.next();
                while let Some(next) = chars.next() {
                    if next == '\u{07}' {
                        break;
                    }
                    if next == '\u{1b}' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
            Some(_) => {
                chars.next();
            }
            None => {}
        }
    }
    out
}

/// 规范化终端输出：去 ANSI、统一换行、移除不可见控制字符（保留换行与制表符）。
pub fn normalize_terminal_output(raw: &str) -> String {
    let stripped = strip_ansi_sequences(raw);
    let mut out = String::with_capacity(stripped.len());
    let mut chars = stripped.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\n');
            }
            '\n' | '\t' => out.push(ch),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// 按关键字筛选输出行（不区分大小写）；空关键字返回原文。
pub fn filter_terminal_output(output: &str, query: &str) -> String {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return output.to_owned();
    }
    let matched: Vec<&str> = output
        .lines()
        .filter(|line| line.to_lowercase().contains(&needle))
        .take(2000)
        .collect();
    if matched.is_empty() {
        "无匹配输出".to_owned()
    } else {
        matched.join("\n")
    }
}

/// 终端输出显示窗口：仅保留末尾 `max_lines` 行，返回 `(显示文本, 隐藏行数)`。
pub fn terminal_display_window(output: &str, max_lines: usize) -> (String, usize) {
    let max_lines = max_lines.max(1);
    let lines: Vec<&str> = output.lines().collect();
    if lines.len() <= max_lines {
        return (output.to_owned(), 0);
    }
    let hidden = lines.len() - max_lines;
    (lines[hidden..].join("\n"), hidden)
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// 从 `cd` 命令推断新的工作目录；仅当目标目录真实存在时返回规范化路径。
pub fn resolve_cd_command(current: Option<&str>, raw_line: &str) -> Option<String> {
    let trimmed = raw_line.trim();
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let head = parts.next()?;
    if !head.eq_ignore_ascii_case("cd") {
        return None;
    }
    let mut target = parts.next()?.trim();
    if target.is_empty() || target.contains(['&', '|', ';', '<', '>']) {
        return None;
    }
    if target.len() >= 2
        && (target.starts_with('"') && target.ends_with('"')
            || target.starts_with('\'') && target.ends_with('\''))
    {
        target = &target[1..target.len() - 1];
    }
    let lower = target.to_ascii_lowercase();
    if lower == "/d" {
        return None;
    }
    if lower.starts_with("/d ") {
        target = target[3..].trim();
    }
    if target.is_empty() {
        return None;
    }
    let candidate = Path::new(target);
    let resolved = if candidate.is_absolute() {
        normalize_lexical(candidate)
    } else {
        let base = current
            .map(Path::new)
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        normalize_lexical(&base.join(candidate))
    };
    resolved
        .is_dir()
        .then(|| resolved.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ansi_and_control_sequences_are_stripped() {
        let raw = "\u{1b}[31mred\u{1b}[0m\r\n\u{1b}]0;title\u{07}plain\u{1b}[2K";
        assert_eq!(normalize_terminal_output(raw), "red\nplain");
        assert_eq!(strip_ansi_sequences("a\u{1b}[1;32mb\u{1b}[0mc"), "abc");
    }

    #[test]
    fn terminal_output_filter_is_case_insensitive() {
        let output = "Alpha line\nbeta result\nGAMMA";
        assert_eq!(filter_terminal_output(output, "beta"), "beta result");
        assert_eq!(filter_terminal_output(output, " "), output);
        assert_eq!(filter_terminal_output(output, "missing"), "无匹配输出");
    }

    #[test]
    fn resolve_cd_command_tracks_existing_directories_only() {
        let root = std::env::temp_dir().join(format!("arcpi-cd-track-{}", std::process::id()));
        let sub = root.join("sub");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&sub).expect("create dirs");
        let root_str = root.to_string_lossy().into_owned();

        let down = resolve_cd_command(Some(&root_str), "cd sub").expect("cd sub");
        assert!(Path::new(&down).is_dir());
        assert!(down.to_lowercase().ends_with("sub"));
        let up = resolve_cd_command(Some(&down), "cd ..").expect("cd ..");
        assert!(up
            .trim_end_matches(['\\', '/'])
            .eq_ignore_ascii_case(root_str.trim_end_matches(['\\', '/'])));
        assert!(resolve_cd_command(Some(&root_str), "cd missing-dir").is_none());
        assert!(resolve_cd_command(Some(&root_str), "echo cd sub").is_none());
        assert!(resolve_cd_command(Some(&root_str), "cd sub && del x").is_none());
        assert!(resolve_cd_command(Some(&root_str), "cd").is_none());

        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod tail_window_tests {
    use super::terminal_display_window;

    #[test]
    fn display_window_keeps_tail_and_reports_hidden_lines() {
        let output = "l1\nl2\nl3\nl4\nl5";
        let (shown, hidden) = terminal_display_window(output, 2);
        assert_eq!(shown, "l4\nl5");
        assert_eq!(hidden, 3);
        let (shown_all, hidden_none) = terminal_display_window(output, 10);
        assert_eq!(shown_all, output);
        assert_eq!(hidden_none, 0);
    }
}
