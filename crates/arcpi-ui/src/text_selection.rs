//! 助手正文的只读文本选择状态：基于块布局矩形与 GPUI 文本整形做光标级选区。

use std::ops::Range;

use gpui::{point, px, Window};

use crate::input::{shape_field_text, shape_mono_text};

#[derive(Debug, Clone)]
pub struct ChatTextSelection {
    pub block_id: String,
    pub text: String,
    pub anchor: usize,
    pub focus: usize,
    pub dragging: bool,
    /// 文本块内容区窗口坐标 (left, top, width, height)。
    pub rect: [f32; 4],
    pub font_size: f32,
    pub line_height: f32,
    pub mono_font: bool,
}

impl ChatTextSelection {
    pub fn range(&self) -> Range<usize> {
        let len = self.text.len();
        let clamp = |value: usize| {
            let mut value = value.min(len);
            while value > 0 && !self.text.is_char_boundary(value) {
                value -= 1;
            }
            value
        };
        let start = clamp(self.anchor);
        let end = clamp(self.focus);
        if start <= end {
            start..end
        } else {
            end..start
        }
    }

    pub fn selected_text(&self) -> String {
        let range = self.range();
        self.text.get(range).unwrap_or("").to_owned()
    }

    /// 将窗口坐标换算为当前文本块内的 UTF-8 字节位置。
    pub fn byte_at_point(&self, window: &Window, x: f32, y: f32) -> usize {
        if self.text.is_empty() || self.rect[2] <= 1.0 {
            return 0;
        }
        let local_x = x - self.rect[0];
        let local_y = y - self.rect[1];
        let wrap_width = Some(self.rect[2]);
        let lines = if self.mono_font {
            shape_mono_text(window, &self.text, self.font_size, wrap_width)
        } else {
            shape_field_text(window, &self.text, self.font_size, wrap_width)
        };
        let line_height = self.line_height.max(1.0);
        if lines.is_empty() {
            return 0;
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
                let mut global = (line_start + local.min(line.len())).min(self.text.len());
                while global > 0 && !self.text.is_char_boundary(global) {
                    global -= 1;
                }
                return global;
            }
            line_top += h;
            line_start += line.len() + 1;
        }
        self.text.len()
    }
}
