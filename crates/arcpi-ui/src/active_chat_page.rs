use gpui::{div, prelude::*, px, rgb, svg, Context, SharedString};

use crate::components::{icon, icon_button, IconButtonSize};
use crate::fm_state::{ChatMessageItem, FmOverlay, FmState, HostKind, TraceGroup, TraceKind};
use crate::fm_views::render_folder_icon;
use crate::icons::{agent_icon_path, LucideIcon};
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, UiFont as _, FS_12, FS_13, FS_14, R_4, R_8, R_FULL, R_PAPER, S_12, S_16, S_2, S_20,
    S_24, S_4, S_6, S_8,
};

fn render_trace_icon(kind: TraceKind, palette: &FmPalette) -> impl IntoElement {
    let glyph = match kind {
        TraceKind::Thought => LucideIcon::Brain,
        TraceKind::ReadFile => LucideIcon::FileText,
        TraceKind::RunCommand => LucideIcon::Terminal,
    };
    icon(glyph, 12.0, palette.text_subtle())
}

fn render_trace_group(
    thread_key: String,
    group: TraceGroup,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> impl IntoElement {
    let gid = group.id;
    let expanded = group.expanded;
    let toggle_key_top = thread_key.clone();
    let toggle_key_bottom = thread_key;
    let dot_color = if palette.is_dark {
        rgb(0xc88a78)
    } else {
        rgb(0xd49684)
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(S_6))
        // 折叠摘要标题行
        .child(
            div()
                .id(SharedString::from(format!("trace-hdr-{gid}")))
                .w_full()
                .py(px(S_2))
                .flex()
                .items_center()
                .gap(px(S_6))
                .text_size(px(FS_13))
                .text_color(palette.text_muted())
                .cursor_pointer()
                .hover(|s| s.text_color(palette.text()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.fm.toggle_trace_group(&toggle_key_top, gid);
                    cx.notify();
                }))
                .child(icon(
                    if expanded {
                        LucideIcon::ChevronDown
                    } else {
                        LucideIcon::ChevronRight
                    },
                    13.0,
                    palette.text_subtle(),
                ))
                // 迷你图标簇
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(3.0))
                        .child(
                            div()
                                .size(px(18.0))
                                .rounded(px(R_4))
                                .bg(palette.wash())
                                .border_1()
                                .border_color(palette.line())
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon(LucideIcon::FileText, 11.0, palette.text_subtle())),
                        )
                        .child(
                            div()
                                .size(px(18.0))
                                .rounded(px(R_4))
                                .bg(palette.wash())
                                .border_1()
                                .border_color(palette.line())
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon(LucideIcon::Terminal, 11.0, palette.text_subtle())),
                        )
                        .child(
                            div()
                                .size(px(18.0))
                                .rounded(px(R_4))
                                .bg(palette.wash())
                                .border_1()
                                .border_color(palette.line())
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon(LucideIcon::Brain, 11.0, palette.text_subtle())),
                        ),
                )
                .child(div().min_w_0().truncate().child(group.summary)),
        )
        // 展开的时间轴步骤列表
        .when(expanded, |el| {
            let count = group.steps.len();
            el.child(div().w_full().pl(px(4.0)).flex().flex_col().children(
                group.steps.into_iter().enumerate().map(|(si, step)| {
                    let is_first = si == 0;
                    let is_last = si + 1 == count;
                    let is_mono = matches!(step.kind, TraceKind::ReadFile | TraceKind::RunCommand);
                    div()
                        .w_full()
                        .min_h(px(26.0))
                        .flex()
                        .items_stretch()
                        .gap(px(S_12))
                        // 左侧时间轴竖线 + 圆点
                        .child(
                            div()
                                .w(px(10.0))
                                .flex_none()
                                .flex()
                                .flex_col()
                                .items_center()
                                .child(
                                    div()
                                        .w(px(1.0))
                                        .flex_1()
                                        .when(!is_first, |l| l.bg(palette.line_strong())),
                                )
                                .child(
                                    div()
                                        .size(px(6.0))
                                        .flex_none()
                                        .rounded(px(R_FULL))
                                        .bg(dot_color),
                                )
                                .child(
                                    div()
                                        .w(px(1.0))
                                        .flex_1()
                                        .when(!is_last, |l| l.bg(palette.line_strong())),
                                ),
                        )
                        // 步骤内容与右侧耗时
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .py(px(3.0))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(S_12))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_6))
                                        .overflow_hidden()
                                        .child(render_trace_icon(step.kind, palette))
                                        .child(
                                            div()
                                                .flex_none()
                                                .text_size(px(FS_12))
                                                .text_color(palette.text_muted())
                                                .child(step.label),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_size(px(FS_12))
                                                .text_color(palette.text_subtle())
                                                .when(is_mono, |d| d.mono_font())
                                                .truncate()
                                                .child(step.detail),
                                        ),
                                )
                                .when_some(step.duration, |el, dur| {
                                    el.child(
                                        div()
                                            .flex_none()
                                            .text_size(px(FS_12))
                                            .text_color(palette.text_subtle())
                                            .child(dur),
                                    )
                                }),
                        )
                }),
            ))
            // 底部「^ 收起」按钮
            .child(
                div()
                    .id(SharedString::from(format!("trace-collapse-{gid}")))
                    .pt(px(S_2))
                    .flex()
                    .items_center()
                    .gap(px(S_4))
                    .text_size(px(FS_12))
                    .text_color(palette.text_subtle())
                    .cursor_pointer()
                    .hover(|s| s.text_color(palette.text()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.fm.toggle_trace_group(&toggle_key_bottom, gid);
                        cx.notify();
                    }))
                    .child(icon(LucideIcon::ChevronUp, 12.0, palette.text_subtle()))
                    .child("收起"),
            )
        })
}

