//! 单 Canvas 终端网格渲染：背景 / 文本 / 光标 / IME 四层绘制与行级整形缓存。
//!
//! 与 `terminal_pty` 的分工：
//! - `terminal_pty` 负责命中测试、选区、搜索、链接、SGR 鼠标与键位编码；
//! - 本模块只负责把 `TerminalScreenSnapshot` 画到一个 `gpui::canvas` 上。
//!
//! 所有位置都以同一组 `(cell_w, cell_h)` 和 `(origin + PAD)` 为基准，宽字符按列锚定，
//! 避免逐行 `div`/`StyledText` 在中英文混排时产生整行偏移。

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

use arcpi_contract::{
    TerminalColor, TerminalCursorShape, TerminalRowSnapshot, TerminalScreenSnapshot, TerminalStyle,
};
use gpui::{
    fill, font, outline, point, px, size, App, Bounds, FontStyle, FontWeight, Pixels, Rgba,
    ShapedLine, SharedString, TextAlign, TextRun, UnderlineStyle, Window,
};

use crate::theme::FmPalette;

use super::terminal_pty::{
    char_display_width, find_search_matches, normalize_selection, resolve_terminal_color, PAD_X,
    PAD_Y,
};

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

/// 盒绘 / 方块 / Powerline 拼接字符：保持原始字色，不做对比度偏移。
pub(crate) fn is_shape_char(ch: char) -> bool {
    matches!(ch as u32, 0x2500..=0x259f | 0xe0b0..=0xe0d7)
}

/// 方块元素 U+2580–259F：由渲染器拆成矩形绘制（对齐 Winc `grid.rs::draw_block_element`）。
pub(crate) fn is_block_element(ch: char) -> bool {
    matches!(ch as u32, 0x2580..=0x259f)
}

