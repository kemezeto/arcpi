use gpui::{div, prelude::*, px, rgb, Context, Window};

/// T-002 窗口冒烟壳：极简 Arc 式单侧栏 + 主舞台空态占位（无业务逻辑）。
pub struct ArcPiShell;

impl ArcPiShell {
    pub fn new() -> Self {
        Self
    }
}

impl Default for ArcPiShell {
    fn default() -> Self {
        Self::new()
    }
}

impl Render for ArcPiShell {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .size_full()
            .bg(rgb(0x111214))
            .text_color(rgb(0xe8eaed))
            .child(
                div()
                    .w(px(248.0))
                    .h_full()
                    .flex()
                    .flex_col()
                    .justify_between()
                    .p(px(16.0))
                    .bg(rgb(0x17191c))
                    .border_r_1()
                    .border_color(rgb(0x26292e))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(div().text_base().child("ArcPi"))
                            .child(
                                div()
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .bg(rgb(0x202328))
                                    .text_sm()
                                    .text_color(rgb(0x9aa0a6))
                                    .child("Ctrl+K 搜索 / 命令"),
                            )
                            .child(
                                div()
                                    .pt(px(8.0))
                                    .text_xs()
                                    .text_color(rgb(0x7c828a))
                                    .child("Pinned"),
                            )
                            .child(
                                div()
                                    .pt(px(8.0))
                                    .text_xs()
                                    .text_color(rgb(0x7c828a))
                                    .child("Today"),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(0x7c828a))
                            .child("Spaces · 尚未创建"),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.0))
                    .child(div().text_lg().child("欢迎使用 ArcPi"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(0x9aa0a6))
                            .child("GPUI Windows 原生窗口冒烟已就绪（T-002）"),
                    ),
            )
    }
}

pub const UI_MODULE_READY: bool = true;
