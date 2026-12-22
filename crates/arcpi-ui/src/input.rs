use gpui::{div, prelude::*, px, SharedString};

use crate::theme::{FmPalette, FS_14, H_CTL, R_8, S_12};

/// 轻量单行输入状态（支持键盘键入、退格、清空，无外部控件依赖）。
#[derive(Debug, Clone, Default)]
pub struct TextFieldState {
    pub value: String,
    pub placeholder: SharedString,
}

impl TextFieldState {
    pub fn new(placeholder: impl Into<SharedString>) -> Self {
        Self {
            value: String::new(),
            placeholder: placeholder.into(),
        }
    }

    pub fn apply_keystroke(&mut self, key: &str, key_char: Option<&str>, ctrl: bool, alt: bool) {
        if ctrl || alt {
            return;
        }
        if key == "backspace" {
            self.value.pop();
            return;
        }
        if let Some(ch) = key_char {
            if !ch.chars().any(char::is_control) {
                self.value.push_str(ch);
            }
        }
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
