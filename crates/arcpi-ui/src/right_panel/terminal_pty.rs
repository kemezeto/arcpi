//! 交互式 ConPTY 终端画布渲染、动态字体度量、划词选择、搜索高亮、链接识别、鼠标透传与键位编码。

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use arcpi_contract::{TerminalColor, TerminalHistoryText, TerminalScreenSnapshot, TerminalShell};
use gpui::{
    canvas, div, prelude::*, px, rgb, AnyElement, Context, MouseButton, Rgba, SharedString, Window,
};

use crate::fm_files::TerminalSearchMatch;
use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, FS_11, R_FULL, S_6, S_8};

pub(crate) const CELL_W: f32 = 7.8;
pub(crate) const CELL_H: f32 = 19.0;
pub(crate) const PAD_X: f32 = 8.0;
pub(crate) const PAD_Y: f32 = 6.0;
pub(crate) const TERMINAL_FONT_SIZE_DEFAULT: f32 = 13.0;
pub(crate) const TERMINAL_FONT_SIZE_MIN: f32 = 10.0;
pub(crate) const TERMINAL_FONT_SIZE_MAX: f32 = 22.0;

/// 钳制终端字号；非法值回退默认 13px。
pub(crate) fn clamp_terminal_font_size(size: f32) -> f32 {
    if size.is_finite() {
        size.clamp(TERMINAL_FONT_SIZE_MIN, TERMINAL_FONT_SIZE_MAX)
    } else {
        TERMINAL_FONT_SIZE_DEFAULT
    }
}

/// 规范化终端 Shell 设置值（非法值回退 PowerShell）。
pub(crate) fn normalize_terminal_shell_setting(raw: &str) -> String {
    TerminalShell::parse(raw).as_setting()
}

/// 终端 Shell 展示标签。
pub(crate) fn terminal_shell_label(raw: &str) -> String {
    match TerminalShell::parse(raw) {
        TerminalShell::Cmd => "cmd".to_owned(),
        TerminalShell::PowerShell => "PowerShell".to_owned(),
        TerminalShell::Pwsh => "pwsh 7".to_owned(),
        TerminalShell::Wsl(distro) => format!("WSL · {distro}"),
        TerminalShell::GitBash => "Git Bash".to_owned(),
        TerminalShell::Msys2Bash => "MSYS2 Bash".to_owned(),
        TerminalShell::Nu => "Nushell".to_owned(),
        TerminalShell::Unix(name) => format!("{name} (Unix)"),
    }
}

fn find_program_in_path(names: &[&str]) -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn standard_git_bash() -> bool {
    let mut candidates = Vec::new();
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        candidates.push(std::path::Path::new(&pf).join("Git/bin/bash.exe"));
        candidates.push(std::path::Path::new(&pf).join("Git/usr/bin/bash.exe"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(std::path::Path::new(&local).join("Programs/Git/bin/bash.exe"));
    }
    candidates.iter().any(|path| path.is_file()) || find_program_in_path(&["bash.exe"]).is_some()
}

fn standard_msys2_bash() -> bool {
    let mut roots = Vec::new();
    if let Some(system_drive) = std::env::var_os("SystemDrive") {
        roots.push(std::path::Path::new(&system_drive).join("msys64"));
    }
    roots.push(std::path::PathBuf::from("C:/msys64"));
    roots
        .iter()
        .any(|root| root.join("usr/bin/bash.exe").is_file())
}

/// 探测本机可选 Shell（Git Bash / MSYS2 / Nushell / Unix 常见 shell），供终端 Shell 菜单动态列出。
pub(crate) fn detected_extra_shells() -> Vec<(String, String)> {
    let mut out = Vec::new();
    if standard_git_bash() {
        out.push(("git-bash".to_owned(), "Git Bash".to_owned()));
    }
    if standard_msys2_bash() {
        out.push(("msys2-bash".to_owned(), "MSYS2 Bash".to_owned()));
    }
    if find_program_in_path(&["nu.exe", "nu"]).is_some() {
        out.push(("nu".to_owned(), "Nushell".to_owned()));
    }
    #[cfg(not(windows))]
    {
        for (name, label) in [
            ("zsh", "zsh"),
            ("bash", "bash"),
            ("fish", "fish"),
            ("nu", "nu"),
            ("pwsh", "pwsh"),
        ] {
            if std::path::Path::new(&format!("/etc/shells")).is_file()
                && (find_program_in_path(&[name]).is_some()
                    || std::fs::read_to_string("/etc/shells")
                        .map(|s| {
                            s.lines()
                                .any(|line| line.trim().ends_with(&format!("/{name}")))
                        })
                        .unwrap_or(false))
            {
                out.push((format!("unix:{name}"), format!("{label} (Unix)")));
            }
        }
    }
    out
}

/// 按字号的估算单元格高度（与实测字宽配合使用）。
pub(crate) fn terminal_cell_height(font_size: f32) -> f32 {
    (clamp_terminal_font_size(font_size) * 1.46).max(12.0)
}

/// 实测当前等宽字体在指定字号下的真实单元像素宽高 `(cell_w, cell_h)`。
pub(crate) fn measure_terminal_cell_size(window: &Window, font_size: f32) -> (f32, f32) {
    let font_size = clamp_terminal_font_size(font_size);
    let lines = arcpi_kit::input::shape_mono_text(window, "M", font_size, None);
    let measured_w = lines
        .first()
        .map(|l| f32::from(l.width()))
        .filter(|w| w.is_finite() && *w > 0.0)
        .unwrap_or(font_size * 0.6);
    (measured_w.clamp(5.0, 20.0), terminal_cell_height(font_size))
}

/// 根据给定单元像素宽高计算 PTY 行列数。
pub(crate) fn compute_terminal_grid_size_with_cell(
    width_px: f32,
    height_px: f32,
    cell_w: f32,
    cell_h: f32,
) -> (u16, u16) {
    let cw = cell_w.max(1.0);
    let ch = cell_h.max(1.0);
    let cols = ((width_px - PAD_X * 2.0) / cw).floor().clamp(20.0, 300.0) as u16;
    let rows = ((height_px - PAD_Y * 2.0) / ch).floor().clamp(4.0, 120.0) as u16;
    (cols, rows)
}

/// 根据终端画布像素尺寸计算 PTY 行列数（使用默认估算字宽）。
pub(crate) fn compute_terminal_grid_size(width_px: f32, height_px: f32) -> (u16, u16) {
    compute_terminal_grid_size_with_cell(width_px, height_px, CELL_W, CELL_H)
}

/// 将窗口像素坐标映射为终端网格 `(row, col)`（0-indexed）。
pub(crate) fn pixel_to_cell(
    pos: (f32, f32),
    origin: (f32, f32),
    cell: (f32, f32),
    grid: (usize, usize),
) -> (usize, usize) {
    let cw = cell.0.max(1.0);
    let ch = cell.1.max(1.0);
    let max_col = grid.0.saturating_sub(1);
    let max_row = grid.1.saturating_sub(1);
    let col = ((pos.0 - origin.0 - PAD_X) / cw).floor().max(0.0) as usize;
    let row = ((pos.1 - origin.1 - PAD_Y) / ch).floor().max(0.0) as usize;
    (row.min(max_row), col.min(max_col))
}

/// 规范化选区为有序 `(start, end)`。
pub(crate) fn normalize_selection(
    sel: ((usize, usize), (usize, usize)),
) -> ((usize, usize), (usize, usize)) {
    let (a, b) = sel;
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}

pub(crate) fn char_display_width(ch: char) -> usize {
    arcpi_pty::width::char_width(ch).max(usize::from(!ch.is_control()))
}

fn display_col_to_byte_idx(text: &str, target_col: usize) -> usize {
    let mut col = 0usize;
    for (idx, ch) in text.char_indices() {
        if col >= target_col {
            return idx;
        }
        col += char_display_width(ch);
    }
    text.len()
}

fn row_plain_text(snap: &TerminalScreenSnapshot, row: usize) -> String {
    let Some(line) = snap.lines.get(row) else {
        return String::new();
    };
    let mut out = String::new();
    for run in &line.runs {
        out.push_str(&run.text);
    }
    out
}

/// 从终端快照中提取选区纯文本（自动跳过行尾空白）。
pub(crate) fn extract_selected_text(
    snap: &TerminalScreenSnapshot,
    sel: ((usize, usize), (usize, usize)),
) -> String {
    let (start, end) = normalize_selection(sel);
    if start == end || snap.lines.is_empty() {
        return String::new();
    }
    let last_row = end.0.min(snap.lines.len().saturating_sub(1));
    let mut out = String::new();
    for row in start.0..=last_row {
        if row > start.0 {
            out.push('\n');
        }
        let line = row_plain_text(snap, row);
        let b_start = if row == start.0 {
            display_col_to_byte_idx(&line, start.1)
        } else {
            0
        };
        let b_end = if row == end.0 {
            display_col_to_byte_idx(&line, end.1)
        } else {
            line.len()
        };
        if b_start < b_end && b_end <= line.len() {
            let slice = &line[b_start..b_end];
            if row < last_row {
                out.push_str(slice.trim_end());
            } else {
                out.push_str(slice);
            }
        }
    }
    out
}

/// 双击选词：计算指定显示列所在单词的 `(start_col, end_col)`（左闭右开）。
pub(crate) fn word_bounds_at(line_text: &str, col: usize) -> (usize, usize) {
    let is_word_char = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '\\');
    let mut spans: Vec<(usize, usize, bool)> = Vec::new();
    let mut cur_col = 0usize;
    for ch in line_text.chars() {
        let w = char_display_width(ch);
        spans.push((cur_col, cur_col + w, is_word_char(ch)));
        cur_col += w;
    }
    if spans.is_empty() {
        return (0, 0);
    }
    let target_idx = spans
        .iter()
        .position(|(s, e, _)| col >= *s && col < *e)
        .unwrap_or_else(|| spans.len().saturating_sub(1));
    let want_word = spans[target_idx].2;
    let mut left = target_idx;
    while left > 0 && spans[left - 1].2 == want_word {
        left -= 1;
    }
    let mut right = target_idx;
    while right + 1 < spans.len() && spans[right + 1].2 == want_word {
        right += 1;
    }
    (spans[left].0, spans[right].1)
}

