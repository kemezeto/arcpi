//! 单 Canvas 终端网格渲染：背景 / 文本 / 光标 / IME 四层绘制与行级整形缓存。
//!
//! 与 `terminal_pty` 的分工：
//! - `terminal_pty` 负责命中测试、选区、搜索、链接、SGR 鼠标与键位编码；
//! - 本模块只负责把 `TerminalScreenSnapshot` 画到一个 `gpui::canvas` 上。
//!
//! 所有位置都以同一组 `(cell_w, cell_h)` 和 `(origin + PAD)` 为基准，宽字符按列锚定，
//! 避免逐行 `div`/`StyledText` 在中英文混排时产生整行偏移。
//!
//! Portions derived from Winc (https://github.com/DEEIX-AI/Winc),
//! Copyright 2026 Chenyme and DEEIX AI, GPL-3.0-or-later; modified for ArcPi.
//! See `NOTICE` and `LICENSES/GPL-3.0-or-later.txt`.

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

use arcpi_contract::{
    TerminalColor, TerminalCursorShape, TerminalRowSnapshot, TerminalScreenSnapshot, TerminalStyle,
    TerminalUnderlineStyle,
};
use gpui::{
    fill, font, outline, point, px, size, App, Bounds, ContentMask, Corners, FontStyle, FontWeight,
    Pixels, Rgba, ShapedLine, SharedString, TextAlign, TextRun, Window,
};

use crate::theme::FmPalette;

use super::terminal_pty::{
    char_display_width, find_search_matches, normalize_selection, resolve_terminal_color, PAD_X,
    PAD_Y,
};

use super::terminal_images::{resolve_image_placement_display, TerminalImages};

/// 终端专用深色底与浅色底（与普通面板形成层级，不跟随 `palette.surface()`）。
const TERMINAL_BG_DARK: u32 = 0x111318;
const TERMINAL_BG_LIGHT: u32 = 0xf7f8fa;
const TERMINAL_FG_DARK: u32 = 0xe6e8ec;
const TERMINAL_FG_LIGHT: u32 = 0x1b1e24;
const MIN_CONTRAST: f32 = 4.5;

/// 终端专用背景色。
pub(crate) fn terminal_bg(palette: &FmPalette) -> Rgba {
    gpui::rgb(if palette.is_dark {
        TERMINAL_BG_DARK
    } else {
        TERMINAL_BG_LIGHT
    })
}

/// 终端专用默认前景色。
pub(crate) fn terminal_fg(palette: &FmPalette) -> Rgba {
    gpui::rgb(if palette.is_dark {
        TERMINAL_FG_DARK
    } else {
        TERMINAL_FG_LIGHT
    })
}

use super::terminal_blocks::{
    paint_block_bands, paint_block_outcome, paint_fold_row, paint_sticky_command, RowMetrics,
};
#[cfg(test)]
use super::terminal_glyphs::{block_parts, powerline_filled_span, powerline_outline};
use super::terminal_glyphs::{draw_rect_px, paint_block_element, paint_powerline};
pub(crate) use super::terminal_glyphs::{
    is_block_element, is_powerline_char, is_private_use, is_shape_char,
};

/// 命令块输出可折叠范围 `[output, end)`（至少两行，对齐 Winc `has_foldable_output`）。
pub(crate) fn block_fold_range(block: &arcpi_contract::TerminalBlock) -> Option<(u64, u64)> {
    let output = block.output?;
    let end = block.end?;
    (end > output.saturating_add(1)).then_some((output, end))
}

/// 终端显示行：普通快照行或折起的命令块输出。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TerminalViewRow {
    Line {
        snapshot_row: usize,
        abs_line: u64,
    },
    Fold {
        block_id: u32,
        hidden: usize,
        abs_line: u64,
    },
}

/// 计算当前折叠块在视口内跳过的行数，供回滚缓冲补齐底部历史行。
pub(crate) fn folded_extra_lines_needed(
    snap: &TerminalScreenSnapshot,
    folded: &HashSet<u32>,
) -> usize {
    let rows = snap.rows.max(1) as usize;
    if snap.alt_screen || snap.scroll_offset == 0 || folded.is_empty() || snap.blocks.is_empty() {
        return 0;
    }
    let mut folds: Vec<(u64, u64)> = snap
        .blocks
        .iter()
        .filter(|block| folded.contains(&block.id))
        .filter_map(block_fold_range)
        .collect();
    if folds.is_empty() {
        return 0;
    }
    folds.sort_by_key(|fold| fold.0);

    let start = snap.first_line;
    let max_abs = start.saturating_add((rows + snap.scroll_offset) as u64);
    let mut abs = start;
    let mut shown = 0usize;
    let mut skipped = 0usize;
    while shown < rows && abs < max_abs {
        if let Some(&(fold_start, fold_end)) = folds
            .iter()
            .find(|&&(fold_start, fold_end)| fold_start <= abs && abs < fold_end)
        {
            if abs == fold_start {
                shown += 1;
                skipped =
                    skipped.saturating_add((fold_end - fold_start).saturating_sub(1) as usize);
            } else {
                skipped = skipped.saturating_add((fold_end - abs) as usize);
            }
            abs = fold_end;
            continue;
        }
        shown += 1;
        abs = abs.saturating_add(1);
    }
    skipped.min(snap.scroll_offset).min(2048)
}

/// 按当前折起集合把可见快照映射为显示行。
pub(crate) fn build_terminal_view(
    snap: &TerminalScreenSnapshot,
    folded: &HashSet<u32>,
) -> Vec<TerminalViewRow> {
    let rows = snap.rows.max(1) as usize;
    if snap.alt_screen || folded.is_empty() || snap.blocks.is_empty() {
        return snap
            .lines
            .iter()
            .take(rows)
            .enumerate()
            .map(|(snapshot_row, _)| TerminalViewRow::Line {
                snapshot_row,
                abs_line: snap.first_line.saturating_add(snapshot_row as u64),
            })
            .collect();
    }
    let mut folds: Vec<(u64, u64, u32)> = snap
        .blocks
        .iter()
        .filter(|block| folded.contains(&block.id))
        .filter_map(|block| block_fold_range(block).map(|(start, end)| (start, end, block.id)))
        .collect();
    folds.sort_by_key(|fold| fold.0);

    let start = snap.first_line;
    let end_abs = start.saturating_add(snap.lines.len() as u64);
    let mut out = Vec::with_capacity(rows);
    let mut abs = start;
    while out.len() < rows && abs < end_abs {
        if let Some(&(fold_start, fold_end, block_id)) = folds
            .iter()
            .find(|&&(fold_start, fold_end, _)| fold_start <= abs && abs < fold_end)
        {
            if abs == fold_start {
                out.push(TerminalViewRow::Fold {
                    block_id,
                    hidden: (fold_end - fold_start).saturating_sub(1) as usize,
                    abs_line: abs,
                });
            }
            abs = fold_end;
            continue;
        }
        let snapshot_row = (abs - start) as usize;
        if snapshot_row >= snap.lines.len() {
            break;
        }
        out.push(TerminalViewRow::Line {
            snapshot_row,
            abs_line: abs,
        });
        abs += 1;
    }
    out
}

