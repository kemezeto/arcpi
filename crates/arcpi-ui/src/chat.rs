use arcpi_contract::{ApprovalDecision, ToolCallStatus};
use arcpi_core::{ApprovalRecord, MessageRecord, ToolCallRecord};
use gpui::{div, prelude::*, px, rgb, SharedString};

use crate::theme::Palette;

const MAX_INLINE_OUTPUT_BYTES: usize = 50 * 1024;

pub fn render_message_bubble(
    msg: &MessageRecord,
    palette: &Palette,
    accent: gpui::Rgba,
    thinking_expanded: bool,
    on_toggle_thinking: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let is_user = msg.role == "user";
    let has_thinking = !msg.thinking.trim().is_empty();
    let mid = msg.id.as_str().to_owned();

    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .p(px(10.0))
        .rounded(px(10.0))
        .bg(if is_user {
            palette.bg_surface_active
        } else {
            palette.bg_canvas
        })
        .border_1()
        .border_color(if is_user { accent } else { palette.border })
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .text_color(if is_user { accent } else { palette.text_muted })
                        .child(if is_user { "你" } else { "Agent" }),
                )
                .when(msg.status == "streaming", |el| {
                    el.child(
                        div()
                            .size(px(6.0))
                            .rounded(px(3.0))
                            .bg(palette.status_running),
                    )
                }),
        )
        .when(has_thinking, |el| {
            let preview = if thinking_expanded {
                msg.thinking.clone()
            } else {
                "思考过程（点击展开）".to_owned()
            };
            el.child(
                div()
                    .id(SharedString::from(format!("think-{mid}")))
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .bg(palette.bg_surface)
                    .border_1()
                    .border_color(palette.border)
                    .text_xs()
                    .text_color(palette.text_muted)
                    .cursor_pointer()
                    .on_click(move |_, w, cx| on_toggle_thinking(w, cx))
                    .child(preview),
            )
        })
        .child(div().text_sm().text_color(palette.text_primary).child(
            if msg.content.is_empty() && msg.status == "streaming" {
                "正在生成…".to_owned()
            } else {
                msg.content.clone()
            },
        ))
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
        ToolCallStatus::Succeeded => "成功",
        ToolCallStatus::Failed => "失败",
        ToolCallStatus::Cancelled => "已取消",
    };
    let id = tool.id.as_str().to_owned();
    let show_body = expanded || tool.is_error;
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
        .bg(palette.bg_canvas)
        .border_1()
        .border_color(if tool.is_error {
            palette.status_error
        } else {
            palette.border
        })
        .overflow_hidden()
        .child(
            div()
                .id(SharedString::from(format!("tool-{id}")))
                .px(px(10.0))
                .py(px(6.0))
                .flex()
                .items_center()
                .justify_between()
                .cursor_pointer()
                .on_click(move |_, w, cx| on_toggle(w, cx))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(div().size(px(6.0)).rounded(px(3.0)).bg(status_color))
                        .child(
                            div()
                                .text_xs()
                                .text_color(palette.text_primary)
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
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .when_some(tool.inline_diff.clone(), |el, diff| {
                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .p(px(6.0))
                                .rounded(px(6.0))
                                .bg(palette.bg_surface)
                                .children(diff.lines().take(40).map(|line| {
                                    let color = if line.starts_with('+') {
                                        palette.status_done
                                    } else if line.starts_with('-') {
                                        palette.status_error
                                    } else {
                                        palette.text_secondary
                                    };
                                    div().text_xs().text_color(color).child(line.to_owned())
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
        .p(px(10.0))
        .rounded(px(10.0))
        .bg(palette.bg_surface_active)
        .border_1()
        .border_color(palette.status_waiting)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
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
                        .child(format!("等待审批：{}", approval.summary)),
                ),
        )
        .child(
            div()
                .flex()
                .gap(px(8.0))
                .child(
                    div()
                        .id(SharedString::from(format!("allow-{aid}")))
                        .px(px(10.0))
                        .py(px(5.0))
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
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(palette.status_error)
                        .text_xs()
                        .text_color(rgb(0xffffff))
                        .cursor_pointer()
                        .on_click(move |_, w, cx| on_deny(ApprovalDecision::Deny, w, cx))
                        .child("拒绝"),
                ),
        )
}