/// 终端可点击链接（URL 或本地路径 + 可选行号）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TerminalLink {
    Url(String),
    FilePath { path: String, line: Option<usize> },
}

fn looks_like_file_path(token: &str) -> bool {
    if token.len() < 3 {
        return false;
    }
    let bytes = token.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return true;
    }
    if token.starts_with(r"\\") || token.starts_with("./") || token.starts_with("../") {
        return true;
    }
    if token.contains('/') || token.contains('\\') {
        return true;
    }
    const EXTS: &[&str] = &[
        ".rs", ".ts", ".tsx", ".js", ".jsx", ".py", ".md", ".toml", ".json", ".kt", ".kts",
        ".html", ".css", ".ps1", ".sh", ".yml", ".yaml", ".txt",
    ];
    EXTS.iter()
        .any(|ext| token.to_ascii_lowercase().ends_with(ext))
}

fn split_path_and_line(raw: &str) -> (String, Option<usize>) {
    // 跳过 Windows 盘符 `C:` 的冒号，只从索引 2 之后匹配 `:line[:col]`。
    let search_start = if raw.len() >= 2 && raw.as_bytes()[1] == b':' {
        2
    } else {
        0
    };
    let tail = &raw[search_start..];
    if let Some((path_tail, rest)) = tail.split_once(':') {
        let line_str = rest.split(':').next().unwrap_or("");
        if let Ok(line) = line_str.parse::<usize>() {
            return (format!("{}{}", &raw[..search_start], path_tail), Some(line));
        }
    }
    (raw.to_owned(), None)
}

/// 在终端快照的指定行列查找 OSC 8 超链接地址。
pub(crate) fn find_osc8_link_at_col(
    snap: &TerminalScreenSnapshot,
    row: usize,
    col: usize,
) -> Option<String> {
    let line = snap.lines.get(row)?;
    let mut cur_col = 0usize;
    for run in &line.runs {
        let width: usize = run.text.chars().map(char_display_width).sum();
        if run.style.link != 0 && col >= cur_col && col < cur_col + width {
            return snap
                .links
                .iter()
                .find(|link| link.id == run.style.link)
                .map(|link| link.url.clone());
        }
        cur_col += width;
    }
    None
}

/// 在终端快照中查找指定列命中的 OSC 8 超链接及其列范围。
pub(crate) fn find_osc8_link_span(
    snap: &TerminalScreenSnapshot,
    row: usize,
    col: usize,
) -> Option<(usize, usize, String)> {
    let line = snap.lines.get(row)?;
    let mut cur_col = 0usize;
    let mut link_id = None;
    let mut start_col = 0usize;
    for run in &line.runs {
        let width: usize = run.text.chars().map(char_display_width).sum();
        if run.style.link != 0 {
            if link_id == Some(run.style.link) && col >= cur_col && col < cur_col + width {
                // 继续扫描到同一链接结束，得到完整选区范围。
                let mut end_col = cur_col + width;
                for later in line
                    .runs
                    .iter()
                    .skip_while(|r| !std::ptr::eq(*r, run))
                    .skip(1)
                {
                    if later.style.link != run.style.link {
                        break;
                    }
                    end_col += later.text.chars().map(char_display_width).sum::<usize>();
                }
                let url = snap
                    .links
                    .iter()
                    .find(|link| link.id == run.style.link)
                    .map(|link| link.url.clone())?;
                return Some((start_col, end_col, url));
            }
            if link_id != Some(run.style.link) {
                link_id = Some(run.style.link);
                start_col = cur_col;
            }
        } else {
            link_id = None;
        }
        cur_col += width;
    }
    None
}

/// 在单行文本中查找指定显示列命中的 URL 或文件路径。
pub(crate) fn find_link_at_col(line_text: &str, col: usize) -> Option<TerminalLink> {
    let mut cur_col = 0usize;
    let mut token_start_col = 0usize;
    let mut token_start_byte = 0usize;
    let mut in_token = false;

    let check_token = |raw: &str, s_col: usize, e_col: usize| -> Option<TerminalLink> {
        if col < s_col || col >= e_col {
            return None;
        }
        let trimmed = raw
            .trim_start_matches(['(', '[', '"', '\'', '<', '`'])
            .trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '"', '\'', '>', '`']);
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            return Some(TerminalLink::Url(trimmed.to_owned()));
        }
        let (path, line) = split_path_and_line(trimmed);
        if looks_like_file_path(&path) {
            return Some(TerminalLink::FilePath { path, line });
        }
        None
    };

    for (byte_idx, ch) in line_text.char_indices() {
        let w = char_display_width(ch);
        if ch.is_whitespace() {
            if in_token {
                if let Some(link) = check_token(
                    &line_text[token_start_byte..byte_idx],
                    token_start_col,
                    cur_col,
                ) {
                    return Some(link);
                }
                in_token = false;
            }
        } else if !in_token {
            in_token = true;
            token_start_col = cur_col;
            token_start_byte = byte_idx;
        }
        cur_col += w;
    }
    if in_token {
        return check_token(&line_text[token_start_byte..], token_start_col, cur_col);
    }
    None
}

