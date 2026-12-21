use arcpi_contract::{ApprovalDecision, ToolCallStatus};
use arcpi_core::{ApprovalRecord, MessageRecord, ToolCallRecord};
use gpui::{div, prelude::*, px, rgb, Rgba, SharedString};

use crate::theme::{with_alpha, Palette};

const MAX_INLINE_OUTPUT_BYTES: usize = 50 * 1024;

/// Arc 文档式消息渲染：User 右侧紧凑柔边气泡；Assistant 无框直排在卡纸上。
pub fn render_message_bubble(
    msg: &MessageRecord,
    palette: &Palette,
    accent: Rgba,
    thinking_expanded: bool,
    on_toggle_thinking: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let is_user = msg.role == "user";
    let has_thinking = !msg.thinking.trim().is_empty();
    let mid = msg.id.as_str().to_owned();

    if is_user {
        return div()
            .w_full()
            .flex()
            .justify_end()
            .child(
                div()
                    .max_w(px(620.0))
                    .px(px(14.0))
                    .py(px(9.0))
                    .rounded(px(12.0))
                    .bg(with_alpha(
                        accent,
                        if palette.is_dark { 0.18 } else { 0.11 },
                    ))
                    .border_1()
                    .border_color(with_alpha(accent, 0.28))
                    .text_sm()
                    .text_color(palette.text_primary)
                    .child(msg.content.clone()),
            )
            .into_any_element();
    }

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .py(px(4.0))
        .when(has_thinking, |el| {
            let label = if thinking_expanded {
                format!("▾ 思考过程\n{}", msg.thinking)
            } else {
                "▸ 思考过程（点击展开）".to_owned()
            };
            el.child(
                div()
                    .id(SharedString::from(format!("think-{mid}")))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(8.0))
                    .bg(palette.card_bg_subtle)
                    .border_1()
                    .border_color(palette.hairline)
                    .text_xs()
                    .text_color(palette.text_muted)
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.pill_hover))
                    .on_click(move |_, w, cx| on_toggle_thinking(w, cx))
                    .child(label),
            )
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .text_sm()
                .text_color(palette.text_primary)
                .child(if msg.content.is_empty() && msg.status == "streaming" {
                    "正在生成…".to_owned()
                } else {
                    msg.content.clone()
                })
                .when(msg.status == "streaming", |el| {
                    el.child(
                        div()
                            .size(px(6.0))
                            .rounded(px(3.0))
                            .bg(palette.status_running),
                    )
                }),
        )
        .into_any_element()
}

pub fn render_tool_call_card(
    tool: &ToolCallRecord,
    palette: &Palette,
    expanded: bool,
    on_toggle: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let status_color = match tool.status {
        ToolCallStatus::Running => palette.status_running,
        ToolCallStatus::Succeeded => palette.status_done,
        ToolCallStatus::Failed => palette.status_error,
        ToolCallStatus::Cancelled => palette.text_muted,
    };
    let status_text = match tool.status {
        ToolCallStatus::Running => "运行中",
        ToolCallStatus::Succeeded => "✓",
        ToolCallStatus::Failed => "失败",
        ToolCallStatus::Cancelled => "已取消",
    };
    let id = tool.id.as_str().to_owned();
    let show_body = expanded || tool.is_error;
    let arrow = if show_body { "▾" } else { "▸" };

    let output_preview = if tool.output_text.len() > MAX_INLINE_OUTPUT_BYTES {
        let head: String = tool.output_text.chars().take(4000).collect();
        let tail: String = tool
            .output_text
            .chars()
            .rev()
            .take(1000)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        format!(
            "{head}\n… [输出超过 50KB，已截断预览，共 {} 字节] …\n{tail}",
            tool.output_text.len()
        )
    } else {
        tool.output_text.clone()
    };

    div()
        .flex()
        .flex_col()
        .rounded(px(8.0))
        .bg(palette.card_bg_subtle)
        .border_1()
        .border_color(if tool.is_error {
            with_alpha(palette.status_error, 0.55)
        } else {
            palette.hairline
        })
        .overflow_hidden()
        .child(
            div()
                .id(SharedString::from(format!("tool-{id}")))
                .h(px(30.0))
                .px(px(10.0))
                .flex()
                .items_center()
                .justify_between()
                .cursor_pointer()
                .hover(|s| s.bg(palette.pill_hover))
                .on_click(move |_, w, cx| on_toggle(w, cx))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(div().text_xs().text_color(palette.text_muted).child(arrow))
                        .child(div().size(px(6.0)).rounded(px(3.0)).bg(status_color))
                        .child(
                            div()
                                .text_xs()
                                .text_color(palette.text_secondary)
                                .child(format!("工具 · {}", tool.name)),
                        ),
                )
                .child(div().text_xs().text_color(status_color).child(status_text)),
        )
        .when(show_body, |el| {
            el.child(
                div()
                    .px(px(10.0))
                    .pb(px(8.0))
                    .pt(px(2.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .when_some(tool.inline_diff.clone(), |el, diff| {
                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .p(px(8.0))
                                .rounded(px(6.0))
                                .bg(palette.shell_bg)
                                .children(diff.lines().take(40).map(|line| {
                                    let (color, bg) = if line.starts_with('+') {
                                        (palette.status_done, with_alpha(palette.status_done, 0.10))
                                    } else if line.starts_with('-') {
                                        (
                                            palette.status_error,
                                            with_alpha(palette.status_error, 0.10),
                                        )
                                    } else {
                                        (palette.text_secondary, palette.shell_bg)
                                    };
                                    div()
                                        .px(px(4.0))
                                        .bg(bg)
                                        .text_xs()
                                        .text_color(color)
                                        .child(line.to_owned())
                                })),
                        )
                    })
                    .when(!output_preview.is_empty(), |el| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(palette.text_secondary)
                                .child(output_preview),
                        )
                    }),
            )
        })
}

pub fn render_approval_card(
    approval: &ApprovalRecord,
    palette: &Palette,
    on_decide: impl Fn(ApprovalDecision, &mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let on_allow = std::rc::Rc::new(on_decide);
    let on_deny = std::rc::Rc::clone(&on_allow);
    let aid = approval.id.as_str().to_owned();

    div()
        .px(px(12.0))
        .py(px(10.0))
        .rounded(px(10.0))
        .bg(palette.approval_bg)
        .border_1()
        .border_color(palette.approval_border)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .overflow_hidden()
                .child(
                    div()
                        .size(px(8.0))
                        .rounded(px(4.0))
                        .bg(palette.status_waiting),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(palette.text_primary)
                        .child(format!("等待审批 · {}", approval.summary)),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .id(SharedString::from(format!("allow-{aid}")))
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .bg(palette.status_done)
                        .text_xs()
                        .text_color(rgb(0xffffff))
                        .cursor_pointer()
                        .on_click(move |_, w, cx| on_allow(ApprovalDecision::AllowOnce, w, cx))
                        .child("允许一次"),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("deny-{aid}")))
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .bg(palette.pill_hover)
                        .text_xs()
                        .text_color(palette.text_primary)
                        .cursor_pointer()
                        .on_click(move |_, w, cx| on_deny(ApprovalDecision::Deny, w, cx))
                        .child("拒绝"),
                ),
        )
}
