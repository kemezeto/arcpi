use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{canvas, div, point, prelude::*, px, Context, Font, SharedString, TextRun, Window};

use crate::components::blinking_caret;
use crate::theme::{FmPalette, FS_14, H_CTL, R_8, S_12};

/// `TextFieldState::render_box*` 所需的宿主视图最小回调接口（解耦具体业务 Shell）。
pub trait TextFieldHost: 'static {
    fn clear_text_menu(&mut self);
    fn focus_text_field(&mut self, focus_idx: usize);
    fn active_text_field_mut(&mut self) -> Option<&mut TextFieldState>;
    fn open_text_menu(&mut self, x: f32, y: f32);
}

/// 将 UTF-16 偏移（Windows IME / TSF 坐标系）安全换算为 UTF-8 字节偏移。
pub fn utf16_to_utf8_offset(text: &str, utf16_offset: usize) -> usize {
    let mut u16_count = 0usize;
    for (byte_idx, ch) in text.char_indices() {
        if u16_count >= utf16_offset {
            return byte_idx;
        }
        u16_count += ch.len_utf16();
    }
    text.len()
}

/// 将 UTF-8 字节偏移安全换算为 UTF-16 偏移。
pub fn utf8_to_utf16_offset(text: &str, utf8_offset: usize) -> usize {
    let clamped = utf8_offset.min(text.len());
    text.get(..clamped).map_or_else(
        || text.encode_utf16().count(),
        |slice| slice.encode_utf16().count(),
    )
}

/// 将 UTF-16 区间转换为合法的 UTF-8 字节区间（自动钳制并保证起止有序）。
pub fn utf16_range_to_utf8(text: &str, range_utf16: Range<usize>) -> Range<usize> {
    let start = utf16_to_utf8_offset(text, range_utf16.start);
    let end = utf16_to_utf8_offset(text, range_utf16.end);
    if start <= end {
        start..end
    } else {
        end..start
    }
}

/// 文本输入区域布局信息（窗口逻辑像素，由渲染时 canvas 回填）。
#[derive(Debug, Clone, Copy, Default)]
pub struct FieldLayout {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    pub font_size: f32,
    pub line_height: f32,
    pub scroll_x: f32,
}

pub fn line_height_for(font_size: f32) -> f32 {
    (font_size * 1.45).round()
}

fn sanitize_text(raw: &str, multiline: bool) -> String {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    if multiline {
        normalized
            .chars()
            .filter(|c| !c.is_control() || *c == '\n' || *c == '\t' || *c == ' ')
            .map(|c| if c == '\t' { ' ' } else { c })
            .collect()
    } else {
        normalized
            .chars()
            .map(|c| if c == '\n' || c == '\t' { ' ' } else { c })
            .filter(|c| !c.is_control() || *c == ' ')
            .collect()
    }
}

pub fn clamp_boundary(text: &str, idx: usize) -> usize {
    let mut i = idx.min(text.len());
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn next_boundary(text: &str, idx: usize) -> usize {
    let i = clamp_boundary(text, idx);
    if i >= text.len() {
        return text.len();
    }
    let len = text[i..].chars().next().map(char::len_utf8).unwrap_or(0);
    i + len
}

fn is_regional_indicator(ch: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&ch)
}

fn is_extend_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0300..=0x036F
            | 0x0483..=0x0489
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE00..=0xFE0F
            | 0xFE20..=0xFE2F
            | 0x1F3FB..=0x1F3FF
            | 0xE0020..=0xE007F
            | 0xE0100..=0xE01EF
    ) || ch == '\u{200D}'
        || ch == '\u{20E3}'
}

/// 计算从 `idx` 开始的下一个字素簇边界（支持组合音标、ZWJ、肤色修饰、国旗）。
fn next_grapheme_boundary(text: &str, idx: usize) -> usize {
    let i = clamp_boundary(text, idx);
    if i >= text.len() {
        return text.len();
    }
    let first_end = next_boundary(text, i);
    let first = text[i..first_end].chars().next().unwrap_or('\0');
    let mut end = first_end;
    if is_regional_indicator(first) {
        if let Some(second) = text[end..].chars().next() {
            if is_regional_indicator(second) {
                return next_boundary(text, end);
            }
        }
    }
    while end < text.len() {
        let next_end = next_boundary(text, end);
        let ch = text[end..next_end].chars().next().unwrap_or('\0');
        if ch == '\u{200D}' {
            end = next_end;
            if end < text.len() {
                end = next_boundary(text, end);
            }
            continue;
        }
        if is_extend_char(ch) {
            end = next_end;
            continue;
        }
        break;
    }
    end
}

fn prev_grapheme_boundary(text: &str, idx: usize) -> usize {
    let target = clamp_boundary(text, idx);
    if target == 0 {
        return 0;
    }
    let mut last = 0usize;
    let mut cur = 0usize;
    while cur < target {
        last = cur;
        cur = next_grapheme_boundary(text, cur);
    }
    last
}