/// 返回指定显示列命中链接的 `(start_col, end_col, link)`，供悬停高亮与提示使用。
pub(crate) fn find_link_span_at_col(
    line_text: &str,
    col: usize,
) -> Option<(usize, usize, TerminalLink)> {
    let mut cur_col = 0usize;
    let mut token_start_col = 0usize;
    let mut token_start_byte = 0usize;
    let mut in_token = false;
    let check = |raw: &str, s_col: usize, e_col: usize| -> Option<(usize, usize, TerminalLink)> {
        if col < s_col || col >= e_col {
            return None;
        }
        let trimmed = raw
            .trim_start_matches(['(', '[', '"', '\'', '<', '`'])
            .trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '"', '\'', '>', '`']);
        let link = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            Some(TerminalLink::Url(trimmed.to_owned()))
        } else {
            let (path, line) = split_path_and_line(trimmed);
            looks_like_file_path(&path).then_some(TerminalLink::FilePath { path, line })
        }?;
        Some((s_col, e_col, link))
    };
    for (byte_idx, ch) in line_text.char_indices() {
        let w = char_display_width(ch);
        if ch.is_whitespace() {
            if in_token {
                if let Some(found) = check(
                    &line_text[token_start_byte..byte_idx],
                    token_start_col,
                    cur_col,
                ) {
                    return Some(found);
                }
                in_token = false;
            }
        } else if !in_token {
            in_token = true;
            token_start_col = cur_col;
            token_start_byte = byte_idx;
        }
        cur_col += w;
    }
    if in_token {
        return check(&line_text[token_start_byte..], token_start_col, cur_col);
    }
    None
}

/// 终端链接展示标签（悬停提示用）。
pub(crate) fn link_hover_label(link: &TerminalLink) -> String {
    match link {
        TerminalLink::Url(url) => url.clone(),
        TerminalLink::FilePath { path, line } => match line {
            Some(line) => format!("{path}:{line}"),
            None => path.clone(),
        },
    }
}

/// 编码 SGR 1006 鼠标事件（`button`: 0 左键 / 2 右键 / 64 滚轮上 / 65 滚轮下）。
pub(crate) fn encode_sgr_mouse(button: u8, col: usize, row: usize, pressed: bool) -> Vec<u8> {
    let suffix = if pressed { 'M' } else { 'm' };
    format!("\x1b[<{};{};{}{}", button, col + 1, row + 1, suffix).into_bytes()
}

fn word_boundary_ok(text: &str, start: usize, end: usize) -> bool {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let before = text[..start].chars().next_back();
    let after = text[end..].chars().next();
    !before.is_some_and(is_word) && !after.is_some_and(is_word)
}

thread_local! {
    static SEARCH_REGEX_CACHE: std::cell::RefCell<Option<(String, bool, Option<regex::Regex>)>> =
        const { std::cell::RefCell::new(None) };
}

fn with_cached_search_regex<R>(
    query: &str,
    case_sensitive: bool,
    f: impl FnOnce(Option<&regex::Regex>) -> R,
) -> R {
    SEARCH_REGEX_CACHE.with(|cell| {
        let mut slot = cell.borrow_mut();
        let hit = slot
            .as_ref()
            .is_some_and(|(q, cs, _)| q == query && *cs == case_sensitive);
        if !hit {
            let compiled = regex::RegexBuilder::new(query)
                .case_insensitive(!case_sensitive)
                .build()
                .ok();
            *slot = Some((query.to_owned(), case_sensitive, compiled));
        }
        let re = slot.as_ref().and_then(|(_, _, compiled)| compiled.as_ref());
        f(re)
    })
}

/// 当前查找是否处于无效正则状态。
pub(crate) fn search_regex_invalid(query: &str, case_sensitive: bool, regex: bool) -> bool {
    if !regex {
        return false;
    }
    let raw = query.trim();
    !raw.is_empty() && with_cached_search_regex(raw, case_sensitive, |re| re.is_none())
}

fn regex_line_ranges(
    re: &regex::Regex,
    line: &str,
    whole_word: bool,
    out: &mut Vec<(usize, usize)>,
) {
    out.clear();
    for found in re.find_iter(line) {
        if found.start() == found.end() {
            continue;
        }
        if !whole_word || word_boundary_ok(line, found.start(), found.end()) {
            out.push((found.start(), found.end()));
        }
    }
}

fn plain_line_ranges(
    line: &str,
    needle: &str,
    needle_lower: Option<&str>,
    whole_word: bool,
    out: &mut Vec<(usize, usize)>,
) {
    out.clear();
    if let Some(lower) = needle_lower {
        if line.is_ascii() && lower.is_ascii() {
            let hay = line.as_bytes();
            let nb = lower.as_bytes();
            if nb.is_empty() || nb.len() > hay.len() {
                return;
            }
            let mut offset = 0usize;
            while offset + nb.len() <= hay.len() {
                if hay[offset..offset + nb.len()].eq_ignore_ascii_case(nb) {
                    let start = offset;
                    let end = offset + nb.len();
                    if !whole_word || word_boundary_ok(line, start, end) {
                        out.push((start, end));
                    }
                    offset = end.max(offset + 1);
                } else {
                    offset += 1;
                }
            }
            return;
        }
        let hay = line.to_lowercase();
        let mut offset = 0usize;
        while let Some(pos) = hay[offset..].find(lower) {
            let start = offset + pos;
            let end = start + lower.len();
            let boundary_ok = !whole_word || word_boundary_ok(&hay, start, end);
            if boundary_ok && start <= line.len() && end <= line.len() {
                out.push((start, end));
            }
            offset = end.max(offset + 1);
            if offset >= hay.len() {
                break;
            }
        }
        return;
    }

    let mut offset = 0usize;
    while let Some(pos) = line[offset..].find(needle) {
        let start = offset + pos;
        let end = start + needle.len();
        if !whole_word || word_boundary_ok(line, start, end) {
            out.push((start, end));
        }
        offset = end.max(offset + 1);
        if offset >= line.len() {
            break;
        }
    }
}

/// 在屏幕快照中搜索所有命中 `(row_idx, byte_range)`，支持大小写敏感、全字与正则。
pub(crate) fn find_search_matches(
    snap: &TerminalScreenSnapshot,
    query: &str,
    case_sensitive: bool,
    whole_word: bool,
    regex: bool,
) -> Vec<(usize, Range<usize>)> {
    let raw = query.trim();
    if raw.is_empty() {
        return Vec::new();
    }
    let needle = if case_sensitive {
        raw.to_owned()
    } else {
        raw.to_lowercase()
    };
    let lower = (!case_sensitive).then_some(needle.as_str());
    let mut matches = Vec::new();
    let mut line = String::new();
    let mut ranges = Vec::new();
    if regex {
        with_cached_search_regex(raw, case_sensitive, |compiled| {
            let Some(re) = compiled else {
                return;
            };
            for (row_idx, row) in snap.lines.iter().enumerate() {
                line.clear();
                for run in &row.runs {
                    line.push_str(&run.text);
                }
                regex_line_ranges(re, &line, whole_word, &mut ranges);
                for &(start, end) in &ranges {
                    matches.push((row_idx, start..end));
                }
            }
        });
    } else {
        for (row_idx, row) in snap.lines.iter().enumerate() {
            line.clear();
            for run in &row.runs {
                line.push_str(&run.text);
            }
            plain_line_ranges(&line, &needle, lower, whole_word, &mut ranges);
            for &(start, end) in &ranges {
                matches.push((row_idx, start..end));
            }
        }
    }
    matches
}