pub(crate) fn view_snapshot_row(view: &[TerminalViewRow], display_row: usize) -> Option<usize> {
    match view.get(display_row)? {
        TerminalViewRow::Line { snapshot_row, .. } => Some(*snapshot_row),
        TerminalViewRow::Fold { .. } => None,
    }
}

pub(crate) fn view_display_row_of_snapshot(
    view: &[TerminalViewRow],
    snapshot_row: usize,
) -> Option<usize> {
    view.iter().position(|row| {
        matches!(row, TerminalViewRow::Line { snapshot_row: row, .. } if *row == snapshot_row)
    })
}

fn color_key(color: TerminalColor) -> u32 {
    match color {
        TerminalColor::Default => 0,
        TerminalColor::Indexed(idx) => 1 + u32::from(idx),
        TerminalColor::Rgb(r, g, b) => {
            0x1000_0000 | (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
        }
    }
}

fn hash_style(style: &TerminalStyle, hasher: &mut impl Hasher) {
    color_key(style.fg).hash(hasher);
    color_key(style.bg).hash(hasher);
    style.bold.hash(hasher);
    style.dim.hash(hasher);
    style.italic.hash(hasher);
    style.underline.hash(hasher);
    style.inverse.hash(hasher);
}

fn resolve_fg(color: TerminalColor, palette: &FmPalette, reverse: bool) -> Rgba {
    if color == TerminalColor::Default {
        if reverse {
            terminal_bg(palette)
        } else {
            terminal_fg(palette)
        }
    } else {
        resolve_terminal_color(color, true, palette)
    }
}

fn resolve_bg(color: TerminalColor, palette: &FmPalette, reverse: bool) -> Rgba {
    if color == TerminalColor::Default {
        if reverse {
            terminal_fg(palette)
        } else {
            terminal_bg(palette)
        }
    } else {
        resolve_terminal_color(color, false, palette)
    }
}

fn relative_luminance(color: Rgba) -> f32 {
    fn channel(value: f32) -> f32 {
        if value <= 0.039_28 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
}

fn contrast_ratio(a: Rgba, b: Rgba) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

fn blend(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: 1.0,
    }
}

/// 普通文字在背景上对比度不足时向黑/白方向微调；盒绘与私有区图标豁免。
pub(crate) fn ensure_contrast(fg: Rgba, bg: Rgba) -> Rgba {
    if contrast_ratio(fg, bg) >= MIN_CONTRAST {
        return fg;
    }
    let target = if relative_luminance(bg) < 0.5 {
        Rgba {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        }
    } else {
        Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        }
    };
    for step in 1..=10 {
        let candidate = blend(fg, target, step as f32 / 10.0);
        if contrast_ratio(candidate, bg) >= MIN_CONTRAST {
            return candidate;
        }
    }
    target
}

struct PendingSegment {
    start_col: usize,
    cells: usize,
    last_width: usize,
    text: String,
    style: TerminalStyle,
    is_shape: bool,
    is_icon: bool,
    is_block: bool,
    is_powerline: bool,
    spare_cell: bool,
}

struct CachedSegment {
    start_col: usize,
    cells: usize,
    line: ShapedLine,
    bg: Option<Rgba>,
    /// 方块元素（U+2580–259F）直接画矩形，不用字体字形，避免相邻行/列露出底色。
    block: Option<char>,
    /// Powerline 分隔符（U+E0B0–E0BF）直接按格子画几何形状。
    powerline: Option<char>,
    is_icon: bool,
    spare_cell: bool,
    fg: Rgba,
    underline: TerminalUnderlineStyle,
    underline_color: Option<Rgba>,
    strike: bool,
    hidden: bool,
}

struct BgSpan {
    start_col: usize,
    cells: usize,
    color: Rgba,
}

struct CachedRow {
    hash: u64,
    segments: Vec<CachedSegment>,
    bg_spans: Vec<BgSpan>,
}

/// 每个终端标签一份行级整形缓存。
#[derive(Default)]
pub(crate) struct TerminalRowCache {
    rows: HashMap<usize, CachedRow>,
    font_size_bits: u32,
    theme_key: u32,
    reverse: bool,
    ligatures: bool,
}

impl TerminalRowCache {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    fn sync(&mut self, font_size: f32, palette: &FmPalette, reverse: bool, ligatures: bool) {
        let bits = font_size.to_bits();
        let theme_key = u32::from(palette.surface()) ^ u32::from(palette.text()).rotate_left(13);
        if bits != self.font_size_bits
            || theme_key != self.theme_key
            || reverse != self.reverse
            || ligatures != self.ligatures
        {
            self.rows.clear();
            self.font_size_bits = bits;
            self.theme_key = theme_key;
            self.reverse = reverse;
            self.ligatures = ligatures;
        }
    }

    fn row(
        &mut self,
        row_idx: usize,
        row: &TerminalRowSnapshot,
        cols: usize,
        style: RowStyle<'_>,
        window: &Window,
    ) -> &CachedRow {
        let pending = build_segments(row, cols);
        let mut hasher = DefaultHasher::new();
        style.font_size.to_bits().hash(&mut hasher);
        self.theme_key.hash(&mut hasher);
        style.reverse.hash(&mut hasher);
        style.ligatures.hash(&mut hasher);
        for segment in &pending {
            segment.start_col.hash(&mut hasher);
            segment.cells.hash(&mut hasher);
            segment.text.hash(&mut hasher);
            hash_style(&segment.style, &mut hasher);
            segment.is_shape.hash(&mut hasher);
            segment.is_icon.hash(&mut hasher);
            segment.is_block.hash(&mut hasher);
            segment.is_powerline.hash(&mut hasher);
            segment.spare_cell.hash(&mut hasher);
        }
        let hash = hasher.finish();
        let stale = self
            .rows
            .get(&row_idx)
            .is_none_or(|cached| cached.hash != hash);
        if stale {
            let segments = pending
                .into_iter()
                .map(|segment| shape_segment(segment, style, window))
                .collect::<Vec<_>>();
            let bg_spans = build_bg_spans(&segments);
            self.rows.insert(
                row_idx,
                CachedRow {
                    hash,
                    segments,
                    bg_spans,
                },
            );
        }
        self.rows.get(&row_idx).expect("terminal row cache insert")
    }
}

/// 一行整形所需的字号、配色与整屏反色状态。
#[derive(Clone, Copy)]
struct RowStyle<'a> {
    font_size: f32,
    palette: &'a FmPalette,
    reverse: bool,
    ligatures: bool,
}