/// Nerd Font 等私有区图标：不参与对比度偏移，避免破坏图标原始观感。
pub(crate) fn is_private_use(ch: char) -> bool {
    matches!(ch as u32, 0xe000..=0xf8ff | 0xf0000..=0xffffd | 0x100000..=0x10fffd)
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

fn resolve_fg(color: TerminalColor, palette: &FmPalette) -> Rgba {
    if color == TerminalColor::Default {
        terminal_fg(palette)
    } else {
        resolve_terminal_color(color, true, palette)
    }
}

fn resolve_bg(color: TerminalColor, palette: &FmPalette) -> Rgba {
    if color == TerminalColor::Default {
        terminal_bg(palette)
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
}

struct CachedSegment {
    start_col: usize,
    cells: usize,
    line: ShapedLine,
    bg: Option<Rgba>,
    /// 方块元素（U+2580–259F）直接画矩形，不用字体字形，避免相邻行/列露出底色。
    block: Option<char>,
    fg: Rgba,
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
}

impl TerminalRowCache {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    fn sync(&mut self, font_size: f32, palette: &FmPalette) {
        let bits = font_size.to_bits();
        let theme_key = u32::from(palette.surface()) ^ u32::from(palette.text()).rotate_left(13);
        if bits != self.font_size_bits || theme_key != self.theme_key {
            self.rows.clear();
            self.font_size_bits = bits;
            self.theme_key = theme_key;
        }
    }

    fn row(
        &mut self,
        row_idx: usize,
        row: &TerminalRowSnapshot,
        cols: usize,
        font_size: f32,
        palette: &FmPalette,
        window: &Window,
    ) -> &CachedRow {
        let pending = build_segments(row, cols);
        let mut hasher = DefaultHasher::new();
        font_size.to_bits().hash(&mut hasher);
        self.theme_key.hash(&mut hasher);
        for segment in &pending {
            segment.start_col.hash(&mut hasher);
            segment.cells.hash(&mut hasher);
            segment.text.hash(&mut hasher);
            hash_style(&segment.style, &mut hasher);
            segment.is_shape.hash(&mut hasher);
            segment.is_icon.hash(&mut hasher);
            segment.is_block.hash(&mut hasher);
        }
        let hash = hasher.finish();
        let stale = self
            .rows
            .get(&row_idx)
            .is_none_or(|cached| cached.hash != hash);
        if stale {
            let segments = pending
                .into_iter()
                .map(|segment| shape_segment(segment, font_size, palette, window))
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
        for (ch, width) in arcpi_pty::width::cells(&run.text) {
            if ch == '\n' || ch == '\r' {
                continue;
            }
            if col >= cols {
                break;
            }
            let is_shape = is_shape_char(ch);
            let is_icon = is_private_use(ch);
            let is_block = is_block_element(ch);
            let same_run = pending.as_ref().is_some_and(|segment| {
                segment.style == run.style
                    && segment.is_shape == is_shape
                    && segment.is_icon == is_icon
                    && segment.is_block == is_block
                    && !is_block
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
    out
}

fn shape_segment(
    segment: PendingSegment,
    font_size: f32,
    palette: &FmPalette,
    window: &Window,
) -> CachedSegment {
    let (mut fg, bg) = if segment.style.inverse {
        // 反色时默认前景/背景要互换：默认背景变成前景（深底），默认前景变成背景（亮块）。
        let fg = if segment.style.bg == TerminalColor::Default {
            terminal_bg(palette)
        } else {
            resolve_terminal_color(segment.style.bg, false, palette)
        };
        let bg = if segment.style.fg == TerminalColor::Default {
            terminal_fg(palette)
        } else {
            resolve_terminal_color(segment.style.fg, true, palette)
        };
        (fg, bg)
    } else {
        (
            resolve_fg(segment.style.fg, palette),
            resolve_bg(segment.style.bg, palette),
        )
    };
    if !segment.is_shape && !segment.is_icon {
        fg = ensure_contrast(fg, bg);
    }
    if segment.style.dim {
        fg = fg.alpha(0.65);
    }

    let base_bg = terminal_bg(palette);
    let bg = (bg != base_bg).then_some(bg);
    if segment.is_block {
        return CachedSegment {
            start_col: segment.start_col,
            cells: segment.cells,
            line: ShapedLine::default(),
            bg,
            block: segment.text.chars().next(),
            fg,
        };
    }

    let mut text_font = font(crate::theme::WINDOWS_MONO_FONT);
    if segment.style.bold {
        text_font.weight = FontWeight::BOLD;
    }
    if segment.style.italic {
        text_font.style = FontStyle::Italic;
    }
    let underline = segment.style.underline.then(|| UnderlineStyle {
        thickness: px(1.0),
        color: Some(fg.into()),
        wavy: false,
    });
    let run = TextRun {
        len: segment.text.len(),
        font: text_font,
        color: fg.into(),
        background_color: None,
        underline,
        strikethrough: None,
    };
    let line = shape_line(window, &segment.text, font_size, &run);
    CachedSegment {
        start_col: segment.start_col,
        cells: segment.cells,
        line,
        bg,
        block: None,
        fg,
    }
}

fn shape_line(window: &Window, text: &str, font_size: f32, run: &TextRun) -> ShapedLine {
    // 终端行内通常没有换行；这里再兜底一次，避免 shape_line 的 debug 断言被异常快照触发。
    let text = text.replace(['\n', '\r'], " ");
    window.text_system().shape_line(
        SharedString::from(text),
        px(font_size),
        std::slice::from_ref(run),
        None,
    )
}

/// 把方块元素（U+2580–259F）拆成矩形，依次交给 `part`；其他字符返回假。
///
/// 对齐 Winc `grid.rs::block_parts`：每个矩形是占格子的比例（左，上，右，下）和不透明度。
/// 浅、中、深阴影的不透明度取 Unicode 字符表标注的 25%、50%、75%。
fn block_parts(c: char, mut part: impl FnMut([f32; 4], f32)) -> bool {
    const UPPER_LEFT: [f32; 4] = [0.0, 0.0, 0.5, 0.5];
    const UPPER_RIGHT: [f32; 4] = [0.5, 0.0, 1.0, 0.5];
    const LOWER_LEFT: [f32; 4] = [0.0, 0.5, 0.5, 1.0];
    const LOWER_RIGHT: [f32; 4] = [0.5, 0.5, 1.0, 1.0];
    const FULL: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
    let eighths = |n: u32| n as f32 / 8.0;
    let code = u32::from(c);
    let quadrants: &[[f32; 4]] = match c {
        '\u{2580}' => &[[0.0, 0.0, 1.0, 0.5]],
        '\u{2581}'..='\u{2588}' => {
            part([0.0, 1.0 - eighths(code - 0x2580), 1.0, 1.0], 1.0);
            return true;
        }
        '\u{2589}'..='\u{258F}' => {
            part([0.0, 0.0, eighths(0x2590 - code), 1.0], 1.0);
            return true;
        }
        '\u{2590}' => &[[0.5, 0.0, 1.0, 1.0]],
        '\u{2591}'..='\u{2593}' => {
            part(FULL, (code - 0x2590) as f32 * 0.25);
            return true;
        }
        '\u{2594}' => &[[0.0, 0.0, 1.0, 0.125]],
        '\u{2595}' => &[[0.875, 0.0, 1.0, 1.0]],
        '\u{2596}' => &[LOWER_LEFT],
        '\u{2597}' => &[LOWER_RIGHT],
        '\u{2598}' => &[UPPER_LEFT],
        '\u{2599}' => &[UPPER_LEFT, LOWER_LEFT, LOWER_RIGHT],
        '\u{259A}' => &[UPPER_LEFT, LOWER_RIGHT],
        '\u{259B}' => &[UPPER_LEFT, UPPER_RIGHT, LOWER_LEFT],
        '\u{259C}' => &[UPPER_LEFT, UPPER_RIGHT, LOWER_RIGHT],
        '\u{259D}' => &[UPPER_RIGHT],
        '\u{259E}' => &[UPPER_RIGHT, LOWER_LEFT],
        '\u{259F}' => &[UPPER_RIGHT, LOWER_LEFT, LOWER_RIGHT],
        _ => return false,
    };
    for &quadrant in quadrants {
        part(quadrant, 1.0);
    }
    true
}

/// 在格子 `at` 内绘制方块元素：相邻格/行之间没有缝隙，避免字体字形高度不足露出底色。
fn paint_block_element(window: &mut Window, c: char, at: Bounds<Pixels>, color: Rgba) {
    let width = f32::from(at.size.width);
    let height = f32::from(at.size.height);
    let origin = at.origin;
    block_parts(c, |[left, top, right, bottom], opacity| {
        let rect = Bounds::new(
            point(origin.x + px(left * width), origin.y + px(top * height)),
            size(px((right - left) * width), px((bottom - top) * height)),
        );
        window.paint_quad(fill(rect, color.alpha(color.a * opacity)));
    });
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

fn cell_bounds(origin: gpui::Point<Pixels>, x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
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
    pub search_match_idx: usize,
    pub ime_preedit: &'a str,
    pub font_size: f32,
    pub cell_w: f32,
    pub cell_h: f32,
    pub palette: &'a FmPalette,
    pub cache: &'a Rc<RefCell<TerminalRowCache>>,
    pub bounds: Bounds<Pixels>,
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
        search_match_idx,
        ime_preedit,
        font_size,
        cell_w,
        cell_h,
        palette,
        cache,
        bounds,
    } = props;
    let cols = snap.cols.max(1) as usize;
    let rows = snap.rows.max(1) as usize;
    let origin = bounds.origin;
    let base_bg = terminal_bg(palette);
    window.paint_quad(fill(bounds, base_bg));

    let matches = find_search_matches(snap, search_query);
    let active_idx = if matches.is_empty() {
        0
    } else {
        search_match_idx % matches.len()
    };
    let normal_search_bg = gpui::rgb(0xf59e0b).alpha(0.32);
    let active_search_bg = palette.signal().alpha(0.55);
    let selection_bg = palette.selection();
    let selection = selection.map(normalize_selection).filter(|(a, b)| a != b);

    let mut cache = cache.borrow_mut();
    cache.sync(font_size, palette);

    for (row_idx, row) in snap.lines.iter().take(rows).enumerate() {
        let y = PAD_Y + row_idx as f32 * cell_h;
        let cached = cache.row(row_idx, row, cols, font_size, palette, window);

        for span in &cached.bg_spans {
            let x = PAD_X + span.start_col as f32 * cell_w;
            window.paint_quad(fill(
                cell_bounds(origin, x, y, span.cells as f32 * cell_w, cell_h),
                span.color,
            ));
        }

        if !matches.is_empty() {
            let text = row_text(row);
            for (match_idx, (match_row, range)) in matches.iter().enumerate() {
                if *match_row != row_idx {
                    continue;
                }
                let (start_col, end_col) = byte_range_to_cols(&text, range);
                if start_col >= cols {
                    continue;
                }
                let end_col = end_col.min(cols);
                let color = if match_idx == active_idx {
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

        for segment in &cached.segments {
            let x = PAD_X + segment.start_col as f32 * cell_w;
            if let Some(block) = segment.block {
                paint_block_element(
                    window,
                    block,
                    cell_bounds(origin, x, y, segment.cells as f32 * cell_w, cell_h),
                    segment.fg,
                );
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
    }

    if snap.cursor_visible {
        let x = PAD_X + snap.cursor_col as f32 * cell_w;
        let y = PAD_Y + snap.cursor_row as f32 * cell_h;
        let signal = palette.signal();
        match (focused, snap.cursor_shape) {
            (true, TerminalCursorShape::Block) => {
                window.paint_quad(fill(
                    cell_bounds(origin, x, y, cell_w, cell_h),
                    signal.alpha(0.42),
                ));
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

    if focused && !ime_preedit.is_empty() {
        let width_cells = ime_preedit
            .chars()
            .map(|ch| char_display_width(ch).max(1))
            .sum::<usize>()
            .max(1);
        let x = PAD_X + snap.cursor_col as f32 * cell_w;
        let y = PAD_Y + snap.cursor_row as f32 * cell_h;
        window.paint_quad(fill(
            cell_bounds(
                origin,
                x,
                y,
                (width_cells as f32 * cell_w).max(cell_w),
                cell_h,
            ),
            palette.overlay(),
        ));
        window.paint_quad(fill(
            cell_bounds(
                origin,
                x,
                y + cell_h - 1.0,
                (width_cells as f32 * cell_w).max(cell_w),
                1.0,
            ),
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
                fg: gpui::rgb(0xffffff),
            },
            CachedSegment {
                start_col: 2,
                cells: 3,
                line: ShapedLine::default(),
                bg: Some(gpui::rgb(0x334455)),
                block: None,
                fg: gpui::rgb(0xffffff),
            },
            CachedSegment {
                start_col: 5,
                cells: 1,
                line: ShapedLine::default(),
                bg: None,
                block: None,
                fg: gpui::rgb(0xffffff),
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
}
