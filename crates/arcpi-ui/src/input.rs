use gpui::{div, prelude::*, px, Rgba, SharedString};

use crate::theme::Palette;

/// 单行轻量输入状态（支持键盘键入、退格、清空，无外部控件依赖）。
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

    pub fn render_box(
        &self,
        palette: &Palette,
        focused: bool,
        accent: Rgba,
        error: Option<&str>,
    ) -> impl IntoElement {
        let is_empty = self.value.is_empty();
        let display: SharedString = if is_empty {
            self.placeholder.clone()
        } else if focused {
            format!("{}|", self.value).into()
        } else {
            self.value.clone().into()
        };

        let border_color = if error.is_some() {
            palette.status_error
        } else if focused {
            accent
        } else {
            palette.border
        };

        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(8.0))
                    .bg(palette.bg_canvas)
                    .border_1()
                    .border_color(border_color)
                    .text_sm()
                    .text_color(if is_empty {
                        palette.text_muted
                    } else {
                        palette.text_primary
                    })
                    .child(display),
            )
            .when_some(error.map(str::to_owned), |el, msg| {
                el.child(div().text_xs().text_color(palette.status_error).child(msg))
            })
    }
}
