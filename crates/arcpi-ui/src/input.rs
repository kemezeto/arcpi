use gpui::{div, prelude::*, px, SharedString};

use crate::theme::FmPalette;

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
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(6.0))
            .bg(palette.control_bg)
            .border_1()
            .border_color(if focused {
                palette.accent
            } else {
                palette.border_strong
            })
            .text_xs()
            .text_color(if is_empty {
                palette.text_muted
            } else {
                palette.text_primary
            })
            .child(display)
    }
}