fn snap_grapheme_start(text: &str, idx: usize) -> usize {
    let i = clamp_boundary(text, idx);
    if i == 0 || i >= text.len() {
        return i;
    }
    let mut cur = 0usize;
    while cur < i {
        let next = next_grapheme_boundary(text, cur);
        if next > i {
            return cur;
        }
        cur = next;
    }
    i
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextClass {
    Whitespace,
    Word,
    Other,
}

fn char_class(ch: char) -> TextClass {
    if ch.is_whitespace() {
        TextClass::Whitespace
    } else if ch.is_alphanumeric() || ch == '_' {
        TextClass::Word
    } else {
        TextClass::Other
    }
}

fn prev_word_boundary(text: &str, idx: usize) -> usize {
    let mut i = snap_grapheme_start(text, idx);
    while i > 0 {
        let prev = prev_grapheme_boundary(text, i);
        let ch = text[prev..i].chars().next().unwrap_or(' ');
        if char_class(ch) == TextClass::Whitespace {
            i = prev;
        } else {
            break;
        }
    }
    if i == 0 {
        return 0;
    }
    let target_class = char_class(text[..i].chars().next_back().unwrap_or(' '));
    while i > 0 {
        let prev = prev_grapheme_boundary(text, i);
        let ch = text[prev..i].chars().next().unwrap_or(' ');
        if char_class(ch) == target_class {
            i = prev;
        } else {
            break;
        }
    }
    i
}

fn next_word_boundary(text: &str, idx: usize) -> usize {
    let mut i = snap_grapheme_start(text, idx);
    while i < text.len() {
        let next = next_grapheme_boundary(text, i);
        let ch = text[i..next].chars().next().unwrap_or(' ');
        if char_class(ch) == TextClass::Whitespace {
            i = next;
        } else {
            break;
        }
    }
    if i >= text.len() {
        return text.len();
    }
    let target_class = char_class(text[i..].chars().next().unwrap_or(' '));
    while i < text.len() {
        let next = next_grapheme_boundary(text, i);
        let ch = text[i..next].chars().next().unwrap_or(' ');
        if char_class(ch) == target_class {
            i = next;
        } else {
            break;
        }
    }
    i
}

fn ui_text_font() -> Font {
    let mut font = gpui::font(crate::theme::WINDOWS_UI_FONT);
    font.features = crate::theme::ui_font_features();
    font
}

fn mono_text_font() -> Font {
    gpui::font(crate::theme::WINDOWS_MONO_FONT)
}

fn mono_text_run(len: usize) -> TextRun {
    TextRun {
        len,
        font: mono_text_font(),
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    }
}

fn text_run(len: usize) -> TextRun {
    TextRun {
        len,
        font: ui_text_font(),
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    }
}

/// 通过 GPUI 文本系统对等宽文本整形（用于终端输出选区命中测试）。
pub fn shape_mono_text(
    window: &Window,
    text: &str,
    font_size_px: f32,
    wrap_width: Option<f32>,
) -> Vec<gpui::WrappedLine> {
    if text.is_empty() {
        return Vec::new();
    }
    window
        .text_system()
        .shape_text(
            SharedString::from(text.to_owned()),
            px(font_size_px),
            &[mono_text_run(text.len())],
            wrap_width.map(px),
            None,
        )
        .unwrap_or_default()
        .into_iter()
        .collect()
}

/// 通过 GPUI 文本系统对输入文本整形（自动处理显式换行与折行）。
pub fn shape_field_text(
    window: &Window,
    text: &str,
    font_size_px: f32,
    wrap_width: Option<f32>,
) -> Vec<gpui::WrappedLine> {
    if text.is_empty() {
        return Vec::new();
    }
    window
        .text_system()
        .shape_text(
            SharedString::from(text.to_owned()),
            px(font_size_px),
            &[text_run(text.len())],
            wrap_width.map(px),
            None,
        )
        .unwrap_or_default()
        .into_iter()
        .collect()
}

/// 光标在已排版文本行内的位置（相对文本区域左上角，未减横向滚动）。
fn caret_local_point_in_lines(
    text: &str,
    lines: &[gpui::WrappedLine],
    byte: usize,
    line_height: f32,
) -> (f32, f32) {
    if text.is_empty() || lines.is_empty() {
        return (0.0, 0.0);
    }
    let byte = clamp_boundary(text, byte);
    let mut line_top = 0.0f32;
    let mut line_start = 0usize;
    for (idx, line) in lines.iter().enumerate() {
        let line_len = line.len();
        let line_end = line_start + line_len;
        let is_last = idx + 1 == lines.len();
        if byte <= line_end || is_last {
            let local = byte.saturating_sub(line_start).min(line_len);
            let p = line
                .position_for_index(local, px(line_height))
                .unwrap_or_else(|| point(px(0.0), px(0.0)));
            return (f32::from(p.x), line_top + f32::from(p.y));
        }
        let visual_lines = line.wrap_boundaries().len() + 1;
        line_top += line_height * visual_lines as f32;
        line_start = line_end + 1;
    }
    (0.0, 0.0)
}

/// 光标在文本坐标系内的位置（相对文本区域左上角，未减横向滚动）。
fn caret_local_point(
    window: &Window,
    field: &TextFieldState,
    byte: usize,
    font_size: f32,
    line_height: f32,
    wrap_width: Option<f32>,
) -> (f32, f32) {
    let text = field.value.as_str();
    if text.is_empty() {
        return (0.0, 0.0);
    }
    let lines = shape_field_text(window, text, font_size, wrap_width);
    caret_local_point_in_lines(text, &lines, byte, line_height)
}

fn line_visual_end(line: &gpui::WrappedLine, local_start: usize, line_height: f32) -> usize {
    let Some(y0) = line
        .position_for_index(local_start, px(line_height))
        .map(|p| f32::from(p.y))
    else {
        return line.len();
    };
    let text = line.text.as_ref();
    let mut cur = local_start;
    let mut last_same = local_start;
    while cur < line.len() {
        let ch_len = text
            .get(cur..)
            .and_then(|s| s.chars().next())
            .map(char::len_utf8)
            .unwrap_or(1);
        let next = (cur + ch_len).min(line.len());
        let y = line
            .position_for_index(next, px(line_height))
            .map(|p| f32::from(p.y))
            .unwrap_or(y0);
        if (y - y0).abs() > 0.5 {
            break;
        }
        last_same = next;
        cur = next;
    }
    last_same.max(local_start)
}

/// 根据窗口文本系统测量结果，将输入框内 x 坐标换算为 UTF-8 字节光标位置。
pub fn caret_byte_for_x(window: &Window, text: &str, x_px: f32, font_size_px: f32) -> usize {
    if text.is_empty() {
        return 0;
    }
    let line_height = line_height_for(font_size_px);
    let lines = shape_field_text(window, text, font_size_px, None);
    let Some(line) = lines.first() else {
        return 0;
    };
    let idx = match line.closest_index_for_position(
        point(px(x_px.max(0.0)), px(line_height * 0.5)),
        px(line_height),
    ) {
        Ok(i) | Err(i) => i,
    };
    snap_grapheme_start(text, idx.min(text.len()))
}

/// 渲染非空输入文本：文本保持单个连续元素，选区/预编辑/光标以绝对定位叠加。
pub fn render_field_text_content(
    field: &TextFieldState,
    palette: &FmPalette,
    focused: bool,
    caret_id: &'static str,
    caret_height: f32,
    font_size_px: f32,
    window: &Window,
) -> gpui::AnyElement {
    render_field_text_content_shared(
        field,
        palette,
        focused,
        SharedString::from(caret_id),
        caret_height,
        font_size_px,
        window,
    )
}

fn render_field_text_content_shared(
    field: &TextFieldState,
    palette: &FmPalette,
    focused: bool,
    caret_id: SharedString,
    caret_height: f32,
    font_size_px: f32,
    window: &Window,
) -> gpui::AnyElement {
    let value = field.value.as_str();
    if value.is_empty() {
        return div().into_any_element();
    }
    let line_height = line_height_for(font_size_px);
    field.prepare_layout(font_size_px);
    let layout_info = field.layout.get().unwrap_or_default();
    let width = if layout_info.width > 1.0 {
        layout_info.width
    } else {
        0.0
    };
    let wrap_width = if field.multiline && width > 1.0 {
        Some(width)
    } else {
        None
    };
    let lines = shape_field_text(window, value, font_size_px, wrap_width);
    let (caret_x_raw, caret_y) =
        caret_local_point_in_lines(value, &lines, field.cursor, line_height);
    let mut scroll_x = if field.multiline {
        0.0
    } else {
        layout_info.scroll_x
    };
    if !field.multiline && width > 1.0 {
        let text_width = lines.first().map(|l| f32::from(l.width())).unwrap_or(0.0);
        let margin = 8.0;
        if caret_x_raw + margin > scroll_x + width {
            scroll_x = (caret_x_raw + margin - width).min((text_width - width + margin).max(0.0));
        }
        if caret_x_raw < scroll_x + 2.0 {
            scroll_x = (caret_x_raw - 2.0).max(0.0);
        }
        scroll_x = scroll_x.clamp(0.0, (text_width - width + margin).max(0.0));
    }
    let mut info = layout_info;
    info.font_size = font_size_px;
    info.line_height = line_height;
    info.scroll_x = scroll_x;
    field.layout.set(Some(info));

    let caret_screen_x = layout_info.left + caret_x_raw - scroll_x;
    let caret_screen_y = layout_info.top + caret_y + (line_height - caret_height) * 0.5;
    field.ime_caret.set(Some([
        caret_screen_x,
        caret_screen_y,
        1.5,
        line_height.max(caret_height),
    ]));

    let make_rects = |range: Range<usize>, color: gpui::Rgba| -> Vec<gpui::AnyElement> {
        let mut rects = Vec::new();
        if range.start >= range.end {
            return rects;
        }
        let mut line_top = 0.0f32;
        let mut line_start = 0usize;
        for line in lines.iter() {
            let line_len = line.len();
            let line_end = line_start + line_len;
            let seg_start = range.start.max(line_start);
            let seg_end = range.end.min(line_end);
            if seg_start < seg_end {
                let mut local = seg_start - line_start;
                let local_end = seg_end - line_start;
                while local < local_end {
                    let visual_end = line_visual_end(line, local, line_height).min(local_end);
                    let p0 = line
                        .position_for_index(local, px(line_height))
                        .unwrap_or_else(|| point(px(0.0), px(0.0)));
                    let p1 = line
                        .position_for_index(visual_end, px(line_height))
                        .unwrap_or_else(|| point(px(0.0), px(0.0)));
                    let x0 = f32::from(p0.x);
                    let x1 = f32::from(p1.x).max(x0 + 1.0);
                    let y = line_top + f32::from(p0.y);
                    rects.push(
                        div()
                            .absolute()
                            .left(px(x0))
                            .top(px(y + 1.0))
                            .h(px((line_height - 2.0).max(12.0)))
                            .w(px(x1 - x0))
                            .rounded(px(2.0))
                            .bg(color)
                            .into_any_element(),
                    );
                    if visual_end <= local {
                        break;
                    }
                    local = visual_end;
                }
            }
            let visual_lines = line.wrap_boundaries().len() + 1;
            line_top += line_height * visual_lines as f32;
            line_start = line_end + 1;
        }
        rects
    };

    let mut inner = div().relative().w_full().min_w_0();
    if let Some(marked) = field.marked_range.clone() {
        let start = clamp_boundary(value, marked.start);
        let end = clamp_boundary(value, marked.end);
        for rect in make_rects(start..end, palette.wash_strong()) {
            inner = inner.child(rect);
        }
    }
    let sel = field.selection_bytes();
    if sel.start < sel.end {
        for rect in make_rects(sel, palette.selection()) {
            inner = inner.child(rect);
        }
    }
    inner = inner.child(
        div()
            .w_full()
            .min_w_0()
            .font(ui_text_font())
            .line_height(px(line_height))
            .text_color(palette.text())
            .child(SharedString::from(value.to_owned())),
    );
    if focused {
        inner = inner.child(
            div()
                .absolute()
                .left(px(caret_x_raw - 0.75))
                .top(px(caret_y + (line_height - caret_height) * 0.5))
                .child(blinking_caret(caret_id, caret_height, palette.signal())),
        );
    }
    div()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .child(inner.left(px(-scroll_x)))
        .into_any_element()
}

#[derive(Debug, Clone)]
struct TextSnapshot {
    value: String,
    cursor: usize,
    anchor: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditGroup {
    Typing,
    DeleteBack,
    DeleteForward,
    Other,
}

/// 轻量文本输入状态：多行/折行排版、IME 预编辑、字素簇移动、选区、
/// 合并撤销、鼠标点击/拖动框选、横向滚动与快捷编辑。
#[derive(Debug, Clone)]
pub struct TextFieldState {
    pub value: String,
    pub placeholder: SharedString,
    pub marked_range: Option<Range<usize>>,
    pub cursor: usize,
    pub anchor: usize,
    pub dragging: bool,
    pub multiline: bool,
    pub max_chars: Option<usize>,
    pub layout: Rc<Cell<Option<FieldLayout>>>,
    ime_caret: Rc<Cell<Option<[f32; 4]>>>,
    undo_stack: Vec<TextSnapshot>,
    redo_stack: Vec<TextSnapshot>,
    last_edit: Option<EditGroup>,
}

impl Default for TextFieldState {
    fn default() -> Self {
        Self {
            value: String::new(),
            placeholder: SharedString::default(),
            marked_range: None,
            cursor: 0,
            anchor: 0,
            dragging: false,
            multiline: false,
            max_chars: None,
            layout: Rc::new(Cell::new(None)),
            ime_caret: Rc::new(Cell::new(None)),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_edit: None,
        }
    }
}

impl TextFieldState {
    pub fn new(placeholder: impl Into<SharedString>) -> Self {
        Self {
            placeholder: placeholder.into(),
            ..Self::default()
        }
    }

    pub fn new_multiline(placeholder: impl Into<SharedString>) -> Self {
        Self {
            placeholder: placeholder.into(),
            multiline: true,
            ..Self::default()
        }
    }

    pub fn set_max_chars(&mut self, max: usize) {
        self.max_chars = Some(max);
    }

    pub fn set_value(&mut self, value: impl Into<String>) {
        let mut text = value.into();
        if let Some(max) = self.max_chars {
            text = text.chars().take(max).collect();
        }
        self.value = text;
        self.cursor = self.value.len();
        self.anchor = self.cursor;
        self.marked_range = None;
        self.dragging = false;
        self.last_edit = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    pub fn append_text(&mut self, text: &str) {
        self.focus_end();
        self.last_edit = None;
        self.replace_text_in_range(None, text);
    }

    pub fn insert_newline(&mut self) {
        if self.multiline {
            self.last_edit = None;
            self.push_undo();
            let range = self.selection_bytes();
            self.insert_replacing_inner(range, "\n");
            self.last_edit = Some(EditGroup::Other);
        }
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.value.len();
        self.marked_range = None;
        self.last_edit = None;
    }

    fn snapshot(&self) -> TextSnapshot {
        TextSnapshot {
            value: self.value.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
        }
    }

    fn push_undo(&mut self) {
        if self.undo_stack.len() >= 200 {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
        self.redo_stack.clear();
    }

    fn begin_edit(&mut self, group: EditGroup) {
        let coalesce = matches!(
            (self.last_edit, group),
            (Some(EditGroup::Typing), EditGroup::Typing)
                | (Some(EditGroup::DeleteBack), EditGroup::DeleteBack)
                | (Some(EditGroup::DeleteForward), EditGroup::DeleteForward)
        );
        if !coalesce {
            self.push_undo();
        }
        self.last_edit = Some(group);
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        let current = self.snapshot();
        self.redo_stack.push(current);
        self.restore(prev);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let current = self.snapshot();
        self.undo_stack.push(current);
        self.restore(next);
        true
    }

    fn restore(&mut self, snap: TextSnapshot) {
        self.value = snap.value;
        self.cursor = snap.cursor;
        self.anchor = snap.anchor;
        self.marked_range = None;
        self.last_edit = None;
        self.clamp_caret();
    }

    pub fn apply_keystroke(&mut self, key: &str, key_char: Option<&str>, ctrl: bool, alt: bool) {
        if ctrl || alt {
            return;
        }
        if key == "backspace" {
            self.backspace();
            return;
        }
        if let Some(ch) = key_char {
            let clean = sanitize_text(ch, self.multiline);
            if !clean.is_empty() {
                self.replace_text_in_range(None, &clean);
            }
        }
    }

    pub fn apply_ime_keystroke(&mut self, key: &str, ctrl: bool, alt: bool) {
        if ctrl || alt {
            return;
        }
        if key == "backspace" {
            self.backspace();
        }
    }

    pub fn selection_bytes(&self) -> Range<usize> {
        let start = clamp_boundary(&self.value, self.anchor.min(self.cursor));
        let end = clamp_boundary(&self.value, self.anchor.max(self.cursor));
        start..end
    }

    pub fn has_selection(&self) -> bool {
        let range = self.selection_bytes();
        range.start < range.end
    }

    pub fn selected_text(&self) -> Option<&str> {
        let range = self.selection_bytes();
        (range.start < range.end).then(|| &self.value[range.clone()])
    }

    pub fn cut_selection(&mut self) -> Option<String> {
        let range = self.selection_bytes();
        if range.start == range.end {
            return None;
        }
        let selected = self.value[range.clone()].to_owned();
        self.push_undo();
        self.value.replace_range(range.clone(), "");
        self.cursor = range.start;
        self.anchor = range.start;
        self.marked_range = None;
        self.last_edit = Some(EditGroup::Other);
        Some(selected)
    }

    fn clamp_caret(&mut self) {
        let len = self.value.len();
        self.cursor = clamp_boundary(&self.value, self.cursor.min(len));
        self.anchor = clamp_boundary(&self.value, self.anchor.min(len));
    }

    fn delete_selection_inner(&mut self) -> bool {
        let range = self.selection_bytes();
        if range.start == range.end {
            return false;
        }
        self.value.replace_range(range.clone(), "");
        self.cursor = range.start;
        self.anchor = range.start;
        self.marked_range = None;
        true
    }

    fn insert_replacing_inner(&mut self, range: Range<usize>, new_text: &str) -> Range<usize> {
        let safe_start = clamp_boundary(&self.value, range.start);
        let safe_end = clamp_boundary(&self.value, range.end).max(safe_start);
        let mut clean = sanitize_text(new_text, self.multiline);
        if let Some(max) = self.max_chars {
            let kept_chars =
                self.value[..safe_start].chars().count() + self.value[safe_end..].chars().count();
            let remaining = max.saturating_sub(kept_chars);
            clean = clean.chars().take(remaining).collect();
        }
        let inserted_len = clean.len();
        self.value.replace_range(safe_start..safe_end, &clean);
        let inserted = safe_start..safe_start + inserted_len;
        self.cursor = inserted.end;
        self.anchor = inserted.end;
        self.marked_range = None;
        inserted
    }

    pub fn backspace(&mut self) {
        let will_delete = self.marked_range.is_some()
            || self.has_selection()
            || clamp_boundary(&self.value, self.cursor) > 0;
        if !will_delete {
            return;
        }
        self.begin_edit(EditGroup::DeleteBack);
        if let Some(range) = self.marked_range.take() {
            let start = clamp_boundary(&self.value, range.start);
            let end = clamp_boundary(&self.value, range.end).max(start);
            if start <= end && end <= self.value.len() {
                self.value.replace_range(start..end, "");
                self.cursor = start;
                self.anchor = start;
                return;
            }
        }
        if self.delete_selection_inner() {
            return;
        }
        self.clamp_caret();
        if self.cursor == 0 {
            return;
        }
        let prev = prev_grapheme_boundary(&self.value, self.cursor);
        self.value.replace_range(prev..self.cursor, "");
        self.cursor = prev;
        self.anchor = prev;
    }

    fn delete_forward_or_selection(&mut self) {
        let will_delete = self.marked_range.is_some()
            || self.has_selection()
            || clamp_boundary(&self.value, self.cursor) < self.value.len();
        if !will_delete {
            return;
        }
        self.begin_edit(EditGroup::DeleteForward);
        if let Some(range) = self.marked_range.take() {
            let start = clamp_boundary(&self.value, range.start);
            let end = clamp_boundary(&self.value, range.end).max(start);
            self.value.replace_range(start..end, "");
            self.cursor = start;
            self.anchor = start;
            return;
        }
        if self.delete_selection_inner() {
            return;
        }
        self.clamp_caret();
        if self.cursor >= self.value.len() {
            return;
        }
        let next = next_grapheme_boundary(&self.value, self.cursor);
        self.value.replace_range(self.cursor..next, "");
        self.anchor = self.cursor;
    }

    pub fn handle_edit_key(&mut self, key: &str, shift: bool, ctrl: bool, alt: bool) -> bool {
        if alt {
            return false;
        }
        self.clamp_caret();
        match key {
            "left" => {
                let target = if ctrl {
                    prev_word_boundary(&self.value, self.cursor)
                } else {
                    prev_grapheme_boundary(&self.value, self.cursor)
                };
                self.move_caret(target, shift, true);
                true
            }
            "right" => {
                let target = if ctrl {
                    next_word_boundary(&self.value, self.cursor)
                } else {
                    next_grapheme_boundary(&self.value, self.cursor)
                };
                self.move_caret(target, shift, false);
                true
            }
            "home" if ctrl => {
                self.move_caret(0, shift, true);
                true
            }
            "end" if ctrl => {
                let len = self.value.len();
                self.move_caret(len, shift, false);
                true
            }
            "home" => {
                if self.multiline {
                    let start = self.logical_line_start(self.cursor);
                    self.move_caret(start, shift, true);
                } else {
                    self.move_caret(0, shift, true);
                }
                true
            }
            "end" => {
                if self.multiline {
                    let end = self.logical_line_end(self.cursor);
                    self.move_caret(end, shift, false);
                } else {
                    let len = self.value.len();
                    self.move_caret(len, shift, false);
                }
                true
            }
            "backspace" => {
                if ctrl && !self.has_selection() && self.marked_range.is_none() {
                    let target = prev_word_boundary(&self.value, self.cursor);
                    if target < self.cursor {
                        self.begin_edit(EditGroup::DeleteBack);
                        self.value.replace_range(target..self.cursor, "");
                        self.cursor = target;
                        self.anchor = target;
                    }
                } else {
                    self.backspace();
                }
                true
            }
            "delete" => {
                if ctrl && !self.has_selection() && self.marked_range.is_none() {
                    let target = next_word_boundary(&self.value, self.cursor);
                    if target > self.cursor {
                        self.begin_edit(EditGroup::DeleteForward);
                        self.value.replace_range(self.cursor..target, "");
                    }
                } else {
                    self.delete_forward_or_selection();
                }
                true
            }
            "a" if ctrl => {
                self.select_all();
                true
            }
            "z" if ctrl => {
                self.last_edit = None;
                if shift {
                    self.redo();
                } else {
                    self.undo();
                }
                true
            }
            "y" if ctrl => {
                self.last_edit = None;
                self.redo();
                true
            }
            _ => false,
        }
    }

    pub fn logical_line_start(&self, byte: usize) -> usize {
        let byte = clamp_boundary(&self.value, byte);
        self.value[..byte].rfind('\n').map(|i| i + 1).unwrap_or(0)
    }

    pub fn logical_line_end(&self, byte: usize) -> usize {
        let byte = clamp_boundary(&self.value, byte);
        self.value[byte..]
            .find('\n')
            .map(|i| byte + i)
            .unwrap_or(self.value.len())
    }

    pub fn handle_layout_key(
        &mut self,
        window: &Window,
        key: &str,
        shift: bool,
        alt: bool,
    ) -> bool {
        if alt || !self.multiline {
            return false;
        }
        match key {
            "up" => {
                let target = self.vertical_target(window, true);
                self.move_caret(target, shift, true);
                true
            }
            "down" => {
                let target = self.vertical_target(window, false);
                self.move_caret(target, shift, false);
                true
            }
            _ => false,
        }
    }

    fn vertical_target(&self, window: &Window, up: bool) -> usize {
        let info = self.layout.get().unwrap_or_default();
        if info.width <= 1.0 {
            return if up { 0 } else { self.value.len() };
        }
        let font_size = if info.font_size > 0.0 {
            info.font_size
        } else {
            15.0
        };
        let line_height = line_height_for(font_size);
        let lines = shape_field_text(window, &self.value, font_size, Some(info.width));
        if lines.is_empty() {
            return self.cursor;
        }
        let (caret_x, caret_y) = caret_local_point(
            window,
            self,
            self.cursor,
            font_size,
            line_height,
            Some(info.width),
        );
        let target_y = if up {
            caret_y - line_height
        } else {
            caret_y + line_height
        };
        if target_y < 0.0 {
            return 0;
        }
        let mut line_top = 0.0f32;
        let mut line_start = 0usize;
        for line in lines.iter() {
            let visual_lines = line.wrap_boundaries().len() + 1;
            let h = line_height * visual_lines as f32;
            if target_y < line_top + h {
                let local_y = (target_y - line_top).clamp(0.0, (h - 0.1).max(0.0));
                let idx = match line.closest_index_for_position(
                    point(px(caret_x.max(0.0)), px(local_y)),
                    px(line_height),
                ) {
                    Ok(i) | Err(i) => i,
                };
                return snap_grapheme_start(
                    &self.value,
                    (line_start + idx.min(line.len())).min(self.value.len()),
                );
            }
            line_top += h;
            line_start += line.len() + 1;
        }
        self.value.len()
    }

    fn move_caret(&mut self, target: usize, extend: bool, collapse_to_start: bool) {
        let target = clamp_boundary(&self.value, target);
        let had_selection = self.has_selection();
        self.last_edit = None;
        if extend {
            if !had_selection {
                self.anchor = self.cursor;
            }
            self.cursor = target;
            self.marked_range = None;
            return;
        }
        if had_selection {
            let range = self.selection_bytes();
            let pos = if collapse_to_start {
                range.start
            } else {
                range.end
            };
            self.cursor = pos;
            self.anchor = pos;
        } else {
            self.cursor = target;
            self.anchor = target;
        }
        self.marked_range = None;
    }

    pub fn set_caret_byte(&mut self, byte: usize, extend: bool) {
        let target = snap_grapheme_start(&self.value, byte);
        self.last_edit = None;
        if extend {
            if !self.has_selection() {
                self.anchor = clamp_boundary(&self.value, self.cursor);
            }
            self.cursor = target;
        } else {
            self.cursor = target;
            self.anchor = target;
        }
        self.marked_range = None;
    }

    pub fn select_word_at_byte(&mut self, byte: usize) {
        if self.value.is_empty() {
            self.select_all();
            return;
        }
        let pos = snap_grapheme_start(&self.value, byte.min(self.value.len()));
        let ch = self.value[pos..]
            .chars()
            .next()
            .or_else(|| self.value[..pos].chars().next_back());
        let Some(ch) = ch else {
            return;
        };
        let class = char_class(ch);
        if class == TextClass::Whitespace {
            self.set_caret_byte(pos, false);
            return;
        }
        if class == TextClass::Other {
            let start = if pos < self.value.len() {
                pos
            } else {
                prev_grapheme_boundary(&self.value, pos)
            };
            let end = next_grapheme_boundary(&self.value, start);
            self.anchor = start;
            self.cursor = end;
            self.last_edit = None;
            self.marked_range = None;
            return;
        }
        let mut start = pos;
        while start > 0 {
            let prev = prev_grapheme_boundary(&self.value, start);
            let pc = self.value[prev..start].chars().next().unwrap_or(' ');
            if char_class(pc) != class {
                break;
            }
            start = prev;
        }
        let mut end = pos;
        while end < self.value.len() {
            let next = next_grapheme_boundary(&self.value, end);
            let nc = self.value[end..next].chars().next().unwrap_or(' ');
            if char_class(nc) != class {
                break;
            }
            end = next;
        }
        if end == pos {
            end = next_grapheme_boundary(&self.value, pos);
        }
        self.anchor = start;
        self.cursor = end;
        self.marked_range = None;
        self.last_edit = None;
    }

    pub fn clear(&mut self) {
        self.value.clear();
        self.marked_range = None;
        self.cursor = 0;
        self.anchor = 0;
        self.dragging = false;
        self.last_edit = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    pub fn text_for_range(&self, range_utf16: Range<usize>) -> (String, Range<usize>) {
        let byte_range = utf16_range_to_utf8(&self.value, range_utf16);
        let text = self.value[byte_range.clone()].to_owned();
        let actual_utf16 = utf8_to_utf16_offset(&self.value, byte_range.start)
            ..utf8_to_utf16_offset(&self.value, byte_range.end);
        (text, actual_utf16)
    }

    pub fn marked_range_utf16(&self) -> Option<Range<usize>> {
        self.marked_range.as_ref().map(|r| {
            utf8_to_utf16_offset(&self.value, r.start)..utf8_to_utf16_offset(&self.value, r.end)
        })
    }

    pub fn selection_utf16(&self) -> (Range<usize>, bool) {
        let range = self.selection_bytes();
        let start = utf8_to_utf16_offset(&self.value, range.start);
        let end = utf8_to_utf16_offset(&self.value, range.end);
        (start..end, self.cursor < self.anchor)
    }

    pub fn cursor_utf16(&self) -> usize {
        utf8_to_utf16_offset(&self.value, clamp_boundary(&self.value, self.cursor))
    }

    pub fn focus_end(&mut self) {
        self.cursor = self.value.len();
        self.anchor = self.cursor;
    }

    pub fn unmark_text(&mut self) {
        self.marked_range = None;
    }

    pub fn replace_text_in_range(&mut self, range_utf16: Option<Range<usize>>, new_text: &str) {
        let byte_range = match range_utf16 {
            Some(r) => utf16_range_to_utf8(&self.value, r),
            None => {
                if let Some(marked) = self.marked_range.take() {
                    marked
                } else {
                    self.selection_bytes()
                }
            }
        };
        let clean = sanitize_text(new_text, self.multiline);
        if byte_range.start == byte_range.end && clean.is_empty() {
            return;
        }
        let group = if byte_range.start < byte_range.end
            || clean.chars().count() > 1
            || clean.contains('\n')
        {
            EditGroup::Other
        } else {
            EditGroup::Typing
        };
        self.begin_edit(group);
        self.insert_replacing_inner(byte_range, &clean);
    }

    pub fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
    ) {
        let starting_composition = self.marked_range.is_none();
        let byte_range = match range_utf16 {
            Some(r) => utf16_range_to_utf8(&self.value, r),
            None => {
                if let Some(marked) = self.marked_range.take() {
                    marked
                } else {
                    self.selection_bytes()
                }
            }
        };
        if starting_composition && !new_text.is_empty() {
            self.push_undo();
        }
        self.last_edit = Some(EditGroup::Other);
        let inserted = self.insert_replacing_inner(byte_range, new_text);
        let clean = sanitize_text(new_text, self.multiline);
        if let Some(sel) = new_selected_range_utf16 {
            let start = inserted.start + utf16_to_utf8_offset(&clean, sel.start).min(clean.len());
            let end = inserted.start + utf16_to_utf8_offset(&clean, sel.end).min(clean.len());
            self.anchor = clamp_boundary(&self.value, start.max(inserted.start));
            self.cursor = clamp_boundary(&self.value, end.max(inserted.start));
        } else if inserted.start < inserted.end {
            self.cursor = inserted.end;
            self.anchor = inserted.end;
        }
        if inserted.start < inserted.end {
            self.marked_range = Some(inserted);
        }
    }

    pub fn layout_cell(&self) -> Rc<Cell<Option<FieldLayout>>> {
        Rc::clone(&self.layout)
    }

    pub fn prepare_layout(&self, font_size: f32) {
        let line_height = line_height_for(font_size);
        let mut info = self.layout.get().unwrap_or_default();
        info.font_size = font_size;
        info.line_height = line_height;
        if self.multiline || info.scroll_x < 0.0 {
            info.scroll_x = 0.0;
        }
        self.layout.set(Some(info));
    }

    pub fn byte_at_point(&self, window: &Window, x: f32, y: f32) -> Option<usize> {
        let info = self.layout.get()?;
        if info.width <= 1.0 || self.value.is_empty() {
            return Some(0);
        }
        let font_size = if info.font_size > 0.0 {
            info.font_size
        } else {
            14.0
        };
        let line_height = line_height_for(font_size);
        let wrap_width = if self.multiline {
            Some(info.width)
        } else {
            None
        };
        let local_x = x - info.left + info.scroll_x;
        let local_y = y - info.top;
        let lines = shape_field_text(window, &self.value, font_size, wrap_width);
        if lines.is_empty() {
            return Some(0);
        }
        let mut line_top = 0.0f32;
        let mut line_start = 0usize;
        for (idx, line) in lines.iter().enumerate() {
            let visual_lines = line.wrap_boundaries().len() + 1;
            let h = line_height * visual_lines as f32;
            let is_last = idx + 1 == lines.len();
            if local_y < line_top + h || is_last {
                let rel_y = (local_y - line_top).clamp(0.0, (h - 0.1).max(0.0));
                let local = match line.closest_index_for_position(
                    point(px(local_x.max(0.0)), px(rel_y)),
                    px(line_height),
                ) {
                    Ok(i) | Err(i) => i,
                };
                let global = (line_start + local.min(line.len())).min(self.value.len());
                return Some(snap_grapheme_start(&self.value, global));
            }
            line_top += h;
            line_start += line.len() + 1;
        }
        Some(self.value.len())
    }

    pub fn ime_bounds(&self) -> Option<[f32; 4]> {
        self.ime_caret.get()
    }

    pub fn render_bounds(&self) -> Option<[f32; 4]> {
        self.layout
            .get()
            .filter(|l| l.width > 1.0)
            .map(|l| [l.left, l.top, l.width, l.height])
    }

    pub fn render_box<V: TextFieldHost>(
        &self,
        aria_label: impl Into<SharedString>,
        palette: &FmPalette,
        focused: bool,
        window: &Window,
        cx: &mut Context<V>,
    ) -> impl IntoElement {
        self.render_box_with_id(
            "tf-input-box",
            None,
            aria_label,
            palette,
            focused,
            window,
            cx,
        )
    }

    /// GPUI 渲染签名需要显式传入 id、焦点、无障碍标签、调色板、焦点态、窗口与上下文，无法再合并参数。
    #[allow(clippy::too_many_arguments)]
    pub fn render_box_with_id<V: TextFieldHost>(
        &self,
        id: impl Into<gpui::ElementId>,
        focus_idx: Option<usize>,
        aria_label: impl Into<SharedString>,
        palette: &FmPalette,
        focused: bool,
        window: &Window,
        cx: &mut Context<V>,
    ) -> impl IntoElement {
        self.prepare_layout(14.0);
        let layout_cell = self.layout_cell();
        let is_empty = self.value.is_empty();
        let aria_label: SharedString = aria_label.into();
        let elem_id = id.into();
        let caret_key = format!("{elem_id}-caret");
        let caret_empty_id = SharedString::from(format!("{caret_key}-empty"));
        let caret_id = SharedString::from(caret_key);
        let inner = if is_empty {
            let mut row = div().flex().items_center().gap(px(1.0));
            if focused {
                row = row.child(blinking_caret(caret_empty_id, 16.0, palette.signal()));
            }
            row.child(self.placeholder.clone()).into_any_element()
        } else {
            render_field_text_content_shared(self, palette, focused, caret_id, 16.0, 14.0, window)
        };

        div()
            .id(elem_id)
            .role(gpui::Role::TextInput)
            .aria_label(aria_label)
            .relative()
            .h(px(H_CTL))
            .px(px(S_12))
            .rounded(px(R_8))
            .flex()
            .items_center()
            .bg(palette.wash())
            .border_1()
            .border_color(if focused {
                palette.signal_line()
            } else {
                palette.line()
            })
            .text_size(px(FS_14))
            .text_color(if is_empty {
                palette.text_subtle()
            } else {
                palette.text()
            })
            .child(inner)
            .child(
                canvas(
                    move |bounds, _w, _cx| {
                        let l = f32::from(bounds.origin.x) + 12.0;
                        let t = f32::from(bounds.origin.y);
                        let w = (f32::from(bounds.size.width) - 24.0).max(0.0);
                        let h = f32::from(bounds.size.height);
                        let mut info = layout_cell.get().unwrap_or_default();
                        info.left = l;
                        info.top = t;
                        info.width = w;
                        info.height = h;
                        layout_cell.set(Some(info));
                    },
                    |_bounds, (), _w, _cx| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this: &mut V, ev: &gpui::MouseDownEvent, window, cx| {
                    this.clear_text_menu();
                    if let Some(idx) = focus_idx {
                        this.focus_text_field(idx);
                    }
                    if let Some(field) = this.active_text_field_mut() {
                        let byte = field
                            .byte_at_point(
                                window,
                                f32::from(ev.position.x),
                                f32::from(ev.position.y),
                            )
                            .unwrap_or(field.value.len());
                        if ev.click_count >= 3 {
                            field.select_all();
                        } else if ev.click_count == 2 {
                            field.select_word_at_byte(byte);
                        } else {
                            field.set_caret_byte(byte, ev.modifiers.shift);
                        }
                        field.dragging = true;
                    }
                    cx.notify();
                }),
            )
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this: &mut V, ev: &gpui::MouseDownEvent, _, cx| {
                    if let Some(idx) = focus_idx {
                        this.focus_text_field(idx);
                    }
                    this.open_text_menu(f32::from(ev.position.x), f32::from(ev.position.y));
                    cx.notify();
                }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ime_preedit_commit_and_cancel_work_for_cjk_and_emoji() {
        let mut field = TextFieldState::new("描述一个任务...");
        field.replace_text_in_range(None, "hello ");
        assert_eq!(field.value, "hello ");

        field.replace_and_mark_text_in_range(None, "ni", None);
        assert_eq!(field.value, "hello ni");
        assert_eq!(field.marked_range_utf16(), Some(6..8));

        field.replace_and_mark_text_in_range(None, "nihao", None);
        assert_eq!(field.value, "hello nihao");
        assert_eq!(field.marked_range_utf16(), Some(6..11));

        field.replace_text_in_range(None, "你好");
        assert_eq!(field.value, "hello 你好");
        assert_eq!(field.marked_range, None);

        field.replace_and_mark_text_in_range(None, "shij", None);
        assert_eq!(field.value, "hello 你好shij");
        field.replace_text_in_range(None, "");
        assert_eq!(field.value, "hello 你好");
        assert_eq!(field.marked_range, None);

        field.replace_text_in_range(None, "😀!");
        let (sub, actual) = field.text_for_range(8..10);
        assert_eq!(sub, "😀");
        assert_eq!(actual, 8..10);

        field.apply_ime_keystroke("a", false, false);
        assert_eq!(field.value, "hello 你好😀!");
        field.apply_ime_keystroke("backspace", false, false);
        assert_eq!(field.value, "hello 你好😀");
    }

    #[test]
    fn cursor_movement_insert_delete_and_selection_work() {
        let mut field = TextFieldState::new("输入");
        field.set_value("hello");
        assert_eq!(field.cursor, 5);

        assert!(field.handle_edit_key("left", false, false, false));
        assert!(field.handle_edit_key("left", false, false, false));
        assert_eq!(field.cursor, 3);
        field.replace_text_in_range(None, "X");
        assert_eq!(field.value, "helXlo");
        assert_eq!(field.cursor, 4);

        field.handle_edit_key("home", false, false, false);
        field.handle_edit_key("delete", false, false, false);
        assert_eq!(field.value, "elXlo");

        field.handle_edit_key("end", false, false, false);
        field.handle_edit_key("backspace", false, false, false);
        assert_eq!(field.value, "elXl");

        field.handle_edit_key("home", false, false, false);
        field.handle_edit_key("right", true, false, false);
        field.handle_edit_key("right", true, false, false);
        let (range, reversed) = field.selection_utf16();
        assert_eq!(range, 0..2);
        assert!(!reversed);
        field.replace_text_in_range(None, "Z");
        assert_eq!(field.value, "ZXl");

        field.handle_edit_key("a", false, true, false);
        let (range, _) = field.selection_utf16();
        assert_eq!(range, 0..3);
        field.replace_text_in_range(None, "新文本");
        assert_eq!(field.value, "新文本");
        assert_eq!(field.cursor, "新文本".len());

        field.handle_edit_key("home", false, false, false);
        field.handle_edit_key("right", false, false, false);
        assert_eq!(field.cursor, "新".len());
        field.handle_edit_key("backspace", false, false, false);
        assert_eq!(field.value, "文本");
    }

    #[test]
    fn undo_redo_cut_and_words_selection_work() {
        let mut field = TextFieldState::new("输入");
        field.set_value("hello world");
        field.handle_edit_key("a", false, true, false);
        assert_eq!(field.selected_text(), Some("hello world"));
        let cut = field.cut_selection().expect("cut selection");
        assert_eq!(cut, "hello world");
        assert!(field.value.is_empty());

        assert!(field.handle_edit_key("z", false, true, false));
        assert_eq!(field.value, "hello world");
        assert!(field.handle_edit_key("y", false, true, false));
        assert!(field.value.is_empty());

        field.set_value("alpha beta");
        field.select_word_at_byte(7);
        assert_eq!(field.selected_text(), Some("beta"));
        field.select_word_at_byte(1);
        assert_eq!(field.selected_text(), Some("alpha"));

        field.set_caret_byte(5, false);
        assert_eq!(field.cursor, 5);
        assert!(!field.has_selection());
        field.set_caret_byte(2, true);
        assert_eq!(field.selection_bytes(), 2..5);
    }

    #[test]
    fn typing_and_deleting_are_coalesced_per_run() {
        let mut field = TextFieldState::new("输入");
        field.set_value("");
        for ch in ["a", "b", "c"] {
            field.replace_text_in_range(None, ch);
        }
        assert_eq!(field.value, "abc");
        assert!(field.handle_edit_key("z", false, true, false));
        assert!(field.value.is_empty(), "连续输入应合并为一步撤销");
        assert!(field.handle_edit_key("y", false, true, false));
        assert_eq!(field.value, "abc");

        field.handle_edit_key("backspace", false, false, false);
        field.handle_edit_key("backspace", false, false, false);
        assert_eq!(field.value, "a");
        assert!(field.handle_edit_key("z", false, true, false));
        assert_eq!(field.value, "abc", "连续删除应合并为一步撤销");

        field.handle_edit_key("home", false, false, false);
        field.replace_text_in_range(None, "X");
        field.handle_edit_key("end", false, false, false);
        field.replace_text_in_range(None, "Y");
        assert_eq!(field.value, "XabcY");
        assert!(field.handle_edit_key("z", false, true, false));
        assert_eq!(field.value, "Xabc");
        assert!(field.handle_edit_key("z", false, true, false));
        assert_eq!(field.value, "abc");
    }

    #[test]
    fn grapheme_movement_and_deletion_handle_emoji_and_combining() {
        let mut field = TextFieldState::new("输入");
        field.set_value("a👨‍👩‍👧e\u{0301}🇨🇳");
        field.handle_edit_key("backspace", false, false, false);
        assert_eq!(field.value, "a👨‍👩‍👧e\u{0301}");
        field.handle_edit_key("backspace", false, false, false);
        assert_eq!(field.value, "a👨‍👩‍👧");
        field.handle_edit_key("backspace", false, false, false);
        assert_eq!(field.value, "a");

        field.set_value("e\u{0301}x");
        field.handle_edit_key("end", false, false, false);
        field.handle_edit_key("left", false, false, false);
        assert_eq!(field.cursor, "e\u{0301}".len());
        field.handle_edit_key("left", false, false, false);
        assert_eq!(field.cursor, 0);
    }

    #[test]
    fn word_boundaries_split_punctuation_and_cjk() {
        let mut field = TextFieldState::new("输入");
        field.set_value("foo,bar 你好，世界");
        field.set_caret_byte(field.value.len(), false);
        field.handle_edit_key("left", true, true, false);
        let selected = field.selected_text().unwrap().to_owned();
        assert_eq!(selected, "世界");
        field.set_caret_byte(0, false);
        field.handle_edit_key("right", true, true, false);
        let selected = field.selected_text().unwrap().to_owned();
        assert_eq!(selected, "foo");
        field.select_word_at_byte(4);
        assert_eq!(field.selected_text(), Some("bar"));
    }

    #[test]
    fn multiline_newline_normalization_and_max_chars() {
        let mut field = TextFieldState::new_multiline("输入");
        field.replace_text_in_range(None, "a\r\nb\rc");
        assert_eq!(field.value, "a\nb\nc");
        field.handle_edit_key("end", true, true, false);
        field.insert_newline();
        assert_eq!(field.value, "a\nb\nc\n");
        field.handle_edit_key("home", false, true, false);
        assert_eq!(field.cursor, 0);

        let mut single = TextFieldState::new("输入");
        single.replace_text_in_range(None, "a\nb\tc");
        assert_eq!(single.value, "a b c");

        let mut limited = TextFieldState::new("输入");
        limited.set_max_chars(4);
        limited.replace_text_in_range(None, "abcdef");
        assert_eq!(limited.value, "abcd");
        limited.set_value("123456");
        assert_eq!(limited.value, "1234");
    }

    #[test]
    fn ime_composition_selection_and_mark_range_are_tracked() {
        let mut field = TextFieldState::new("输入");
        field.replace_and_mark_text_in_range(None, "nihao", Some(2..4));
        assert_eq!(field.marked_range_utf16(), Some(0..5));
        assert_eq!(field.selection_utf16().0, 2..4);
        field.replace_text_in_range(None, "你好");
        assert_eq!(field.value, "你好");
        assert_eq!(field.marked_range, None);
    }

    #[test]
    fn mouse_caret_extend_and_vertical_key_preserve_selection_rules() {
        let mut field = TextFieldState::new_multiline("输入");
        field.set_value("line1\nline2");
        field.set_caret_byte(2, false);
        assert_eq!(field.cursor, 2);
        field.set_caret_byte(8, true);
        assert_eq!(field.selected_text(), Some("ne1\nli"));
        field.handle_edit_key("left", false, false, false);
        assert_eq!(field.cursor, 2);
        assert!(!field.has_selection());
    }

    #[test]
    fn ime_preedit_updates_coalesce_single_undo_and_punctuation_select_is_exact() {
        let mut field = TextFieldState::new("输入");
        field.replace_and_mark_text_in_range(None, "n", None);
        field.replace_and_mark_text_in_range(None, "ni", None);
        field.replace_and_mark_text_in_range(None, "nih", None);
        assert_eq!(field.undo_stack.len(), 1);
        field.replace_text_in_range(None, "你");
        assert_eq!(field.value, "你");

        let mut punct = TextFieldState::new("输入");
        punct.set_value("a,");
        punct.select_word_at_byte(1);
        assert_eq!(punct.selected_text(), Some(","));
        assert_eq!(punct.marked_range, None);
    }
}