/// 查找光标所在列的字符、显示宽度与样式；空白格或越界返回 `None`。
fn cursor_cell_at(
    row: &TerminalRowSnapshot,
    target_col: usize,
) -> Option<(char, usize, TerminalStyle)> {
    let mut col = 0usize;
    for run in &row.runs {
        for (ch, width) in arcpi_pty::width::cells(&run.text) {
            if ch == '\n' || ch == '\r' {
                continue;
            }
            if width > 0 && target_col >= col && target_col < col + width {
                return Some((ch, width, run.style));
            }
            col = col.saturating_add(width);
            if col > target_col {
                break;
            }
        }
    }
    None
}

/// 可打印 ASCII（0x20..=0x7e）每个字节恰好占 1 格且不触发特殊字形逻辑。
fn is_fast_ascii_run(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| (0x20..=0x7e).contains(&b))
}

/// 标记允许向右借用 1 个空白格的 PUA 图标（对齐 Winc spare cell 判定）。
fn mark_icon_spare_cells(segments: &mut [PendingSegment], cols: usize) {
    for i in 0..segments.len() {
        if !segments[i].is_icon || segments[i].cells != 1 {
            continue;
        }
        let next_col = segments[i].start_col.saturating_add(1);
        if next_col >= cols {
            segments[i].spare_cell = false;
            continue;
        }
        let allow = match segments.get(i + 1) {
            None => segments[i].style.bg == TerminalColor::Default && !segments[i].style.inverse,
            Some(next) if next.start_col > next_col => {
                segments[i].style.bg == TerminalColor::Default && !segments[i].style.inverse
            }
            Some(next) => {
                next.text.starts_with(' ')
                    && segments[i].style.bg == next.style.bg
                    && segments[i].style.inverse == next.style.inverse
            }
        };
        segments[i].spare_cell = allow;
    }
}

fn cell_in_selection(
    row: usize,
    col: usize,
    selection: Option<((usize, usize), (usize, usize))>,
) -> bool {
    let Some((start, end)) = selection else {
        return false;
    };
    if row < start.0 || row > end.0 {
        return false;
    }
    if start.0 == end.0 {
        col >= start.1 && col < end.1
    } else if row == start.0 {
        col >= start.1
    } else if row == end.0 {
        col < end.1
    } else {
        true
    }
}

/// PUA 图标最多绘制格数：只有右侧空闲且两格选区状态一致时才借用右侧 1 格。
fn icon_allow_cells(spare_cell: bool, icon_selected: bool, next_selected: bool) -> usize {
    if spare_cell && icon_selected == next_selected {
        2
    } else {
        1
    }
}

fn build_segments(row: &TerminalRowSnapshot, cols: usize) -> Vec<PendingSegment> {
    let mut out = Vec::new();
    let mut pending: Option<PendingSegment> = None;
    let mut col = 0usize;

    let flush = |pending: &mut Option<PendingSegment>, out: &mut Vec<PendingSegment>| {
        if let Some(segment) = pending.take() {
            if !segment.text.is_empty() {
                out.push(segment);
            }
        }
    };

    for run in &row.runs {
        if col >= cols {
            break;
        }
        if is_fast_ascii_run(&run.text) {
            let take = run.text.len().min(cols - col);
            let slice = &run.text[..take];
            let can_append = pending.as_ref().is_some_and(|segment| {
                segment.style == run.style
                    && !segment.is_shape
                    && !segment.is_icon
                    && !segment.is_block
                    && !segment.is_powerline
                    && segment.last_width == 1
            });
            if can_append {
                if let Some(segment) = pending.as_mut() {
                    segment.text.push_str(slice);
                    segment.cells = segment.cells.saturating_add(take);
                }
            } else {
                flush(&mut pending, &mut out);
                pending = Some(PendingSegment {
                    start_col: col,
                    cells: take,
                    last_width: 1,
                    text: slice.to_owned(),
                    style: run.style,
                    is_shape: false,
                    is_icon: false,
                    is_block: false,
                    is_powerline: false,
                    spare_cell: false,
                });
            }
            col = col.saturating_add(take);
            continue;
        }
        for (ch, width) in arcpi_pty::width::cells(&run.text) {
            if ch == '\n' || ch == '\r' {
                continue;
            }
            if col >= cols {
                break;
            }
            let is_shape = is_shape_char(ch);
            let is_powerline = is_powerline_char(ch);
            let is_block = is_block_element(ch);
            let is_icon = is_private_use(ch) && !is_powerline;
            let same_run = pending.as_ref().is_some_and(|segment| {
                segment.style == run.style
                    && segment.is_shape == is_shape
                    && segment.is_icon == is_icon
                    && segment.is_block == is_block
                    && segment.is_powerline == is_powerline
                    && !is_icon
                    && !is_block
                    && !is_powerline
            });
            let can_append = same_run
                && (width == 0
                    || (width == 1
                        && pending
                            .as_ref()
                            .is_some_and(|segment| segment.last_width == 1)));
            if !can_append {
                flush(&mut pending, &mut out);
                pending = Some(PendingSegment {
                    start_col: col,
                    cells: 0,
                    last_width: width,
                    text: String::new(),
                    style: run.style,
                    is_shape,
                    is_icon,
                    is_block,
                    is_powerline,
                    spare_cell: false,
                });
            }
            if let Some(segment) = pending.as_mut() {
                if width > 0 {
                    segment.last_width = width;
                }
                segment.text.push(ch);
                segment.cells = segment.cells.saturating_add(width);
            }
            col = col.saturating_add(width);
        }
    }
    flush(&mut pending, &mut out);
    mark_icon_spare_cells(&mut out, cols);
    out
}