/// 正在使用中的对话界面（左侧极简刻度条 + 居中可折叠时间轴消息流 + 回底按钮 + 一体式「回复...」托盘）。
pub fn render_active_chat_page(
    fm: &FmState,
    palette: FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> impl IntoElement {
    let tab_key = fm.active_tab().path.clone();
    let thread = fm.ensure_chat_thread(&tab_key);
    let draft = &fm.new_chat;
    let reply_value = &fm.chat_reply_input.value;
    let has_text = !reply_value.trim().is_empty();
    let input_text = if reply_value.is_empty() {
        "回复...".to_owned()
    } else if fm.chat_reply_focused {
        format!("{reply_value}|")
    } else {
        reply_value.clone()
    };

    let lower_agent = draft.agent.to_lowercase();
    let agent_color = if lower_agent.contains("claude") {
        rgb(0xd97757)
    } else if lower_agent.contains("pi") {
        rgb(0xa78bfa)
    } else {
        palette.text_muted()
    };

    let project_label = draft
        .project_id
        .and_then(|pid| fm.host_project_by_id(pid))
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "arcpi".to_owned());

    let host_label = match draft.host {
        HostKind::ThisPc => "本机",
        HostKind::Wsl => "WSL",
    };
    let host_icon = match draft.host {
        HostKind::ThisPc => LucideIcon::Laptop,
        HostKind::Wsl => LucideIcon::Terminal,
    };

    div()
        .relative()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .size_full()
        .rounded(px(R_PAPER))
        .bg(palette.surface())
        .border_1()
        .border_color(palette.line())
        .overflow_hidden()
        .flex()
        .flex_col()
        // 左侧极简垂直刻度指示条
        .child(
            div()
                .absolute()
                .left(px(10.0))
                .top(px(0.0))
                .bottom(px(120.0))
                .w(px(14.0))
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(4.0))
                .children((0..30usize).map(|i| {
                    let is_active = i == 25;
                    div()
                        .h(px(1.0))
                        .w(px(if is_active { 12.0 } else { 6.0 }))
                        .bg(if is_active {
                            palette.text_muted()
                        } else {
                            palette.line_strong()
                        })
                })),
        )
        // 中央滚动消息流
        .child(
            div()
                .id("active-chat-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .px(px(S_24))
                .pt(px(S_24))
                .pb(px(S_20))
                .flex()
                .flex_col()
                .items_center()
                .child(
                    div()
                        .w_full()
                        .max_w(px(760.0))
                        .flex()
                        .flex_col()
                        .gap(px(S_20))
                        .children(thread.items.into_iter().map(|item| match item {
                            ChatMessageItem::User { text } => div()
                                .w_full()
                                .flex()
                                .justify_end()
                                .child(
                                    div()
                                        .max_w(px(520.0))
                                        .px(px(14.0))
                                        .py(px(9.0))
                                        .rounded(px(12.0))
                                        .bg(palette.wash_strong())
                                        .text_size(px(FS_14))
                                        .text_color(palette.text())
                                        .child(text),
                                )
                                .into_any_element(),
                            ChatMessageItem::Trace(group) => {
                                render_trace_group(tab_key.clone(), group, &palette, cx)
                                    .into_any_element()
                            }
                            ChatMessageItem::Assistant { parts } => div()
                                .w_full()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(S_2))
                                .text_size(px(FS_14))
                                .text_color(palette.text())
                                .children(parts.into_iter().map(|(is_code, seg)| {
                                    if is_code {
                                        div()
                                            .px(px(5.0))
                                            .py(px(1.0))
                                            .rounded(px(R_4))
                                            .bg(palette.wash_strong())
                                            .text_size(px(FS_12))
                                            .mono_font()
                                            .text_color(palette.text())
                                            .child(seg)
                                            .into_any_element()
                                    } else {
                                        div().child(seg).into_any_element()
                                    }
                                }))
                                .into_any_element(),
                        })),
                ),
        )
        // 底部一体式「回复...」托盘区 + 悬浮回底圆按钮
        .child(
            div()
                .relative()
                .w_full()
                .flex_none()
                .px(px(S_24))
                .pb(px(S_16))
                .flex()
                .flex_col()
                .items_center()
                // 悬浮回底按钮（⌄）
                .child(
                    div()
                        .id("chat-scroll-bottom")
                        .absolute()
                        .top(px(-14.0))
                        .size(px(28.0))
                        .rounded(px(R_FULL))
                        .bg(palette.overlay())
                        .border_1()
                        .border_color(palette.line())
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(palette.wash_strong()))
                        .child(icon(LucideIcon::ChevronDown, 14.0, palette.text_muted())),
                )
                .child(
                    div()
                        .w_full()
                        .max_w(px(760.0))
                        .rounded(px(16.0))
                        .bg(palette.segment_track())
                        .border_1()
                        .border_color(if fm.chat_reply_focused {
                            palette.line_strong()
                        } else {
                            palette.line()
                        })
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        // 内层回复输入卡片
                        .child(
                            div()
                                .w_full()
                                .rounded(px(15.0))
                                .bg(if palette.is_dark {
                                    palette.card()
                                } else {
                                    palette.overlay()
                                })
                                .border_b_1()
                                .border_color(palette.line())
                                .px(px(S_16))
                                .pt(px(12.0))
                                .pb(px(S_12))
                                .flex()
                                .flex_col()
                                .gap(px(S_12))
                                .child(
                                    div()
                                        .id("chat-reply-input")
                                        .w_full()
                                        .min_h(px(40.0))
                                        .text_size(px(FS_14))
                                        .text_color(if has_text {
                                            palette.text()
                                        } else {
                                            palette.text_subtle()
                                        })
                                        .cursor_text()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.fm.chat_reply_focused = true;
                                            this.fm.new_chat.focused = false;
                                            this.fm.search_focused = false;
                                            this.fm.settings.search_focused = false;
                                            this.fm.overlay = None;
                                            cx.notify();
                                        }))
                                        .child(input_text),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(S_8))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(S_4))
                                                .child(
                                                    icon_button(
                                                        "ac-attach-btn",
                                                        LucideIcon::Plus,
                                                        IconButtonSize::Medium,
                                                        matches!(
                                                            fm.overlay,
                                                            Some(FmOverlay::NewChatAttachMenu)
                                                        ),
                                                        true,
                                                        &palette,
                                                    )
                                                    .on_click(cx.listener(
                                                        |this, ev: &gpui::ClickEvent, _, cx| {
                                                            cx.stop_propagation();
                                                            let pos = ev.position();
                                                            this.fm.menu_anchor = Some((
                                                                f32::from(pos.x),
                                                                f32::from(pos.y),
                                                            ));
                                                            this.fm.overlay = match this.fm.overlay
                                                            {
                                                                Some(
                                                                    FmOverlay::NewChatAttachMenu,
                                                                ) => None,
                                                                _ => Some(
                                                                    FmOverlay::NewChatAttachMenu,
                                                                ),
                                                            };
                                                            cx.notify();
                                                        },
                                                    )),
                                                )
                                                .child(
                                                    div()
                                                        .id("ac-approval-btn")
                                                        .h(px(26.0))
                                                        .px(px(S_8))
                                                        .rounded(px(R_8))
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(S_6))
                                                        .text_size(px(FS_13))
                                                        .text_color(palette.text_muted())
                                                        .cursor_pointer()
                                                        .hover(|s| {
                                                            s.bg(palette.wash())
                                                                .text_color(palette.text())
                                                        })
                                                        .on_click(cx.listener(
                                                            |this, ev: &gpui::ClickEvent, _, cx| {
                                                                cx.stop_propagation();
                                                                let pos = ev.position();
                                                                this.fm.menu_anchor = Some((
                                                                    f32::from(pos.x),
                                                                    f32::from(pos.y),
                                                                ));
                                                                this.fm.overlay = match this
                                                                    .fm
                                                                    .overlay
                                                                {
                                                                    Some(
                                                                        FmOverlay::NewChatApprovalMenu,
                                                                    ) => None,
                                                                    _ => Some(
                                                                        FmOverlay::NewChatApprovalMenu,
                                                                    ),
                                                                };
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(icon(
                                                            LucideIcon::Shield,
                                                            14.0,
                                                            palette.text_subtle(),
                                                        ))
                                                        .child(draft.approval.label()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(S_8))
                                                .child(
                                                    div()
                                                        .id("ac-model-btn")
                                                        .h(px(26.0))
                                                        .px(px(S_8))
                                                        .rounded(px(R_8))
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(S_6))
                                                        .text_size(px(FS_13))
                                                        .text_color(palette.text())
                                                        .cursor_pointer()
                                                        .hover(|s| s.bg(palette.wash()))
                                                        .on_click(cx.listener(
                                                            |this, ev: &gpui::ClickEvent, _, cx| {
                                                                cx.stop_propagation();
                                                                let pos = ev.position();
                                                                this.fm.menu_anchor = Some((
                                                                    f32::from(pos.x),
                                                                    f32::from(pos.y),
                                                                ));
                                                                this.fm.overlay = match this
                                                                    .fm
                                                                    .overlay
                                                                {
                                                                    Some(
                                                                        FmOverlay::NewChatModelMenu,
                                                                    ) => None,
                                                                    _ => Some(
                                                                        FmOverlay::NewChatModelMenu,
                                                                    ),
                                                                };
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(
                                                            svg()
                                                                .path(agent_icon_path(&draft.agent))
                                                                .size(px(14.0))
                                                                .flex_none()
                                                                .text_color(agent_color),
                                                        )
                                                        .child(draft.model_button_label())
                                                        .child(icon(
                                                            LucideIcon::ChevronDown,
                                                            12.0,
                                                            palette.text_subtle(),
                                                        )),
                                                )
                                                .child(
                                                    div()
                                                        .id("ac-send-btn")
                                                        .size(px(28.0))
                                                        .rounded(px(R_FULL))
                                                        .bg(if has_text {
                                                            palette.signal()
                                                        } else {
                                                            palette.wash_strong()
                                                        })
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .when(has_text, |el| el.cursor_pointer())
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            if this.fm.submit_chat_reply() {
                                                                cx.notify();
                                                            }
                                                        }))
                                                        .child(icon(
                                                            LucideIcon::ArrowUp,
                                                            14.0,
                                                            if has_text {
                                                                palette.on_accent
                                                            } else {
                                                                palette.text_disabled()
                                                            },
                                                        )),
                                                ),
                                        ),
                                ),
                        )
                        // 托盘底部元信息条（严格遵守 P6：不放 Git 分支/提交标识）
                        .child(
                            div()
                                .w_full()
                                .px(px(S_12))
                                .py(px(S_8))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(S_12))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_12))
                                        .child(
                                            div()
                                                .id("ac-host-btn")
                                                .h(px(24.0))
                                                .px(px(S_6))
                                                .rounded(px(R_8))
                                                .flex()
                                                .items_center()
                                                .gap(px(S_6))
                                                .text_size(px(FS_12))
                                                .text_color(palette.text_muted())
                                                .cursor_pointer()
                                                .hover(|s| {
                                                    s.bg(palette.wash()).text_color(palette.text())
                                                })
                                                .on_click(cx.listener(
                                                    |this, ev: &gpui::ClickEvent, _, cx| {
                                                        cx.stop_propagation();
                                                        let pos = ev.position();
                                                        this.fm.menu_anchor = Some((
                                                            f32::from(pos.x),
                                                            f32::from(pos.y),
                                                        ));
                                                        this.fm.overlay = match this.fm.overlay {
                                                            Some(FmOverlay::NewChatHostMenu) => {
                                                                None
                                                            }
                                                            _ => Some(FmOverlay::NewChatHostMenu),
                                                        };
                                                        cx.notify();
                                                    },
                                                ))
                                                .child(icon(host_icon, 13.0, palette.text_subtle()))
                                                .child(host_label),
                                        )
                                        .child(
                                            div()
                                                .id("ac-project-btn")
                                                .h(px(24.0))
                                                .px(px(S_6))
                                                .rounded(px(R_8))
                                                .flex()
                                                .items_center()
                                                .gap(px(S_6))
                                                .text_size(px(FS_12))
                                                .text_color(palette.text_muted())
                                                .cursor_pointer()
                                                .hover(|s| {
                                                    s.bg(palette.wash()).text_color(palette.text())
                                                })
                                                .on_click(cx.listener(
                                                    |this, ev: &gpui::ClickEvent, _, cx| {
                                                        cx.stop_propagation();
                                                        let pos = ev.position();
                                                        this.fm.menu_anchor = Some((
                                                            f32::from(pos.x),
                                                            f32::from(pos.y),
                                                        ));
                                                        this.fm.overlay = match this.fm.overlay {
                                                            Some(FmOverlay::NewChatProjectMenu) => {
                                                                this.fm
                                                                    .new_chat
                                                                    .project_search_focused = false;
                                                                None
                                                            }
                                                            _ => {
                                                                this.fm
                                                                    .new_chat
                                                                    .project_search
                                                                    .value
                                                                    .clear();
                                                                this.fm
                                                                    .new_chat
                                                                    .project_search_focused = true;
                                                                this.fm.chat_reply_focused = false;
                                                                Some(FmOverlay::NewChatProjectMenu)
                                                            }
                                                        };
                                                        cx.notify();
                                                    },
                                                ))
                                                .child(render_folder_icon(&palette, 13.0, false))
                                                .child(project_label),
                                        ),
                                )
                                // 右侧速率与上下文占比（Mock 占位）
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_12))
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .child(format!("{} tok/s", thread.tok_per_sec))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(S_4))
                                                .child(
                                                    div()
                                                        .size(px(11.0))
                                                        .rounded(px(R_FULL))
                                                        .border_1()
                                                        .border_color(palette.line_strong())
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .child(
                                                            div()
                                                                .size(px(4.0))
                                                                .rounded(px(R_FULL))
                                                                .bg(palette.text_subtle()),
                                                        ),
                                                )
                                                .child(format!("{}%", thread.context_pct)),
                                        ),
                                ),
                        ),
                ),
        )
}