/// 全量查找：回滚缓冲 + 当前屏幕，支持大小写敏感、全字与正则。
pub(crate) fn find_history_matches(
    history: &TerminalHistoryText,
    query: &str,
    case_sensitive: bool,
    whole_word: bool,
    regex: bool,
) -> Vec<TerminalSearchMatch> {
    let raw = query.trim();
    if raw.is_empty() {
        return Vec::new();
    }
    let needle = if case_sensitive {
        raw.to_owned()
    } else {
        raw.to_lowercase()
    };
    let lower = (!case_sensitive).then_some(needle.as_str());
    let mut matches = Vec::new();
    let mut ranges = Vec::new();
    if regex {
        with_cached_search_regex(raw, case_sensitive, |compiled| {
            let Some(re) = compiled else {
                return;
            };
            for (idx, line) in history.lines.iter().enumerate() {
                regex_line_ranges(re, &line.text, whole_word, &mut ranges);
                for &(start, end) in &ranges {
                    matches.push(TerminalSearchMatch {
                        line: history.start_line.saturating_add(idx as u64),
                        start,
                        end,
                    });
                }
            }
        });
    } else {
        for (idx, line) in history.lines.iter().enumerate() {
            plain_line_ranges(&line.text, &needle, lower, whole_word, &mut ranges);
            for &(start, end) in &ranges {
                matches.push(TerminalSearchMatch {
                    line: history.start_line.saturating_add(idx as u64),
                    start,
                    end,
                });
            }
        }
    }
    matches
}

/// 将 GPUI 按键事件委托给 `arcpi_pty::input::encode`（源自 Winc `winc-pty`），
/// 完整支持 `APP_CURSOR`（`\x1bOA`）、Kitty 键盘协议与 `modifyOtherKeys`。
pub(crate) fn encode_terminal_key(
    key: &str,
    key_char: Option<&str>,
    shift: bool,
    ctrl: bool,
    alt: bool,
    modes_bits: u32,
    keyboard_flags: u8,
) -> Option<Vec<u8>> {
    use arcpi_pty::input::{encode, Key, Mods};
    use arcpi_pty::protocol::Modes;

    let mods = Mods { shift, alt, ctrl };
    let mapped = match key {
        "enter" => Key::Enter,
        "backspace" => Key::Backspace,
        "tab" => Key::Tab,
        "escape" => Key::Escape,
        "up" => Key::Up,
        "down" => Key::Down,
        "right" => Key::Right,
        "left" => Key::Left,
        "home" => Key::Home,
        "end" => Key::End,
        "insert" => Key::Insert,
        "delete" => Key::Delete,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "f1" => Key::F(1),
        "f2" => Key::F(2),
        "f3" => Key::F(3),
        "f4" => Key::F(4),
        "f5" => Key::F(5),
        "f6" => Key::F(6),
        "f7" => Key::F(7),
        "f8" => Key::F(8),
        "f9" => Key::F(9),
        "f10" => Key::F(10),
        "f11" => Key::F(11),
        "f12" => Key::F(12),
        _ if ctrl || alt => {
            let ch = if key == "space" {
                ' '
            } else {
                let mut chars = key_char.filter(|s| !s.is_empty()).unwrap_or(key).chars();
                let first = chars.next()?;
                if chars.next().is_some() {
                    return None;
                }
                first
            };
            Key::Char(ch)
        }
        _ => return None,
    };

    let mut out = Vec::new();
    encode(mapped, mods, Modes(modes_bits), keyboard_flags, &mut out).then_some(out)
}

/// 将终端颜色契约映射为 GPUI `Rgba`。
pub(crate) fn resolve_terminal_color(
    color: TerminalColor,
    is_fg: bool,
    palette: &FmPalette,
) -> Rgba {
    match color {
        TerminalColor::Default => {
            if is_fg {
                palette.text()
            } else {
                palette.surface()
            }
        }
        TerminalColor::Rgb(r, g, b) => {
            let hex = ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
            rgb(hex)
        }
        TerminalColor::Indexed(idx) => {
            const ANSI16_DARK: [u32; 16] = [
                0x282a36, 0xff5555, 0x50fa7b, 0xf1fa8c, 0x6272a4, 0xff79c6, 0x8be9fd, 0xd8dee9,
                0x6272a4, 0xff6e6e, 0x69ff94, 0xffffa5, 0xd6acff, 0xff92df, 0xa4ffff, 0xffffff,
            ];
            const ANSI16_LIGHT: [u32; 16] = [
                0x1f2328, 0xcf222e, 0x116329, 0x9a6700, 0x0969da, 0x8250df, 0x1b7c83, 0x57606a,
                0x6e7781, 0xa40e26, 0x1a7f37, 0xbf8700, 0x218bff, 0xa475f9, 0x3192aa, 0x24292f,
            ];
            if idx < 16 {
                let table = if palette.is_dark {
                    ANSI16_DARK
                } else {
                    ANSI16_LIGHT
                };
                return rgb(table[idx as usize]);
            }
            if idx < 232 {
                let v = idx - 16;
                let r = v / 36;
                let g = (v % 36) / 6;
                let b = v % 6;
                let to_u8 = |c: u8| if c == 0 { 0 } else { 55 + c * 40 };
                let hex = ((to_u8(r) as u32) << 16) | ((to_u8(g) as u32) << 8) | (to_u8(b) as u32);
                return rgb(hex);
            }
            let gray = 8 + (idx - 232) * 10;
            let hex = ((gray as u32) << 16) | ((gray as u32) << 8) | (gray as u32);
            rgb(hex)
        }
    }
}

/// 将屏幕快照提取为纯文本（供复制与搜索使用）。
pub(crate) fn snapshot_plain_text(snap: &TerminalScreenSnapshot) -> String {
    let mut out = String::new();
    for (idx, row) in snap.lines.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        for run in &row.runs {
            out.push_str(&run.text);
        }
    }
    out
}

/// `render_pty_terminal_canvas` 打包参数（避免触发 `clippy::too_many_arguments`）。
pub(crate) struct PtyCanvasProps<'a> {
    pub tab_id: u64,
    pub snap: &'a TerminalScreenSnapshot,
    pub focused: bool,
    pub selection: Option<((usize, usize), (usize, usize))>,
    pub search_query: &'a str,
    pub search_case_sensitive: bool,
    pub search_whole_word: bool,
    pub search_regex: bool,
    pub search_active: Option<usize>,
    pub ime_preedit: &'a str,
    pub font_size: f32,
    pub cursor_blink_on: bool,
    pub folded_blocks: &'a std::collections::HashSet<u32>,
    pub images: &'a super::terminal_images::TerminalImages,
    pub viewport_probe: Rc<Cell<(f32, f32)>>,
    pub origin_probe: Rc<Cell<(f32, f32)>>,
    pub cell_probe: Rc<Cell<(f32, f32)>>,
    pub row_cache: Rc<std::cell::RefCell<super::terminal_canvas::TerminalRowCache>>,
    pub palette: &'a FmPalette,
    pub ligatures: bool,
    pub hover_link: Option<&'a crate::fm_files::TerminalLinkHover>,
}