fn shape_segment(segment: PendingSegment, style: RowStyle<'_>, window: &Window) -> CachedSegment {
    let font_size = style.font_size;
    let palette = style.palette;
    let reverse = style.reverse;
    let (mut fg, bg) = if segment.style.inverse {
        // 反色时默认前景/背景互换。
        (
            resolve_bg(segment.style.bg, palette, reverse),
            resolve_fg(segment.style.fg, palette, reverse),
        )
    } else {
        (
            resolve_fg(segment.style.fg, palette, reverse),
            resolve_bg(segment.style.bg, palette, reverse),
        )
    };
    let hidden = segment.style.hidden;
    let dim = segment.style.dim;
    if !hidden && !dim && !segment.is_shape && !segment.is_icon {
        fg = ensure_contrast(fg, bg);
    }
    if dim {
        fg = blend(fg, bg, 0.5);
    }
    if hidden {
        fg = bg;
    }
    let underline = match segment.style.underline_style {
        TerminalUnderlineStyle::None if segment.style.underline => TerminalUnderlineStyle::Single,
        style => style,
    };
    let underline_color = if segment.style.underline_color == TerminalColor::Default {
        Some(fg)
    } else {
        Some(resolve_terminal_color(
            segment.style.underline_color,
            true,
            palette,
        ))
    };

    let default_bg = resolve_bg(TerminalColor::Default, palette, reverse);
    let bg = (bg != default_bg).then_some(bg);
    let base = CachedSegment {
        start_col: segment.start_col,
        cells: segment.cells,
        line: ShapedLine::default(),
        bg,
        block: None,
        powerline: None,
        is_icon: segment.is_icon,
        spare_cell: segment.spare_cell,
        fg,
        underline,
        underline_color,
        strike: segment.style.strike,
        hidden,
    };
    if segment.is_block || segment.is_powerline {
        return CachedSegment {
            block: segment
                .is_block
                .then(|| segment.text.chars().next())
                .flatten(),
            powerline: segment
                .is_powerline
                .then(|| segment.text.chars().next())
                .flatten(),
            ..base
        };
    }

    let mut text_font = font(crate::theme::WINDOWS_MONO_FONT);
    if segment.style.bold {
        text_font.weight = FontWeight::BOLD;
    }
    if segment.style.italic {
        text_font.style = FontStyle::Italic;
    }
    if style.ligatures {
        text_font.features = crate::theme::mono_ligature_features();
    }
    let run = TextRun {
        len: segment.text.len(),
        font: text_font,
        color: fg.into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = shape_line(window, &segment.text, font_size, &run);
    CachedSegment { line, ..base }
}

pub(super) fn shape_line(window: &Window, text: &str, font_size: f32, run: &TextRun) -> ShapedLine {
    // 终端行内通常没有换行；仅在检测到换行字节时才做替换，避免热路径额外分配。
    let shared = if text.bytes().any(|b| b == b'\n' || b == b'\r') {
        SharedString::from(text.replace(['\n', '\r'], " "))
    } else {
        SharedString::from(text.to_owned())
    };
    window
        .text_system()
        .shape_line(shared, px(font_size), std::slice::from_ref(run), None)
}

/// 绘制下划线 / 删除线（单、双、点、虚、波浪），对齐 Winc `grid.rs::draw_underline`。
fn draw_text_decorations(
    window: &mut Window,
    segment: &CachedSegment,
    at: Bounds<Pixels>,
    cell_h: f32,
) {
    if segment.cells == 0 {
        return;
    }
    let ascent = if segment.line.width() > px(0.0) {
        f32::from(segment.line.ascent)
    } else {
        cell_h * 0.8
    };
    let descent = if segment.line.width() > px(0.0) {
        f32::from(segment.line.descent)
    } else {
        cell_h * 0.2
    };
    let baseline = f32::from(at.origin.y) + (cell_h - ascent - descent).max(0.0) / 2.0 + ascent;
    let x0 = at.origin.x;
    let x1 = at.origin.x + at.size.width;
    if segment.underline != TerminalUnderlineStyle::None {
        let color = segment.underline_color.unwrap_or(segment.fg);
        let y = px(baseline + 2.0);
        match segment.underline {
            TerminalUnderlineStyle::None => {}
            TerminalUnderlineStyle::Single => {
                draw_rect_px(window, x0, y, x1 - x0, px(1.0), color);
            }
            TerminalUnderlineStyle::Double => {
                draw_rect_px(window, x0, y, x1 - x0, px(1.0), color);
                draw_rect_px(window, x0, y + px(2.0), x1 - x0, px(1.0), color);
            }
            TerminalUnderlineStyle::Dotted => {
                let mut x = x0;
                while x < x1 {
                    draw_rect_px(window, x, y, px(1.0).min(x1 - x), px(1.0), color);
                    x += px(2.0);
                }
            }
            TerminalUnderlineStyle::Dashed => {
                let mut x = x0;
                while x < x1 {
                    draw_rect_px(window, x, y, px(3.0).min(x1 - x), px(1.0), color);
                    x += px(5.0);
                }
            }
            TerminalUnderlineStyle::Curly => {
                let mut x = x0;
                let mut phase = 0.0_f32;
                while x < x1 {
                    let offset = (phase * std::f32::consts::PI).sin() * 0.8;
                    draw_rect_px(
                        window,
                        x,
                        y + px(offset),
                        px(1.5).min(x1 - x),
                        px(1.0),
                        color,
                    );
                    phase += 0.25;
                    x += px(1.5);
                }
            }
        }
    }
    if segment.strike {
        let y = px(baseline - cell_h * 0.3);
        draw_rect_px(window, x0, y, x1 - x0, px(1.0), segment.fg);
    }
}

fn build_bg_spans(segments: &[CachedSegment]) -> Vec<BgSpan> {
    let mut spans: Vec<BgSpan> = Vec::new();
    for segment in segments {
        let Some(color) = segment.bg else {
            continue;
        };
        if segment.cells == 0 {
            continue;
        }
        if let Some(last) = spans.last_mut() {
            if last.start_col + last.cells == segment.start_col && last.color == color {
                last.cells = last.cells.saturating_add(segment.cells);
                continue;
            }
        }
        spans.push(BgSpan {
            start_col: segment.start_col,
            cells: segment.cells,
            color,
        });
    }
    spans
}

fn byte_range_to_cols(text: &str, range: &Range<usize>) -> (usize, usize) {
    let len = text.len();
    let start = range.start.min(len);
    let end = range.end.min(len);
    let start_col = display_col_at_byte(text, start);
    let end_col = display_col_at_byte(text, end);
    (start_col, end_col.max(start_col + 1))
}

pub(crate) fn display_col_at_byte(text: &str, target_byte: usize) -> usize {
    let mut col = 0usize;
    for (idx, ch) in text.char_indices() {
        if idx >= target_byte {
            break;
        }
        col += char_display_width(ch);
    }
    col
}

fn row_text(row: &TerminalRowSnapshot) -> String {
    let mut text = String::new();
    for run in &row.runs {
        text.push_str(&run.text);
    }
    text
}

pub(super) fn cell_bounds(
    origin: gpui::Point<Pixels>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) -> Bounds<Pixels> {
    Bounds::new(
        point(origin.x + px(x), origin.y + px(y)),
        size(px(w), px(h)),
    )
}

/// 单 Canvas 网格绘制参数（避免超长参数列表）。
pub(crate) struct TerminalCanvasPaint<'a> {
    pub snap: &'a TerminalScreenSnapshot,
    pub focused: bool,
    pub selection: Option<((usize, usize), (usize, usize))>,
    pub search_query: &'a str,
    pub search_active: Option<usize>,
    pub search_case_sensitive: bool,
    pub search_whole_word: bool,
    pub search_regex: bool,
    pub ime_preedit: &'a str,
    pub font_size: f32,
    pub cell_w: f32,
    pub cell_h: f32,
    pub cursor_blink_on: bool,
    pub folded_blocks: &'a HashSet<u32>,
    pub images: &'a TerminalImages,
    pub palette: &'a FmPalette,
    pub cache: &'a Rc<RefCell<TerminalRowCache>>,
    pub ligatures: bool,
    pub hover_link: Option<(usize, usize, usize)>,
    pub bounds: Bounds<Pixels>,
}

