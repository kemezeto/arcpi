//! 轻量原生 GPUI Tooltip 视图（用于图标按钮的悬浮说明）。

use gpui::{AnyView, App, Context, Render, SharedString, Window};

use super::*;

pub struct TooltipView {
    text: SharedString,
    palette: FmPalette,
}

impl Render for TooltipView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(S_8))
            .py(px(S_4))
            .rounded(px(R_8))
            .bg(self.palette.overlay())
            .border_1()
            .border_color(self.palette.line())
            .shadow(self.palette.elev_float())
            .text_size(px(FS_12))
            .text_color(self.palette.text())
            .child(self.text.clone())
    }
}

/// 构建一个悬浮说明视图，可直接传给 GPUI `.tooltip(...)`。
pub fn tooltip_view(cx: &mut App, text: impl Into<SharedString>, palette: FmPalette) -> AnyView {
    cx.new(|_| TooltipView {
        text: text.into(),
        palette,
    })
    .into()
}