/// 渲染交互式 ConPTY 终端画布（动态字宽、选区复制、搜索高亮、链接点击、光标形状、IME 浮层、鼠标透传与回滚条）。
pub(crate) fn render_pty_terminal_canvas(
    props: PtyCanvasProps<'_>,
    window: &Window,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    use arcpi_pty::protocol::Modes;

    let tab_id = props.tab_id;
    let snap = props.snap;
    let focused = props.focused;
    let palette = props.palette;
    let font_size = props.font_size;
    let ligatures = props.ligatures;
    let hover_link = props.hover_link.cloned();
    let hover_for_paint = hover_link.clone();
    let (cell_w, cell_h) = measure_terminal_cell_size(window, font_size);
    props.cell_probe.set((cell_w, cell_h));

    let snap_owned = snap.clone();
    let selection = props.selection;
    let search_query = props.search_query.to_owned();
    let search_case_sensitive = props.search_case_sensitive;
    let search_whole_word = props.search_whole_word;
    let search_regex = props.search_regex;
    let search_active = props.search_active;
    let ime_preedit = props.ime_preedit.to_owned();
    let row_cache = props.row_cache.clone();
    let palette_copy = *palette;
    let focused_copy = focused;
    let cursor_blink_on = props.cursor_blink_on;
    let folded_owned = props.folded_blocks.clone();
    let images_owned = props.images.clone();

    let scroll_offset = snap.scroll_offset;
    let scrollback_len = snap.scrollback_len;
    let modes_bits = snap.modes_bits;
    let alt_screen = snap.alt_screen;
    let mouse_sgr = (modes_bits & Modes::MOUSE_SGR) != 0
        && (modes_bits & (Modes::MOUSE_PRESS | Modes::MOUSE_DRAG | Modes::MOUSE_MOTION)) != 0;

    let origin_for_paint = props.origin_probe.clone();
    let viewport_for_paint = props.viewport_probe.clone();
    let origin_for_down = props.origin_probe.clone();
    let origin_for_move = props.origin_probe.clone();
    let viewport_for_move = props.viewport_probe.clone();
    let origin_for_up = props.origin_probe.clone();
    let origin_for_scroll = props.origin_probe.clone();
    let viewport_for_bar = props.viewport_probe.clone();
    let origin_for_bar = props.origin_probe.clone();
    let rows_count = snap.rows.max(1) as usize;
    let cols_count = snap.cols.max(1) as usize;

    let scrollbar_el = (scrollback_len > 0).then(|| {
        let total = (scrollback_len + rows_count) as f32;
        let thumb_ratio = (rows_count as f32 / total).clamp(0.08, 1.0);
        let top_ratio = ((scrollback_len.saturating_sub(scroll_offset)) as f32 / total)
            .clamp(0.0, 1.0 - thumb_ratio);
        div()
            .id(SharedString::from(format!("rp-pty-scrollbar-{tab_id}")))
            .absolute()
            .top(px(2.0))
            .right(px(2.0))
            .bottom(px(2.0))
            .w(px(6.0))
            .rounded(px(R_FULL))
            .bg(palette.wash())
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let h = viewport_for_bar.get().1.max(1.0);
                    let oy = origin_for_bar.get().1;
                    let rel = ((f32::from(ev.position.y) - oy) / h).clamp(0.0, 1.0);
                    let target_offset = ((1.0 - rel) * scrollback_len as f32).round() as usize;
                    this.set_right_terminal_scroll_offset(tab_id, target_offset, cx);
                }),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(gpui::relative(top_ratio))
                    .h(gpui::relative(thumb_ratio))
                    .rounded(px(R_FULL))
                    .bg(palette.line_strong()),
            )
    });

    div()
        .id(SharedString::from(format!("rp-pty-canvas-{tab_id}")))
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_hidden()
        .bg(super::terminal_canvas::terminal_bg(palette))
        .border_1()
        .border_color(if focused {
            palette.signal_line()
        } else {
            palette.clear().into()
        })
        .cursor_text()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.fm.right_terminal_focused = true;
                this.reset_terminal_blink();
                this.fm.chat_reply_focused = false;
                this.fm.new_chat.focused = false;
                this.fm.search_focused = false;
                this.fm.settings.search_focused = false;
                this.fm.new_chat.project_search_focused = false;
                this.fm.overlay = None;
                this.text_menu = None;
                let (ox, oy) = origin_for_down.get();
                let (display_row, col) = pixel_to_cell(
                    (f32::from(ev.position.x), f32::from(ev.position.y)),
                    (ox, oy),
                    (cell_w, cell_h),
                    (cols_count, rows_count),
                );
                let view = this
                    .fm
                    .right_panel
                    .tabs
                    .iter()
                    .find(|t| t.id == tab_id)
                    .and_then(|tab| {
                        let snap = tab.term_snapshot.as_ref()?;
                        Some(super::terminal_canvas::build_terminal_view(
                            snap,
                            &tab.term_folded_blocks,
                        ))
                    });
                let Some(view) = view else {
                    return;
                };
                let rel_x = f32::from(ev.position.x) - ox;
                let band_click = rel_x <= 8.0;
                if let Some(view_row) = view.get(display_row).copied() {
                    let fold_target = match view_row {
                        super::terminal_canvas::TerminalViewRow::Fold { block_id, .. } => {
                            Some(block_id)
                        }
                        super::terminal_canvas::TerminalViewRow::Line { abs_line, .. }
                            if band_click =>
                        {
                            this.fm
                                .right_panel
                                .tabs
                                .iter()
                                .find(|t| t.id == tab_id)
                                .and_then(|tab| {
                                    let snap = tab.term_snapshot.as_ref()?;
                                    let block = snap.blocks.iter().find(|block| {
                                        block.prompt <= abs_line
                                            && block.end.is_none_or(|end| abs_line <= end)
                                            && block.output.is_some()
                                    })?;
                                    (tab.term_folded_blocks.contains(&block.id)
                                        || super::terminal_canvas::block_fold_range(block)
                                            .is_some())
                                    .then_some(block.id)
                                })
                        }
                        _ => None,
                    };
                    if let Some(block_id) = fold_target {
                        if let Some(tab) =
                            this.fm.right_panel.tabs.iter_mut().find(|t| t.id == tab_id)
                        {
                            if !tab.term_folded_blocks.remove(&block_id) {
                                tab.term_folded_blocks.insert(block_id);
                            }
                        }
                        cx.notify();
                        return;
                    }
                    if band_click {
                        return;
                    }
                }
                let row = match view.get(display_row) {
                    Some(super::terminal_canvas::TerminalViewRow::Line {
                        snapshot_row, ..
                    }) => *snapshot_row,
                    _ => return,
                };
                if ev.modifiers.control {
                    let clicked_link = this
                        .fm
                        .right_panel
                        .tabs
                        .iter()
                        .find(|t| t.id == tab_id)
                        .and_then(|t| t.term_snapshot.as_ref())
                        .and_then(|s| {
                            find_osc8_link_at_col(s, row, col)
                                .map(TerminalLink::Url)
                                .or_else(|| find_link_at_col(&row_plain_text(s, row), col))
                        });
                    if let Some(link) = clicked_link {
                        this.open_terminal_link(tab_id, link, cx);
                        return;
                    }
                }
                if mouse_sgr && !ev.modifiers.shift {
                    this.ensure_right_terminal_started(tab_id, cx);
                    let bytes = encode_sgr_mouse(0, col, row, true);
                    this.send_right_terminal_bytes(&bytes, cx);
                    return;
                }
                if ev.modifiers.alt && !ev.modifiers.control {
                    let bytes = this
                        .fm
                        .right_panel
                        .tabs
                        .iter()
                        .find(|t| t.id == tab_id)
                        .and_then(|tab| tab.term_snapshot.as_ref())
                        .and_then(|snap| {
                            if snap.alt_screen || snap.cursor_row as usize != row {
                                return None;
                            }
                            let at_prompt = snap
                                .blocks
                                .last()
                                .is_some_and(|block| block.output.is_none());
                            if !at_prompt {
                                return None;
                            }
                            let text = row_plain_text(snap, row);
                            let (key, count) = arcpi_pty::input::cursor_steps(
                                &text,
                                snap.cursor_col as usize,
                                col,
                            );
                            if count == 0 {
                                return Some(Vec::new());
                            }
                            let key_name = match key {
                                arcpi_pty::input::Key::Left => "left",
                                _ => "right",
                            };
                            let encoded = encode_terminal_key(
                                key_name,
                                None,
                                false,
                                false,
                                false,
                                snap.modes_bits,
                                snap.keyboard_flags,
                            )?;
                            Some(encoded.repeat(count))
                        });
                    if let Some(bytes) = bytes {
                        this.reset_terminal_blink();
                        if !bytes.is_empty() {
                            this.send_right_terminal_bytes(&bytes, cx);
                        }
                        cx.notify();
                        return;
                    }
                }
                if let Some(tab) = this
                    .fm
                    .right_panel
                    .tabs
                    .iter_mut()
                    .find(|tab| tab.id == tab_id)
                {
                    tab.term_search_focused = false;
                    tab.list_focused = false;
                    tab.term_canvas_origin = (ox, oy);
                    tab.term_cell_size = (cell_w, cell_h);
                    if ev.modifiers.shift {
                        if let Some((start, _)) = tab.term_selection {
                            tab.term_selection = Some((start, (row, col)));
                        } else {
                            tab.term_selection = Some(((row, col), (row, col)));
                        }
                        tab.term_selecting = true;
                    } else if ev.click_count >= 3 {
                        tab.term_selection = Some(((row, 0), (row, cols_count)));
                        tab.term_selecting = false;
                    } else if ev.click_count >= 2 {
                        if let Some(s) = tab.term_snapshot.as_ref() {
                            let (wc_start, wc_end) = word_bounds_at(&row_plain_text(s, row), col);
                            tab.term_selection = Some(((row, wc_start), (row, wc_end)));
                        }
                        tab.term_selecting = false;
                    } else {
                        tab.term_selection = Some(((row, col), (row, col)));
                        tab.term_selecting = true;
                    }
                }
                this.ensure_right_terminal_started(tab_id, cx);
                cx.notify();
            }),
        )
        .on_mouse_move(cx.listener(move |this, ev: &gpui::MouseMoveEvent, _, cx| {
            let selecting = this
                .fm
                .right_panel
                .tabs
                .iter()
                .find(|tab| tab.id == tab_id)
                .is_some_and(|tab| tab.term_selecting);
            let (ox, oy) = origin_for_move.get();
            if selecting {
                let (display_row, col) = pixel_to_cell(
                    (f32::from(ev.position.x), f32::from(ev.position.y)),
                    (ox, oy),
                    (cell_w, cell_h),
                    (cols_count, rows_count),
                );
                let row = this
                    .fm
                    .right_panel
                    .tabs
                    .iter()
                    .find(|t| t.id == tab_id)
                    .and_then(|tab| {
                        let snap = tab.term_snapshot.as_ref()?;
                        let view = super::terminal_canvas::build_terminal_view(
                            snap,
                            &tab.term_folded_blocks,
                        );
                        super::terminal_canvas::view_snapshot_row(&view, display_row)
                    });
                let (vp_w, vp_h) = viewport_for_move.get();
                let rel_x = f32::from(ev.position.x) - ox;
                let rel_y = f32::from(ev.position.y) - oy;
                let outside = if rel_y < 0.0 {
                    Some(1isize)
                } else if rel_y > vp_h.max(1.0) {
                    Some(-1isize)
                } else if rel_x < 0.0 {
                    Some(1isize)
                } else if rel_x > vp_w.max(1.0) {
                    Some(-1isize)
                } else {
                    None
                };
                this.term_drag_autoscroll = outside.map(|dir| (tab_id, dir));
                let Some(row) = row else {
                    return;
                };
                if let Some(tab) = this
                    .fm
                    .right_panel
                    .tabs
                    .iter_mut()
                    .find(|tab| tab.id == tab_id)
                {
                    if let Some((start, _)) = tab.term_selection {
                        tab.term_selection = Some((start, (row, col)));
                        cx.notify();
                    }
                }
                return;
            }
            this.term_drag_autoscroll = None;
            let (display_row, col) = pixel_to_cell(
                (f32::from(ev.position.x), f32::from(ev.position.y)),
                (ox, oy),
                (cell_w, cell_h),
                (cols_count, rows_count),
            );
            let hover = this
                .fm
                .right_panel
                .tabs
                .iter()
                .find(|t| t.id == tab_id)
                .and_then(|tab| {
                    let snap = tab.term_snapshot.as_ref()?;
                    let view =
                        super::terminal_canvas::build_terminal_view(snap, &tab.term_folded_blocks);
                    let super::terminal_canvas::TerminalViewRow::Line { snapshot_row, .. } =
                        view.get(display_row).copied()?
                    else {
                        return None;
                    };
                    let line_text = row_plain_text(snap, snapshot_row);
                    let span = find_osc8_link_span(snap, snapshot_row, col).or_else(|| {
                        find_link_span_at_col(&line_text, col)
                            .map(|(start, end, link)| (start, end, link_hover_label(&link)))
                    })?;
                    Some(crate::fm_files::TerminalLinkHover {
                        display_row,
                        start_col: span.0,
                        end_col: span.1,
                        label: span.2,
                        x: f32::from(ev.position.x) - ox,
                        y: f32::from(ev.position.y) - oy,
                    })
                });
            let changed = this
                .fm
                .right_panel
                .tabs
                .iter()
                .find(|t| t.id == tab_id)
                .is_some_and(|tab| tab.term_hover_link != hover);
            if changed {
                if let Some(tab) = this.fm.right_panel.tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.term_hover_link = hover;
                }
                cx.notify();
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |this, ev: &gpui::MouseUpEvent, _, cx| {
                this.term_drag_autoscroll = None;
                let (ox, oy) = origin_for_up.get();
                let (display_row, col) = pixel_to_cell(
                    (f32::from(ev.position.x), f32::from(ev.position.y)),
                    (ox, oy),
                    (cell_w, cell_h),
                    (cols_count, rows_count),
                );
                let row = this
                    .fm
                    .right_panel
                    .tabs
                    .iter()
                    .find(|t| t.id == tab_id)
                    .and_then(|tab| {
                        let snap = tab.term_snapshot.as_ref()?;
                        let view = super::terminal_canvas::build_terminal_view(
                            snap,
                            &tab.term_folded_blocks,
                        );
                        super::terminal_canvas::view_snapshot_row(&view, display_row)
                    });
                let Some(row) = row else {
                    return;
                };
                if mouse_sgr && !ev.modifiers.shift {
                    let bytes = encode_sgr_mouse(0, col, row, false);
                    this.send_right_terminal_bytes(&bytes, cx);
                    return;
                }
                if let Some(tab) = this
                    .fm
                    .right_panel
                    .tabs
                    .iter_mut()
                    .find(|tab| tab.id == tab_id)
                {
                    if tab.term_selecting {
                        tab.term_selecting = false;
                        if let Some((start, _)) = tab.term_selection {
                            if start == (row, col) {
                                tab.term_selection = None;
                            } else {
                                tab.term_selection = Some((start, (row, col)));
                            }
                        }
                        cx.notify();
                    }
                }
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.fm.right_terminal_focused = true;
                if this.copy_right_terminal_selection(tab_id, cx) {
                    return;
                }
                this.paste_right_terminal_clipboard(tab_id, cx);
                cx.notify();
            }),
        )
        .on_scroll(cx.listener(move |this, ev: &gpui::ScrollEvent, _, cx| {
            cx.stop_propagation();
            let dy = f32::from(ev.delta.pixel_delta(px(cell_h)).y);
            let lines = (dy / cell_h).round() as isize;
            if lines == 0 {
                return;
            }
            if !ev.modifiers.shift && (mouse_sgr || alt_screen) {
                let (ox, oy) = origin_for_scroll.get();
                let (row, col) = pixel_to_cell(
                    (f32::from(ev.position.x), f32::from(ev.position.y)),
                    (ox, oy),
                    (cell_w, cell_h),
                    (cols_count, rows_count),
                );
                let count = lines.unsigned_abs().min(5);
                for _ in 0..count {
                    if mouse_sgr {
                        let btn = if lines > 0 { 64 } else { 65 };
                        let bytes = encode_sgr_mouse(btn, col, row, true);
                        this.send_right_terminal_bytes(&bytes, cx);
                    } else {
                        let seq: &[u8] = if lines > 0 { b"\x1b[A" } else { b"\x1b[B" };
                        this.send_right_terminal_bytes(seq, cx);
                    }
                }
                return;
            }
            this.scroll_right_terminal(tab_id, lines, cx);
        }))
        .child(
            canvas(
                move |bounds, _w, _cx| {
                    viewport_for_paint
                        .set((f32::from(bounds.size.width), f32::from(bounds.size.height)));
                    origin_for_paint.set((f32::from(bounds.origin.x), f32::from(bounds.origin.y)));
                },
                move |bounds, (), window, cx| {
                    super::terminal_canvas::paint_terminal_grid(
                        super::terminal_canvas::TerminalCanvasPaint {
                            snap: &snap_owned,
                            focused: focused_copy,
                            selection,
                            search_query: &search_query,
                            search_case_sensitive,
                            search_whole_word,
                            search_regex,
                            search_active,
                            ime_preedit: &ime_preedit,
                            font_size,
                            cell_w,
                            cell_h,
                            cursor_blink_on,
                            folded_blocks: &folded_owned,
                            images: &images_owned,
                            palette: &palette_copy,
                            cache: &row_cache,
                            ligatures,
                            hover_link: hover_for_paint
                                .as_ref()
                                .map(|hover| (hover.display_row, hover.start_col, hover.end_col)),
                            bounds,
                        },
                        window,
                        cx,
                    );
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .when_some(hover_link, |el, hover| {
            el.child(
                div()
                    .absolute()
                    .left(px((hover.x + 12.0).max(4.0)))
                    .top(px((hover.y + 16.0).max(4.0)))
                    .max_w(px(320.0))
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .bg(palette.overlay())
                    .border_1()
                    .border_color(palette.line())
                    .shadow(palette.elev_float())
                    .text_size(px(11.0))
                    .text_color(palette.text())
                    .truncate()
                    .child(hover.label),
            )
        })
        .when_some(scrollbar_el, |el, sb| el.child(sb))
        .when(scroll_offset > 0, |el| {
            el.child(
                div()
                    .id(SharedString::from(format!("rp-pty-bottom-{tab_id}")))
                    .absolute()
                    .right(px(S_8 + 8.0))
                    .bottom(px(S_8))
                    .h(px(24.0))
                    .px(px(S_8))
                    .rounded(px(R_FULL))
                    .bg(palette.overlay())
                    .border_1()
                    .border_color(palette.line())
                    .shadow(palette.elev_float())
                    .flex()
                    .items_center()
                    .gap(px(S_6))
                    .text_size(px(FS_11))
                    .text_color(palette.text())
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.wash_strong()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.scroll_right_terminal(tab_id, -(scroll_offset as isize), cx);
                    }))
                    .child(format!("回到底部（↑{scroll_offset}）")),
            )
        })
        .into_any_element()
}

