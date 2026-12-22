use std::ops::Range;

use gpui::{div, prelude::*, px, SharedString};

use crate::theme::{FmPalette, FS_14, H_CTL, R_8, S_12};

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

fn sanitize_ime_text(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control() || *c == ' ')
        .collect()
}

/// 轻量单行/输入状态（支持英文、中文 IME 预编辑与上屏、粘贴、退格，无外部控件依赖）。
#[derive(Debug, Clone, Default)]
pub struct TextFieldState {
    pub value: String,
    pub placeholder: SharedString,
    /// 当前 IME 预编辑（如拼音未上屏）的 UTF-8 字节区间。
    pub marked_range: Option<Range<usize>>,
}

impl TextFieldState {
    pub fn new(placeholder: impl Into<SharedString>) -> Self {
        Self {
            value: String::new(),
            placeholder: placeholder.into(),
            marked_range: None,
        }
    }

    /// 兼容旧调用与纯单测的按键输入；已注册 `EntityInputHandler` 的窗口请改用 `apply_ime_keystroke`。
    pub fn apply_keystroke(&mut self, key: &str, key_char: Option<&str>, ctrl: bool, alt: bool) {
        if ctrl || alt {
            return;
        }
        if key == "backspace" {
            self.backspace();
            return;
        }
        if let Some(ch) = key_char {
            let clean = sanitize_ime_text(ch);
            if !clean.is_empty() {
                self.value.push_str(&clean);
            }
        }
    }

    /// 在启用 `EntityInputHandler` 时仅处理控制键（退格），避免与 `WM_CHAR` 产生双倍字符。
    pub fn apply_ime_keystroke(&mut self, key: &str, ctrl: bool, alt: bool) {
        if ctrl || alt {
            return;
        }
        if key == "backspace" {
            self.backspace();
        }
    }

    pub fn backspace(&mut self) {
        if let Some(range) = self.marked_range.take() {
            if range.start <= range.end && range.end <= self.value.len() {
                self.value.replace_range(range, "");
                return;
            }
        }
        self.value.pop();
    }

    pub fn clear(&mut self) {
        self.value.clear();
        self.marked_range = None;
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

    pub fn selected_utf16_end(&self) -> Range<usize> {
        let end = self.value.encode_utf16().count();
        end..end
    }

    pub fn unmark_text(&mut self) {
        self.marked_range = None;
    }

    pub fn replace_text_in_range(&mut self, range_utf16: Option<Range<usize>>, new_text: &str) {
        let byte_range = range_utf16
            .map(|r| utf16_range_to_utf8(&self.value, r))
            .or_else(|| self.marked_range.take())
            .unwrap_or(self.value.len()..self.value.len());
        let safe_start = byte_range.start.min(self.value.len());
        let safe_end = byte_range.end.min(self.value.len()).max(safe_start);
        let clean = sanitize_ime_text(new_text);
        self.value.replace_range(safe_start..safe_end, &clean);
        self.marked_range = None;
    }

    pub fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _new_selected_range_utf16: Option<Range<usize>>,
    ) {
        let byte_range = range_utf16
            .map(|r| utf16_range_to_utf8(&self.value, r))
            .or_else(|| self.marked_range.take())
            .unwrap_or(self.value.len()..self.value.len());
        let safe_start = byte_range.start.min(self.value.len());
        let safe_end = byte_range.end.min(self.value.len()).max(safe_start);
        let clean = sanitize_ime_text(new_text);
        let inserted_len = clean.len();
        self.value.replace_range(safe_start..safe_end, &clean);
        self.marked_range = (!clean.is_empty()).then_some(safe_start..safe_start + inserted_len);
    }

    pub fn render_box(&self, palette: &FmPalette, focused: bool) -> impl IntoElement {
        let is_empty = self.value.is_empty();
        let display: SharedString = if is_empty {
            self.placeholder.clone()
        } else if focused {
            format!("{}|", self.value).into()
        } else {
            self.value.clone().into()
        };

        div()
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
            .child(display)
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

        // 拼音预编辑：ni -> nihao -> 上屏 你好
        field.replace_and_mark_text_in_range(None, "ni", None);
        assert_eq!(field.value, "hello ni");
        assert_eq!(field.marked_range_utf16(), Some(6..8));

        field.replace_and_mark_text_in_range(None, "nihao", None);
        assert_eq!(field.value, "hello nihao");
        assert_eq!(field.marked_range_utf16(), Some(6..11));

        field.replace_text_in_range(None, "你好");
        assert_eq!(field.value, "hello 你好");
        assert_eq!(field.marked_range, None);

        // 取消预编辑不应影响已上屏中文
        field.replace_and_mark_text_in_range(None, "shij", None);
        assert_eq!(field.value, "hello 你好shij");
        field.replace_text_in_range(None, "");
        assert_eq!(field.value, "hello 你好");
        assert_eq!(field.marked_range, None);

        // Emoji UTF-16 代理对偏移换算正确
        field.replace_text_in_range(None, "😀!");
        let (sub, actual) = field.text_for_range(8..10);
        assert_eq!(sub, "😀");
        assert_eq!(actual, 8..10);

        // 启用 IME 后普通键走 WM_CHAR，apply_ime_keystroke 只响应退格避免双写
        field.apply_ime_keystroke("a", false, false);
        assert_eq!(field.value, "hello 你好😀!");
        field.apply_ime_keystroke("backspace", false, false);
        assert_eq!(field.value, "hello 你好😀");
    }
}
