//! 交互式 ConPTY 终端画布渲染、动态字体度量、划词选择、搜索高亮、链接识别、鼠标透传与键位编码。

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use arcpi_contract::{TerminalColor, TerminalCursorShape, TerminalScreenSnapshot};
use gpui::{
    canvas, div, prelude::*, px, rgb, AnyElement, Context, FontStyle, FontWeight, HighlightStyle,
    MouseButton, Rgba, SharedString, StyledText, Window,
};

use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, UiFont as _, FS_11, R_FULL, S_6, S_8};

pub(crate) const CELL_W: f32 = 7.8;
pub(crate) const CELL_H: f32 = 19.0;
pub(crate) const PAD_X: f32 = 8.0;
pub(crate) const PAD_Y: f32 = 6.0;

/// 实测当前等宽字体在 13px 下的真实单元像素宽高 `(cell_w, cell_h)`。
pub(crate) fn measure_terminal_cell_size(window: &Window) -> (f32, f32) {
    let lines = arcpi_kit::input::shape_mono_text(window, "M", 13.0, None);
    let measured_w = lines
        .first()
        .map(|l| f32::from(l.width()))
        .filter(|w| w.is_finite() && *w > 0.0)
        .unwrap_or(CELL_W);
    (measured_w.clamp(6.0, 12.0), CELL_H)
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

fn char_display_width(ch: char) -> usize {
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

/// 编码 SGR 1006 鼠标事件（`button`: 0 左键 / 2 右键 / 64 滚轮上 / 65 滚轮下）。
pub(crate) fn encode_sgr_mouse(button: u8, col: usize, row: usize, pressed: bool) -> Vec<u8> {
    let suffix = if pressed { 'M' } else { 'm' };
    format!("\x1b[<{};{};{}{}", button, col + 1, row + 1, suffix).into_bytes()
}

/// 在屏幕快照中搜索所有命中 `(row_idx, byte_range)`（大小写不敏感）。
pub(crate) fn find_search_matches(
    snap: &TerminalScreenSnapshot,
    query: &str,
) -> Vec<(usize, Range<usize>)> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut matches = Vec::new();
    for (row_idx, row) in snap.lines.iter().enumerate() {
        let mut line = String::new();
        for run in &row.runs {
            line.push_str(&run.text);
        }
        let lower = line.to_lowercase();
        let mut offset = 0usize;
        while let Some(pos) = lower[offset..].find(&needle) {
            let start = offset + pos;
            let end = start + needle.len();
            if start <= line.len() && end <= line.len() {
                matches.push((row_idx, start..end));
            }
            offset = end.max(offset + 1);
            if offset >= lower.len() {
                break;
            }
        }
    }
    matches
}

/// 将 ANSI 样式与选区/搜索高亮合并为有序且互不重叠的 `HighlightStyle` 区间。
fn merge_highlights(
    base: Vec<(Range<usize>, HighlightStyle)>,
    overlays: Vec<(Range<usize>, HighlightStyle)>,
) -> Vec<(Range<usize>, HighlightStyle)> {
    if overlays.is_empty() {
        return base;
    }
    let mut cuts: Vec<usize> = Vec::with_capacity((base.len() + overlays.len()) * 2);
    for (r, _) in base.iter().chain(overlays.iter()) {
        if r.start < r.end {
            cuts.push(r.start);
            cuts.push(r.end);
        }
    }
    cuts.sort_unstable();
    cuts.dedup();
    if cuts.len() < 2 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for pair in cuts.windows(2) {
        let (s, e) = (pair[0], pair[1]);
        let mut style = HighlightStyle::default();
        let mut active = false;
        for (r, hs) in &base {
            if r.start <= s && e <= r.end {
                active = true;
                if hs.color.is_some() {
                    style.color = hs.color;
                }
                if hs.background_color.is_some() {
                    style.background_color = hs.background_color;
                }
                if hs.font_weight.is_some() {
                    style.font_weight = hs.font_weight;
                }
                if hs.font_style.is_some() {
                    style.font_style = hs.font_style;
                }
                if hs.underline.is_some() {
                    style.underline = hs.underline;
                }
            }
        }
        for (r, hs) in &overlays {
            if r.start <= s && e <= r.end {
                active = true;
                if hs.color.is_some() {
                    style.color = hs.color;
                }
                if hs.background_color.is_some() {
                    style.background_color = hs.background_color;
                }
                if hs.underline.is_some() {
                    style.underline = hs.underline;
                }
            }
        }
        if active {
            out.push((s..e, style));
        }
    }
    out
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
    pub search_match_idx: usize,
    pub ime_preedit: &'a str,
    pub viewport_probe: Rc<Cell<(f32, f32)>>,
    pub origin_probe: Rc<Cell<(f32, f32)>>,
    pub cell_probe: Rc<Cell<(f32, f32)>>,
    pub palette: &'a FmPalette,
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
    let (cell_w, cell_h) = measure_terminal_cell_size(window);
    props.cell_probe.set((cell_w, cell_h));

    let norm_sel = props
        .selection
        .map(normalize_selection)
        .filter(|(a, b)| a != b);
    let matches = find_search_matches(snap, props.search_query);
    let active_match_idx = if matches.is_empty() {
        0
    } else {
        props.search_match_idx % matches.len()
    };
    let search_bg = rgb(0xf59e0b).alpha(0.32);
    let search_active_bg = palette.signal().alpha(0.55);
    let sel_bg = palette.selection();

    let mut row_elements: Vec<AnyElement> = Vec::with_capacity(snap.lines.len());
    for (row_idx, row) in snap.lines.iter().enumerate() {
        let mut text = String::new();
        let mut base_highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
        for run in &row.runs {
            let start = text.len();
            text.push_str(&run.text);
            let end = text.len();
            if end == start {
                continue;
            }
            let st = &run.style;
            let (fg_raw, bg_raw) = if st.inverse {
                (st.bg, st.fg)
            } else {
                (st.fg, st.bg)
            };
            let has_fg = fg_raw != TerminalColor::Default || st.inverse;
            let has_bg = bg_raw != TerminalColor::Default || st.inverse;
            if !has_fg && !has_bg && !st.bold && !st.dim && !st.italic && !st.underline {
                continue;
            }
            let mut hs = HighlightStyle::default();
            if has_fg {
                let mut fg = resolve_terminal_color(fg_raw, !st.inverse, palette);
                if st.dim {
                    fg = fg.alpha(0.65);
                }
                hs.color = Some(fg.into());
            }
            if has_bg {
                hs.background_color =
                    Some(resolve_terminal_color(bg_raw, st.inverse, palette).into());
            }
            if st.bold {
                hs.font_weight = Some(FontWeight::BOLD);
            }
            if st.italic {
                hs.font_style = Some(FontStyle::Italic);
            }
            if st.underline {
                hs.underline = Some(gpui::UnderlineStyle {
                    thickness: px(1.0),
                    ..Default::default()
                });
            }
            base_highlights.push((start..end, hs));
        }

        let mut overlays: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
        for (m_idx, (m_row, range)) in matches.iter().enumerate() {
            if *m_row == row_idx && range.start < range.end && range.end <= text.len() {
                overlays.push((
                    range.clone(),
                    HighlightStyle {
                        background_color: Some(
                            if m_idx == active_match_idx {
                                search_active_bg
                            } else {
                                search_bg
                            }
                            .into(),
                        ),
                        ..Default::default()
                    },
                ));
            }
        }
        if let Some((start, end)) = norm_sel {
            if row_idx >= start.0 && row_idx <= end.0 && !text.is_empty() {
                let bs = if row_idx == start.0 {
                    display_col_to_byte_idx(&text, start.1)
                } else {
                    0
                };
                let be = if row_idx == end.0 {
                    display_col_to_byte_idx(&text, end.1)
                } else {
                    text.len()
                };
                if bs < be && be <= text.len() {
                    overlays.push((
                        bs..be,
                        HighlightStyle {
                            background_color: Some(sel_bg.into()),
                            ..Default::default()
                        },
                    ));
                }
            }
        }

        let merged = merge_highlights(base_highlights, overlays);
        let line_el: AnyElement = if text.is_empty() {
            div().h(px(cell_h)).w_full().into_any_element()
        } else if merged.is_empty() {
            div()
                .h(px(cell_h))
                .w_full()
                .whitespace_nowrap()
                .text_color(palette.text())
                .child(text)
                .into_any_element()
        } else {
            div()
                .h(px(cell_h))
                .w_full()
                .whitespace_nowrap()
                .text_color(palette.text())
                .child(StyledText::new(text).with_highlights(merged))
                .into_any_element()
        };
        row_elements.push(line_el);
    }

    let cursor_left = PAD_X + snap.cursor_col as f32 * cell_w;
    let cursor_top = PAD_Y + snap.cursor_row as f32 * cell_h;
    let cursor_shape = snap.cursor_shape;
    let show_cursor = snap.cursor_visible;
    let ime_preedit = props.ime_preedit.to_owned();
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
        .bg(palette.surface())
        .border_1()
        .border_color(if focused {
            palette.signal_line()
        } else {
            palette.clear().into()
        })
        .px(px(PAD_X))
        .py(px(PAD_Y))
        .mono_font()
        .text_size(px(13.0))
        .line_height(px(cell_h))
        .cursor_text()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.fm.right_terminal_focused = true;
                this.fm.chat_reply_focused = false;
                this.fm.new_chat.focused = false;
                this.fm.search_focused = false;
                this.fm.settings.search_focused = false;
                this.fm.new_chat.project_search_focused = false;
                this.fm.overlay = None;
                this.text_menu = None;
                let (ox, oy) = origin_for_down.get();
                let (row, col) = pixel_to_cell(
                    (f32::from(ev.position.x), f32::from(ev.position.y)),
                    (ox, oy),
                    (cell_w, cell_h),
                    (cols_count, rows_count),
                );
                if ev.modifiers.control {
                    let clicked_link = this
                        .fm
                        .right_panel
                        .tabs
                        .iter()
                        .find(|t| t.id == tab_id)
                        .and_then(|t| t.term_snapshot.as_ref())
                        .and_then(|s| find_link_at_col(&row_plain_text(s, row), col));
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
                    if ev.click_count >= 2 {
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
            if !selecting {
                return;
            }
            let (ox, oy) = origin_for_move.get();
            let (row, col) = pixel_to_cell(
                (f32::from(ev.position.x), f32::from(ev.position.y)),
                (ox, oy),
                (cell_w, cell_h),
                (cols_count, rows_count),
            );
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
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |this, ev: &gpui::MouseUpEvent, _, cx| {
                let (ox, oy) = origin_for_up.get();
                let (row, col) = pixel_to_cell(
                    (f32::from(ev.position.x), f32::from(ev.position.y)),
                    (ox, oy),
                    (cell_w, cell_h),
                    (cols_count, rows_count),
                );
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
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    this.paste_into_right_terminal(&text, cx);
                }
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
                |_bounds, (), _w, _cx| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .child(
            div()
                .w_full()
                .h_full()
                .flex()
                .flex_col()
                .children(row_elements),
        )
        .when(show_cursor, |el| {
            let cursor_el = match (focused, cursor_shape) {
                (true, TerminalCursorShape::Block) => div()
                    .absolute()
                    .left(px(cursor_left))
                    .top(px(cursor_top))
                    .w(px(cell_w))
                    .h(px(cell_h))
                    .bg(palette.signal().alpha(0.42)),
                (false, _) => div()
                    .absolute()
                    .left(px(cursor_left))
                    .top(px(cursor_top))
                    .w(px(cell_w))
                    .h(px(cell_h))
                    .border_1()
                    .border_color(palette.signal().alpha(0.55)),
                (true, TerminalCursorShape::Underline) => div()
                    .absolute()
                    .left(px(cursor_left))
                    .top(px(cursor_top + cell_h - 2.5))
                    .w(px(cell_w))
                    .h(px(2.5))
                    .bg(palette.signal()),
                (true, TerminalCursorShape::Bar) => div()
                    .absolute()
                    .left(px(cursor_left))
                    .top(px(cursor_top + 1.0))
                    .w(px(2.0))
                    .h(px(cell_h - 2.0))
                    .bg(palette.signal()),
            };
            el.child(cursor_el)
        })
        .when(focused && !ime_preedit.is_empty(), |el| {
            el.child(
                div()
                    .absolute()
                    .left(px(cursor_left))
                    .top(px(cursor_top))
                    .h(px(cell_h))
                    .px(px(2.0))
                    .bg(palette.overlay())
                    .border_b_1()
                    .border_color(palette.signal())
                    .text_color(palette.text())
                    .whitespace_nowrap()
                    .child(ime_preedit),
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
        let m = find_search_matches(&snap, "beta");
        assert_eq!(m, vec![(0, 6..10), (1, 0..4)]);
        assert_eq!(encode_sgr_mouse(0, 4, 2, true), b"\x1b[<0;5;3M");
        assert_eq!(encode_sgr_mouse(64, 0, 0, true), b"\x1b[<64;1;1M");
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
}