#[allow(clippy::too_many_arguments)]
fn draw_terminal_images(
    window: &mut Window,
    snap: &TerminalScreenSnapshot,
    images: &TerminalImages,
    view: &[TerminalViewRow],
    origin: gpui::Point<Pixels>,
    cell_w: f32,
    cell_h: f32,
    clip_bounds: Bounds<Pixels>,
    below_text: bool,
) {
    let alt = snap.alt_screen;
    let scale = window.scale_factor().max(1.0);
    for (placement, img) in images.iter_visible(alt, below_text) {
        let Some(resolved) = resolve_image_placement_display(placement, snap.first_line, view)
        else {
            continue;
        };
        let x = PAD_X + f32::from(placement.col) * cell_w + f32::from(placement.cell_x) / scale;
        let y = PAD_Y
            + resolved.start_display_row as f32 * cell_h
            + f32::from(placement.cell_y) / scale;
        let box_w = f32::from(placement.cols.max(1)) * cell_w;
        let box_h = f32::from(placement.rows.max(1)) * cell_h;

        let (orig_w, orig_h) = img.original;
        if orig_w == 0 || orig_h == 0 {
            continue;
        }
        let sx = placement.src_x.min(orig_w);
        let sy = placement.src_y.min(orig_h);
        let sw = if placement.src_w > 0 {
            placement.src_w.min(orig_w.saturating_sub(sx))
        } else {
            orig_w.saturating_sub(sx)
        };
        let sh = if placement.src_h > 0 {
            placement.src_h.min(orig_h.saturating_sub(sy))
        } else {
            orig_h.saturating_sub(sy)
        };
        if sw == 0 || sh == 0 {
            continue;
        }
        let (draw_w, draw_h) = if placement.fit_cells {
            let aspect = sw as f32 / sh as f32;
            if box_w / box_h > aspect {
                (box_h * aspect, box_h)
            } else {
                (box_w, box_w / aspect)
            }
        } else {
            let nat_w = sw as f32 / scale;
            let nat_h = sh as f32 / scale;
            if nat_w <= box_w && nat_h <= box_h {
                (nat_w, nat_h)
            } else {
                let factor = (box_w / nat_w).min(box_h / nat_h);
                (nat_w * factor, nat_h * factor)
            }
        };
        let target = cell_bounds(origin, x, y, draw_w, draw_h);
        let row_clip = cell_bounds(
            origin,
            0.0,
            PAD_Y + resolved.clip_top_row as f32 * cell_h,
            f32::from(clip_bounds.size.width),
            resolved
                .clip_bottom_row
                .saturating_sub(resolved.clip_top_row) as f32
                * cell_h,
        );
        let visible = target.intersect(&clip_bounds).intersect(&row_clip);
        if f32::from(visible.size.width) <= 0.0 || f32::from(visible.size.height) <= 0.0 {
            continue;
        }
        // 不重建纹理：把整张图放到按源裁剪比例对齐的 `image_bounds`，再由 `visible` 裁出目标区域。
        let full_w = draw_w * orig_w as f32 / sw as f32;
        let full_h = draw_h * orig_h as f32 / sh as f32;
        let full_x = x - sx as f32 * draw_w / sw as f32;
        let full_y = y - sy as f32 * draw_h / sh as f32;
        let image_bounds = cell_bounds(origin, full_x, full_y, full_w, full_h);
        let phys_w = (full_w * scale).round().max(1.0) as u32;
        let phys_h = (full_h * scale).round().max(1.0) as u32;
        let render_img = img.render_for_size(phys_w, phys_h);
        let _ = window.paint_image(
            visible,
            image_bounds,
            Corners::default(),
            render_img,
            0,
            false,
        );
    }
}