/// 拆分窗格中非激活终端的只读预览画布（复用同一套网格渲染，不绑定交互）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_terminal_preview_canvas(
    tab_id: u64,
    pane_id: u64,
    snap: &TerminalScreenSnapshot,
    images: &super::terminal_images::TerminalImages,
    folded: &std::collections::HashSet<u32>,
    palette: &FmPalette,
    font_size: f32,
    ligatures: bool,
    row_cache: Rc<std::cell::RefCell<super::terminal_canvas::TerminalRowCache>>,
    window: &Window,
) -> AnyElement {
    let (cell_w, cell_h) = measure_terminal_cell_size(window, font_size);
    let snap_owned = snap.clone();
    let palette_copy = *palette;
    let images_owned = images.clone();
    let folded_owned = folded.clone();
    let empty_query = String::new();
    let empty_ime = String::new();
    div()
        .id(SharedString::from(format!(
            "rp-pty-preview-{tab_id}-{pane_id}"
        )))
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_hidden()
        .bg(super::terminal_canvas::terminal_bg(palette))
        .child(
            canvas(
                move |_bounds, _w, _cx| {},
                move |bounds, (), window, cx| {
                    super::terminal_canvas::paint_terminal_grid(
                        super::terminal_canvas::TerminalCanvasPaint {
                            snap: &snap_owned,
                            focused: false,
                            selection: None,
                            search_query: &empty_query,
                            search_active: None,
                            search_case_sensitive: false,
                            search_whole_word: false,
                            search_regex: false,
                            ime_preedit: &empty_ime,
                            font_size,
                            cell_w,
                            cell_h,
                            cursor_blink_on: true,
                            folded_blocks: &folded_owned,
                            images: &images_owned,
                            palette: &palette_copy,
                            cache: &row_cache,
                            ligatures,
                            hover_link: None,
                            bounds,
                        },
                        window,
                        cx,
                    );
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcpi_contract::{TerminalRowSnapshot, TerminalRun, TerminalStyle};

    fn sample_snap(lines: &[&str]) -> TerminalScreenSnapshot {
        TerminalScreenSnapshot {
            cols: 80,
            rows: lines.len() as u16,
            lines: lines
                .iter()
                .map(|s| TerminalRowSnapshot {
                    runs: vec![TerminalRun {
                        text: (*s).to_owned(),
                        style: TerminalStyle::default(),
                    }],
                    wrapped: false,
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn compute_terminal_grid_size_clamps_bounds() {
        assert_eq!(compute_terminal_grid_size(10.0, 10.0), (20, 4));
        let (cols, rows) = compute_terminal_grid_size(800.0, 400.0);
        assert!((80..=120).contains(&cols));
        assert!((18..=24).contains(&rows));
    }

    #[test]
    fn pixel_selection_and_word_bounds_work() {
        assert_eq!(
            pixel_to_cell((28.0, 46.0), (10.0, 10.0), (8.0, 20.0), (80, 24)),
            (1, 1)
        );
        let snap = sample_snap(&["hello world", "second line"]);
        let text = extract_selected_text(&snap, ((1, 6), (0, 6)));
        assert_eq!(text, "world\nsecond");
        assert_eq!(word_bounds_at("foo_bar baz", 2), (0, 7));
    }

    #[test]
    fn link_detection_search_and_sgr_mouse_work() {
        assert_eq!(
            find_link_at_col("see https://example.com/a, ok", 8),
            Some(TerminalLink::Url("https://example.com/a".to_owned()))
        );
        assert_eq!(
            find_link_at_col("error at crates/arcpi-ui/src/shell.rs:42:5", 16),
            Some(TerminalLink::FilePath {
                path: "crates/arcpi-ui/src/shell.rs".to_owned(),
                line: Some(42),
            })
        );
        let snap = sample_snap(&["Alpha beta", "BETA gamma"]);
        let m = find_search_matches(&snap, "beta", false, false, false);
        assert_eq!(m, vec![(0, 6..10), (1, 0..4)]);
        assert_eq!(
            find_search_matches(&snap, "beta", true, false, false),
            vec![(0, 6..10)]
        );
        assert!(find_search_matches(&snap, "bet", false, true, false).is_empty());
        assert_eq!(
            find_search_matches(&snap, "b[a-z]+", false, false, true),
            vec![(0, 6..10), (1, 0..4)]
        );
        assert_eq!(encode_sgr_mouse(0, 4, 2, true), b"\x1b[<0;5;3M");
        assert_eq!(encode_sgr_mouse(64, 0, 0, true), b"\x1b[<64;1;1M");
    }

    #[test]
    fn osc8_link_lookup_uses_run_columns_and_snapshot_links() {
        let mut snap = sample_snap(&["click here"]);
        snap.lines[0].runs[0].style.link = 7;
        snap.links.push(arcpi_contract::TerminalLinkEntry {
            id: 7,
            url: "https://example.com/doc".to_owned(),
        });
        assert_eq!(
            find_osc8_link_at_col(&snap, 0, 3),
            Some("https://example.com/doc".to_owned())
        );
        assert_eq!(find_osc8_link_at_col(&snap, 1, 0), None);
        snap.lines[0].runs[0].style.link = 0;
        assert_eq!(find_osc8_link_at_col(&snap, 0, 0), None);
    }

    #[test]
    fn history_search_supports_case_and_whole_word() {
        let history = TerminalHistoryText {
            start_line: 10,
            lines: vec![
                arcpi_contract::TerminalHistoryLine {
                    text: "hello world".to_owned(),
                    wrapped: false,
                },
                arcpi_contract::TerminalHistoryLine {
                    text: "Hello WORLD hello!".to_owned(),
                    wrapped: true,
                },
            ],
        };
        let insensitive = find_history_matches(&history, "hello", false, false, false);
        assert_eq!(insensitive.len(), 3);
        assert_eq!(insensitive[0].line, 10);
        assert_eq!(insensitive[1].line, 11);
        assert_eq!(insensitive[2].line, 11);
        let sensitive = find_history_matches(&history, "Hello", true, false, false);
        assert_eq!(sensitive.len(), 1);
        assert_eq!(sensitive[0].line, 11);
        let whole = find_history_matches(&history, "hello", false, true, false);
        let regex = find_history_matches(&history, "h[e]+llo", false, false, true);
        assert_eq!(regex.len(), 3);
        assert_eq!(whole.len(), 3);
        assert!(whole.iter().any(|m| m.line == 11 && m.start == 0));
        assert!(whole.iter().any(|m| m.line == 11 && m.start == 12));
    }

    #[test]
    fn encode_terminal_key_handles_special_and_ctrl_keys() {
        use arcpi_pty::protocol::Modes;

        assert_eq!(
            encode_terminal_key("enter", None, false, false, false, 0, 0),
            Some(vec![b'\r'])
        );
        assert_eq!(
            encode_terminal_key("c", None, false, true, false, 0, 0),
            Some(vec![0x03])
        );
        assert_eq!(
            encode_terminal_key("up", None, false, false, false, 0, 0),
            Some(b"\x1b[A".to_vec())
        );
        assert_eq!(
            encode_terminal_key("up", None, false, false, false, Modes::APP_CURSOR, 0),
            Some(b"\x1bOA".to_vec())
        );
        assert_eq!(
            encode_terminal_key("tab", None, true, false, false, 0, 0),
            Some(b"\x1b[Z".to_vec())
        );
        assert_eq!(
            encode_terminal_key("a", Some("a"), false, false, false, 0, 0),
            None
        );
        assert_eq!(
            encode_terminal_key("space", Some(" "), false, false, false, 0, 0),
            None
        );
        assert_eq!(
            encode_terminal_key("x", Some("x"), false, false, true, 0, 0),
            Some(b"\x1bx".to_vec())
        );
    }

    #[test]
    fn resolve_terminal_color_handles_rgb_and_256() {
        let palette = FmPalette::for_arke_theme(crate::theme::ArkeTheme::Dark);
        assert_eq!(
            resolve_terminal_color(TerminalColor::Rgb(0x12, 0x34, 0x56), true, &palette),
            rgb(0x123456)
        );
        assert_eq!(
            resolve_terminal_color(TerminalColor::Indexed(232), true, &palette),
            rgb(0x080808)
        );
    }

    #[test]
    fn invalid_regex_is_detected_and_link_hover_span_covered() {
        assert!(search_regex_invalid("([", false, true));
        assert!(!search_regex_invalid("(", false, false));
        assert!(!search_regex_invalid("abc", false, true));
        let found = find_link_span_at_col("see https://example.com now", 10).expect("link");
        assert_eq!(found.0, 4);
        assert_eq!(found.2, TerminalLink::Url("https://example.com".to_owned()));
        assert!(find_osc8_link_span(&sample_snap(&["plain"]), 0, 0).is_none());
    }

    #[test]
    fn search_fast_ascii_unicode_and_regex_cache_invalidation_work() {
        let snap = sample_snap(&["Foo foo FOOBAR bar", "Café café"]);
        // ASCII 大小写不敏感 + 全字
        let whole = find_search_matches(&snap, "foo", false, true, false);
        assert_eq!(whole, vec![(0, 0..3), (0, 4..7)]);
        // Unicode 大小写不敏感
        let uni = find_search_matches(&snap, "café", false, false, false);
        assert_eq!(uni.len(), 2);
        // 正则缓存切换 case_sensitive 必须重新编译
        let re_ci = find_search_matches(&snap, r"foo\b", false, false, true);
        assert_eq!(re_ci, vec![(0, 0..3), (0, 4..7)]);
        let re_cs = find_search_matches(&snap, r"foo\b", true, false, true);
        assert_eq!(re_cs, vec![(0, 4..7)]);
    }
}