/// 把整屏快照绘制到单 Canvas。
pub(crate) fn paint_terminal_grid(
    props: TerminalCanvasPaint<'_>,
    window: &mut Window,
    cx: &mut App,
) {
    let TerminalCanvasPaint {
        snap,
        focused,
        selection,
        search_query,
        search_active,
        search_case_sensitive,
        search_whole_word,
        search_regex,
        ime_preedit,
        font_size,
        cell_w,
        cell_h,
        cursor_blink_on,
        folded_blocks,
        images,
        palette,
        cache,
        ligatures,
        hover_link,
        bounds,
    } = props;
    let cols = snap.cols.max(1) as usize;
    let origin = bounds.origin;
    let reverse = (snap.modes_bits & arcpi_pty::protocol::Modes::REVERSE) != 0;
    let base_bg = resolve_bg(TerminalColor::Default, palette, reverse);
    window.paint_quad(fill(bounds, base_bg));
    let view = build_terminal_view(snap, folded_blocks);
    if !images.is_empty() {
        draw_terminal_images(
            window, snap, images, &view, origin, cell_w, cell_h, bounds, true,
        );
    }

    let matches = find_search_matches(
        snap,
        search_query,
        search_case_sensitive,
        search_whole_word,
        search_regex,
    );
    let active_idx = search_active;
    let normal_search_bg = palette.warning.alpha(0.32);
    let active_search_bg = palette.signal().alpha(0.55);
    let selection_bg = palette.selection();
    let selection = selection.map(normalize_selection).filter(|(a, b)| a != b);

    let mut cache = cache.borrow_mut();
    cache.sync(font_size, palette, reverse, ligatures);

    for (display_row, view_row) in view.iter().enumerate() {
        let y = PAD_Y + display_row as f32 * cell_h;
        let metrics = RowMetrics {
            origin,
            y,
            cols,
            cell_w,
            cell_h,
            font_size,
        };
        let (row_idx, abs_line) = match *view_row {
            TerminalViewRow::Fold {
                block_id,
                hidden,
                abs_line,
            } => {
                let block = snap.blocks.iter().find(|block| block.id == block_id);
                paint_fold_row(window, cx, block, hidden, &metrics, palette);
                let _ = abs_line;
                continue;
            }
            TerminalViewRow::Line {
                snapshot_row,
                abs_line,
            } => (snapshot_row, abs_line),
        };
        let Some(row) = snap.lines.get(row_idx) else {
            continue;
        };
        paint_block_bands(window, snap, origin, y, abs_line, cell_h, palette);
        let cached = cache.row(
            row_idx,
            row,
            cols,
            RowStyle {
                font_size,
                palette,
                reverse,
                ligatures,
            },
            window,
        );

        for span in &cached.bg_spans {
            let x = PAD_X + span.start_col as f32 * cell_w;
            window.paint_quad(fill(
                cell_bounds(origin, x, y, span.cells as f32 * cell_w, cell_h),
                span.color,
            ));
        }

        if !matches.is_empty() {
            let start_idx = matches.partition_point(|(r, _)| *r < row_idx);
            if matches.get(start_idx).is_some_and(|(r, _)| *r == row_idx) {
                let text = row_text(row);
                for (offset, (_, range)) in matches[start_idx..]
                    .iter()
                    .enumerate()
                    .take_while(|(_, (r, _))| *r == row_idx)
                {
                    let match_idx = start_idx + offset;
                    let (start_col, end_col) = byte_range_to_cols(&text, range);
                    if start_col >= cols {
                        continue;
                    }
                    let end_col = end_col.min(cols);
                    let color = if active_idx == Some(match_idx) {
                        active_search_bg
                    } else {
                        normal_search_bg
                    };
                    window.paint_quad(fill(
                        cell_bounds(
                            origin,
                            PAD_X + start_col as f32 * cell_w,
                            y,
                            (end_col - start_col) as f32 * cell_w,
                            cell_h,
                        ),
                        color,
                    ));
                }
            }
        }

        if let Some((start, end)) = selection {
            if row_idx >= start.0 && row_idx <= end.0 {
                let start_col = if row_idx == start.0 {
                    start.1.min(cols)
                } else {
                    0
                };
                let end_col = if row_idx == end.0 {
                    end.1.min(cols)
                } else {
                    cols
                };
                if end_col > start_col {
                    window.paint_quad(fill(
                        cell_bounds(
                            origin,
                            PAD_X + start_col as f32 * cell_w,
                            y,
                            (end_col - start_col) as f32 * cell_w,
                            cell_h,
                        ),
                        selection_bg,
                    ));
                }
            }
        }

        if let Some((hover_row, hover_start, hover_end)) = hover_link {
            if hover_row == display_row && hover_end > hover_start {
                let start_col = hover_start.min(cols);
                let end_col = hover_end.min(cols);
                if end_col > start_col {
                    let x = PAD_X + start_col as f32 * cell_w;
                    let w = (end_col - start_col) as f32 * cell_w;
                    window.paint_quad(fill(
                        cell_bounds(origin, x, y, w, cell_h),
                        palette.signal().alpha(0.16),
                    ));
                    window.paint_quad(fill(
                        cell_bounds(origin, x, y + cell_h - 1.0, w, 1.0),
                        palette.signal().alpha(0.85),
                    ));
                }
            }
        }

        for segment in &cached.segments {
            let x = PAD_X + segment.start_col as f32 * cell_w;
            let width = segment.cells as f32 * cell_w;
            if !segment.hidden {
                if let Some(block) = segment.block {
                    paint_block_element(
                        window,
                        block,
                        cell_bounds(origin, x, y, width, cell_h),
                        segment.fg,
                    );
                } else if let Some(powerline) = segment.powerline {
                    paint_powerline(
                        window,
                        powerline,
                        cell_bounds(origin, x, y, width, cell_h),
                        segment.fg,
                    );
                } else if segment.is_icon {
                    let allow_cells = icon_allow_cells(
                        segment.spare_cell,
                        cell_in_selection(row_idx, segment.start_col, selection),
                        cell_in_selection(row_idx, segment.start_col.saturating_add(1), selection),
                    );
                    let mask = ContentMask {
                        bounds: cell_bounds(origin, x, y, allow_cells as f32 * cell_w, cell_h),
                    };
                    window.with_content_mask(Some(mask), |window| {
                        let _ = segment.line.paint(
                            point(origin.x + px(x), origin.y + px(y)),
                            px(cell_h),
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    });
                } else {
                    let _ = segment.line.paint(
                        point(origin.x + px(x), origin.y + px(y)),
                        px(cell_h),
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
            }
            draw_text_decorations(
                window,
                segment,
                cell_bounds(origin, x, y, width, cell_h),
                cell_h,
            );
        }
        paint_block_outcome(window, cx, snap, row_idx, abs_line, &metrics, palette);
    }

    if !images.is_empty() {
        draw_terminal_images(
            window, snap, images, &view, origin, cell_w, cell_h, bounds, false,
        );
    }

    if let Some(first) = view.first() {
        let top_abs = match *first {
            TerminalViewRow::Line { abs_line, .. } | TerminalViewRow::Fold { abs_line, .. } => {
                abs_line
            }
        };
        if let Some(block) = snap.blocks.iter().find(|block| {
            block.output.is_some_and(|output| top_abs > output)
                && block.end.is_some_and(|end| top_abs < end)
        }) {
            let metrics = RowMetrics {
                origin,
                y: PAD_Y,
                cols,
                cell_w,
                cell_h,
                font_size,
            };
            paint_sticky_command(window, cx, block, &metrics, palette);
        }
    }

    let cursor_display_row = view_display_row_of_snapshot(&view, snap.cursor_row as usize);
    if snap.cursor_visible && (!focused || cursor_blink_on) {
        if let Some(cursor_display_row) = cursor_display_row {
            let x = PAD_X + snap.cursor_col as f32 * cell_w;
            let y = PAD_Y + cursor_display_row as f32 * cell_h;
            let signal = palette.signal();
            match (focused, snap.cursor_shape) {
                (true, TerminalCursorShape::Block) => {
                    let cursor_row = view_snapshot_row(&view, cursor_display_row);
                    let cell = cursor_row.and_then(|row| {
                        snap.lines
                            .get(row)
                            .and_then(|line| cursor_cell_at(line, snap.cursor_col as usize))
                    });
                    let width_cells = cell.map(|(_, width, _)| width).unwrap_or(1);
                    let cursor_w = cell_w * width_cells as f32;
                    window.paint_quad(fill(cell_bounds(origin, x, y, cursor_w, cell_h), signal));
                    if let Some((ch, _, style)) = cell {
                        if !style.hidden {
                            let cursor_bounds = cell_bounds(origin, x, y, cursor_w, cell_h);
                            if is_block_element(ch) {
                                paint_block_element(window, ch, cursor_bounds, palette.on_accent);
                            } else if is_powerline_char(ch) {
                                paint_powerline(window, ch, cursor_bounds, palette.on_accent);
                            } else {
                                let mut text_font = font(crate::theme::WINDOWS_MONO_FONT);
                                if style.bold {
                                    text_font.weight = FontWeight::BOLD;
                                }
                                if style.italic {
                                    text_font.style = FontStyle::Italic;
                                }
                                let text = ch.to_string();
                                let run = TextRun {
                                    len: text.len(),
                                    font: text_font,
                                    color: palette.on_accent.into(),
                                    background_color: None,
                                    underline: None,
                                    strikethrough: None,
                                };
                                let line = shape_line(window, &text, font_size, &run);
                                let _ = line.paint(
                                    point(origin.x + px(x), origin.y + px(y)),
                                    px(cell_h),
                                    TextAlign::Left,
                                    None,
                                    window,
                                    cx,
                                );
                            }
                        }
                    }
                }
                (false, _) => {
                    window.paint_quad(outline(
                        cell_bounds(origin, x, y, cell_w, cell_h),
                        signal.alpha(0.55),
                        gpui::BorderStyle::default(),
                    ));
                }
                (true, TerminalCursorShape::Underline) => {
                    window.paint_quad(fill(
                        cell_bounds(origin, x, y + cell_h - 2.5, cell_w, 2.5),
                        signal,
                    ));
                }
                (true, TerminalCursorShape::Bar) => {
                    window.paint_quad(fill(
                        cell_bounds(origin, x, y + 1.0, 2.0, cell_h - 2.0),
                        signal,
                    ));
                }
            }
        }
    }

    if focused && !ime_preedit.is_empty() {
        if let Some(cursor_display_row) = cursor_display_row {
            let width_cells = ime_preedit
                .chars()
                .map(|ch| char_display_width(ch).max(1))
                .sum::<usize>()
                .max(1);
            let width = (width_cells as f32 * cell_w).max(cell_w);
            let max_x = f32::from(bounds.size.width) - PAD_X - width;
            let x = (PAD_X + snap.cursor_col as f32 * cell_w)
                .min(max_x)
                .max(0.0);
            let y = PAD_Y + cursor_display_row as f32 * cell_h;
            window.paint_quad(fill(
                cell_bounds(origin, x, y, width, cell_h),
                palette.overlay(),
            ));
            window.paint_quad(fill(
                cell_bounds(origin, x, y + cell_h - 1.0, width, 1.0),
                palette.signal(),
            ));
            let run = TextRun {
                len: ime_preedit.len(),
                font: font(crate::theme::WINDOWS_MONO_FONT),
                color: terminal_fg(palette).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = shape_line(window, ime_preedit, font_size, &run);
            let _ = line.paint(
                point(origin.x + px(x), origin.y + px(y)),
                px(cell_h),
                TextAlign::Left,
                None,
                window,
                cx,
            );
            // 输入法组字光标：紧贴组字串末尾。
            window.paint_quad(fill(
                cell_bounds(origin, x + width, y + 1.0, 2.0, cell_h - 2.0),
                palette.signal(),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(fg: TerminalColor, bg: TerminalColor) -> TerminalStyle {
        TerminalStyle {
            fg,
            bg,
            ..Default::default()
        }
    }

    #[test]
    fn shape_and_icon_classification_matches_terminal_ranges() {
        assert!(is_shape_char('─'));
        assert!(is_shape_char('█'));
        assert!(is_shape_char('\u{e0b0}'));
        assert!(!is_shape_char('A'));
        assert!(is_private_use('\u{e000}'));
        assert!(!is_private_use('中'));
    }

    #[test]
    fn contrast_adjustment_keeps_text_readable() {
        let dark_bg = gpui::rgb(0x111318);
        let low = gpui::rgb(0x1a1c22);
        let fixed = ensure_contrast(low, dark_bg);
        assert!(contrast_ratio(fixed, dark_bg) >= MIN_CONTRAST);
    }

    #[test]
    fn build_segments_groups_narrow_runs_and_anchors_wide_chars() {
        let row = TerminalRowSnapshot {
            runs: vec![arcpi_contract::TerminalRun {
                text: "A中B".to_owned(),
                style: TerminalStyle::default(),
            }],
            wrapped: false,
        };
        let segments = build_segments(&row, 10);
        assert_eq!(segments.len(), 3);
        assert_eq!(segments[0].start_col, 0);
        assert_eq!(segments[0].cells, 1);
        assert_eq!(segments[1].start_col, 1);
        assert_eq!(segments[1].cells, 2);
        assert_eq!(segments[2].start_col, 3);
        assert_eq!(segments[2].cells, 1);
    }

    #[test]
    fn cursor_cell_finds_narrow_and_wide_glyphs() {
        let row = TerminalRowSnapshot {
            runs: vec![arcpi_contract::TerminalRun {
                text: "A中B".to_owned(),
                style: TerminalStyle::default(),
            }],
            wrapped: false,
        };
        assert_eq!(
            cursor_cell_at(&row, 0).map(|(ch, width, _)| (ch, width)),
            Some(('A', 1))
        );
        assert_eq!(
            cursor_cell_at(&row, 1).map(|(ch, width, _)| (ch, width)),
            Some(('中', 2))
        );
        assert_eq!(
            cursor_cell_at(&row, 2).map(|(ch, width, _)| (ch, width)),
            Some(('中', 2))
        );
        assert_eq!(
            cursor_cell_at(&row, 3).map(|(ch, width, _)| (ch, width)),
            Some(('B', 1))
        );
        assert!(cursor_cell_at(&row, 4).is_none());
    }

    #[test]
    fn block_parts_cover_full_and_quadrant_blocks() {
        let mut parts = Vec::new();
        assert!(block_parts('█', |rect, opacity| parts.push((rect, opacity))));
        assert_eq!(parts, vec![([0.0, 0.0, 1.0, 1.0], 1.0)]);

        let mut quadrants = Vec::new();
        assert!(block_parts('▛', |rect, opacity| quadrants.push((rect, opacity))));
        assert_eq!(quadrants.len(), 3);
        assert!(quadrants.contains(&([0.0, 0.0, 0.5, 0.5], 1.0)));
        assert!(quadrants.contains(&([0.5, 0.0, 1.0, 0.5], 1.0)));
        assert!(quadrants.contains(&([0.0, 0.5, 0.5, 1.0], 1.0)));

        let mut shade = Vec::new();
        assert!(block_parts('▒', |rect, opacity| shade.push((rect, opacity))));
        assert_eq!(shade, vec![([0.0, 0.0, 1.0, 1.0], 0.5)]);

        assert!(!block_parts('─', |_, _| {}));
    }

    #[test]
    fn powerline_geometry_matches_winc_span_and_outline_rules() {
        assert_eq!(powerline_filled_span('\u{e0b0}', 0.5), Some((0.0, 1.0)));
        assert_eq!(powerline_filled_span('\u{e0b0}', 0.0), Some((0.0, 0.0)));
        assert_eq!(powerline_filled_span('\u{e0b8}', 0.25), Some((0.0, 0.25)));
        assert!(powerline_filled_span('\u{e0b1}', 0.5).is_none());
        assert_eq!(
            powerline_outline('\u{e0b1}'),
            Some(vec![(0.0, 0.0), (1.0, 0.5), (0.0, 1.0)])
        );
        assert!(powerline_outline('\u{e0b0}').is_none());
        assert!(is_powerline_char('\u{e0b0}'));
        assert!(!is_powerline_char('█'));
    }

    #[test]
    fn terminal_view_folds_block_output_and_maps_rows() {
        let snap = TerminalScreenSnapshot {
            cols: 80,
            rows: 6,
            first_line: 10,
            lines: (0..6).map(|_| TerminalRowSnapshot::default()).collect(),
            blocks: vec![arcpi_contract::TerminalBlock {
                id: 1,
                prompt: 10,
                command: 11,
                output: Some(12),
                end: Some(15),
                exit: Some(0),
                duration_ms: None,
                text: "ls".to_owned(),
                cwd: String::new(),
            }],
            ..Default::default()
        };
        let folded: HashSet<u32> = [1].into_iter().collect();
        let view = build_terminal_view(&snap, &folded);
        assert_eq!(view.len(), 4);
        assert!(matches!(
            view[2],
            TerminalViewRow::Fold {
                block_id: 1,
                hidden: 2,
                ..
            }
        ));
        assert_eq!(view_snapshot_row(&view, 3), Some(5));
        assert_eq!(view_display_row_of_snapshot(&view, 5), Some(3));
    }

    #[test]
    fn block_elements_are_not_grouped_into_text_runs() {
        let row = TerminalRowSnapshot {
            runs: vec![arcpi_contract::TerminalRun {
                text: "▛█".to_owned(),
                style: TerminalStyle::default(),
            }],
            wrapped: false,
        };
        let segments = build_segments(&row, 10);
        assert_eq!(segments.len(), 2);
        assert!(segments.iter().all(|segment| segment.is_block));
        assert_eq!(segments[0].start_col, 0);
        assert_eq!(segments[1].start_col, 1);
    }

    #[test]
    fn bg_spans_merge_adjacent_same_color() {
        let segments = vec![
            CachedSegment {
                start_col: 0,
                cells: 2,
                line: ShapedLine::default(),
                bg: Some(gpui::rgb(0x334455)),
                block: None,
                powerline: None,
                is_icon: false,
                spare_cell: false,
                fg: gpui::rgb(0xffffff),
                underline: TerminalUnderlineStyle::None,
                underline_color: None,
                strike: false,
                hidden: false,
            },
            CachedSegment {
                start_col: 2,
                cells: 3,
                line: ShapedLine::default(),
                bg: Some(gpui::rgb(0x334455)),
                block: None,
                powerline: None,
                is_icon: false,
                spare_cell: false,
                fg: gpui::rgb(0xffffff),
                underline: TerminalUnderlineStyle::None,
                underline_color: None,
                strike: false,
                hidden: false,
            },
            CachedSegment {
                start_col: 5,
                cells: 1,
                line: ShapedLine::default(),
                bg: None,
                block: None,
                powerline: None,
                is_icon: false,
                spare_cell: false,
                fg: gpui::rgb(0xffffff),
                underline: TerminalUnderlineStyle::None,
                underline_color: None,
                strike: false,
                hidden: false,
            },
        ];
        let spans = build_bg_spans(&segments);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].start_col, 0);
        assert_eq!(spans[0].cells, 5);
    }

    #[test]
    fn byte_range_to_cols_handles_wide_chars() {
        let text = "A中B";
        assert_eq!(byte_range_to_cols(text, &(0..1)), (0, 1));
        assert_eq!(byte_range_to_cols(text, &(1..4)), (1, 3));
    }

    #[test]
    fn style_hash_changes_with_ansi_colors() {
        let mut a = DefaultHasher::new();
        hash_style(
            &style(TerminalColor::Indexed(1), TerminalColor::Default),
            &mut a,
        );
        let mut b = DefaultHasher::new();
        hash_style(
            &style(TerminalColor::Indexed(2), TerminalColor::Default),
            &mut b,
        );
        assert_ne!(a.finish(), b.finish());
    }

    #[test]
    fn ascii_fast_path_merges_same_style_runs_and_clamps_cols() {
        let row = TerminalRowSnapshot {
            runs: vec![
                arcpi_contract::TerminalRun {
                    text: "hello ".to_owned(),
                    style: style(TerminalColor::Default, TerminalColor::Default),
                },
                arcpi_contract::TerminalRun {
                    text: "world!".to_owned(),
                    style: style(TerminalColor::Default, TerminalColor::Default),
                },
            ],
            wrapped: false,
        };
        let segments = build_segments(&row, 9);
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].text, "hello wor");
        assert_eq!(segments[0].cells, 9);
        assert!(!is_fast_ascii_run("a\nb"));
        assert!(!is_fast_ascii_run("中文"));
    }

    #[test]
    fn pua_icon_spare_cell_checks_neighbor_space_bg_and_right_edge() {
        // 图标后紧跟同背景空格 -> 允许借宽
        let with_space = TerminalRowSnapshot {
            runs: vec![
                arcpi_contract::TerminalRun {
                    text: "\u{e0a0}".to_owned(),
                    style: style(TerminalColor::Default, TerminalColor::Default),
                },
                arcpi_contract::TerminalRun {
                    text: " branch".to_owned(),
                    style: style(TerminalColor::Default, TerminalColor::Default),
                },
            ],
            wrapped: false,
        };
        let segs = build_segments(&with_space, 10);
        assert!(segs[0].is_icon);
        assert!(segs[0].spare_cell);

        // 图标后紧跟非空格字符 -> 不借宽
        let tight = TerminalRowSnapshot {
            runs: vec![
                arcpi_contract::TerminalRun {
                    text: "\u{e0a0}".to_owned(),
                    style: style(TerminalColor::Default, TerminalColor::Default),
                },
                arcpi_contract::TerminalRun {
                    text: "x".to_owned(),
                    style: style(TerminalColor::Default, TerminalColor::Default),
                },
            ],
            wrapped: false,
        };
        let segs = build_segments(&tight, 10);
        assert!(segs[0].is_icon);
        assert!(!segs[0].spare_cell);

        // 图标后空格背景不同 -> 不借宽
        let diff_bg = TerminalRowSnapshot {
            runs: vec![
                arcpi_contract::TerminalRun {
                    text: "\u{e0a0}".to_owned(),
                    style: style(TerminalColor::Default, TerminalColor::Indexed(4)),
                },
                arcpi_contract::TerminalRun {
                    text: " ".to_owned(),
                    style: style(TerminalColor::Default, TerminalColor::Default),
                },
            ],
            wrapped: false,
        };
        let segs = build_segments(&diff_bg, 10);
        assert!(!segs[0].spare_cell);

        // 图标位于最后一列 -> 不借宽
        let edge = TerminalRowSnapshot {
            runs: vec![arcpi_contract::TerminalRun {
                text: "\u{e0a0}".to_owned(),
                style: style(TerminalColor::Default, TerminalColor::Default),
            }],
            wrapped: false,
        };
        let segs = build_segments(&edge, 1);
        assert!(!segs[0].spare_cell);
    }

    #[test]
    fn icon_allow_cells_protects_selection_boundary() {
        assert_eq!(icon_allow_cells(true, false, false), 2);
        assert_eq!(icon_allow_cells(true, true, true), 2);
        assert_eq!(icon_allow_cells(true, true, false), 1);
        assert_eq!(icon_allow_cells(true, false, true), 1);
        assert_eq!(icon_allow_cells(false, false, false), 1);

        let sel = Some(((2, 3), (2, 4)));
        assert!(cell_in_selection(2, 3, sel));
        assert!(!cell_in_selection(2, 4, sel));
    }
}
