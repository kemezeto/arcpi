use gpui::{div, prelude::*, px, rgb, svg, Context, ScrollHandle, SharedString};

use crate::components::{icon, icon_button, IconButtonSize};
use crate::fm_state::{
    ChatMessageItem, DiffLineKind, FmOverlay, FmState, HostKind, ToastNotice, TraceGroup,
    TraceKind, TraceStep,
};
use crate::fm_views::render_folder_icon;
use crate::icons::{agent_icon_path, LucideIcon};
use crate::motion::{fade_in_slide, fisheye_weight, BASE};
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, UiFont as _, FS_12, FS_13, FS_14, FS_15, FW_STRONG, R_4, R_8, R_FULL, R_PAPER, S_12,
    S_16, S_2, S_20, S_24, S_4, S_6, S_8,
};

fn trace_glyph(kind: TraceKind) -> LucideIcon {
    match kind {
        TraceKind::Thought => LucideIcon::Brain,
        TraceKind::ReadFile => LucideIcon::FileText,
        TraceKind::RunCommand => LucideIcon::Terminal,
        TraceKind::CallTool => LucideIcon::Wrench,
        TraceKind::EditFile => LucideIcon::Pencil,
        TraceKind::SearchFiles => LucideIcon::Search,
        TraceKind::WebFetch => LucideIcon::Globe,
    }
}

fn render_mini_icon_badge(glyph: LucideIcon, palette: &FmPalette) -> impl IntoElement {
    div()
        .size(px(20.0))
        .rounded(px(R_4 + 1.0))
        .bg(palette.wash())
        .border_1()
        .border_color(palette.line())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .child(icon(glyph, 12.0, palette.text_subtle()))
}

fn copy_toast(this: &mut ArcPiShell, msg: &'static str) {
    this.fm.toast = Some(ToastNotice {
        message: msg.to_owned(),
        can_undo: false,
    });
}

/// 单个可展开时间轴步骤卡片（覆盖图 2 思考 / 图 3 读取 / 图 4 运行 / 图 5 编辑 及补充工具状态）。
fn render_trace_step(
    thread_key: String,
    group_id: u64,
    step: TraceStep,
    is_first: bool,
    is_last: bool,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> impl IntoElement {
    let sid = step.id;
    let expanded = step.expanded;
    let dot_color = if palette.is_dark {
        rgb(0xc88a78)
    } else {
        rgb(0xd49684)
    };
    let is_mono_hdr = !matches!(step.kind, TraceKind::Thought | TraceKind::CallTool);
    let key_toggle = thread_key.clone();
    let key_collapse = thread_key.clone();
    let key_orig = thread_key.clone();
    let key_trans = thread_key.clone();
    let key_body = thread_key;

    let collapsed_row = div()
        .id(SharedString::from(format!("tstep-row-{group_id}-{sid}")))
        .w_full()
        .min_h(px(30.0))
        .py(px(4.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_12))
        .cursor_pointer()
        .hover(|s| s.opacity(0.88))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.fm.toggle_trace_step(&key_toggle, group_id, sid);
            cx.notify();
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(S_8))
                .overflow_hidden()
                .child(render_mini_icon_badge(trace_glyph(step.kind), palette))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(FS_14))
                        .text_color(palette.text_muted())
                        .child(step.label.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(FS_13))
                        .text_color(palette.text_subtle())
                        .when(is_mono_hdr, |d| d.mono_font())
                        .truncate()
                        .child(step.detail.clone()),
                )
                .when(step.kind == TraceKind::EditFile, |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(S_4))
                            .text_size(px(FS_13))
                            .child(
                                div()
                                    .text_color(rgb(0x22c55e))
                                    .child(format!("+{}", step.additions)),
                            )
                            .child(
                                div()
                                    .text_color(rgb(0xef4444))
                                    .child(format!("-{}", step.deletions)),
                            ),
                    )
                }),
        )
        .when_some(step.duration.clone(), |el, dur| {
            el.child(
                div()
                    .flex_none()
                    .text_size(px(FS_13))
                    .text_color(palette.text_subtle())
                    .child(dur),
            )
        });

    let expanded_card = if expanded {
        let card_bg = if palette.is_dark {
            palette.card()
        } else {
            palette.overlay()
        };
        let mut body = div()
            .relative()
            .w_full()
            .my(px(S_4))
            .rounded(px(12.0))
            .bg(card_bg)
            .border_1()
            .border_color(palette.line())
            .overflow_hidden()
            .flex()
            .flex_col();

        // 卡片标题行
        let hdr = div()
            .id(SharedString::from(format!("tstep-hdr-{group_id}-{sid}")))
            .w_full()
            .px(px(14.0))
            .py(px(10.0))
            .border_b_1()
            .border_color(palette.line())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(S_8))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.fm.toggle_trace_step(&key_collapse, group_id, sid);
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(S_8))
                    .overflow_hidden()
                    .child(render_mini_icon_badge(trace_glyph(step.kind), palette))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(FS_14))
                            .font_weight(FW_STRONG)
                            .text_color(palette.text())
                            .child(step.label.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(FS_13))
                            .text_color(palette.text_muted())
                            .when(is_mono_hdr, |d| d.mono_font())
                            .truncate()
                            .child(step.detail.clone()),
                    )
                    .when(step.kind == TraceKind::EditFile, |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(S_6))
                                .text_size(px(FS_13))
                                .font_weight(FW_STRONG)
                                .child(
                                    div()
                                        .text_color(rgb(0x22c55e))
                                        .child(format!("+{}", step.additions)),
                                )
                                .child(
                                    div()
                                        .text_color(rgb(0xef4444))
                                        .child(format!("-{}", step.deletions)),
                                ),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(S_8))
                    // 图 2：思考卡片右上角「原文 | 译文」分段开关
                    .when(step.kind == TraceKind::Thought, |el| {
                        el.child(
                            div()
                                .p(px(2.0))
                                .rounded(px(R_8))
                                .bg(palette.segment_track())
                                .border_1()
                                .border_color(palette.line())
                                .flex()
                                .items_center()
                                .child(
                                    div()
                                        .id(SharedString::from(format!(
                                            "think-orig-{group_id}-{sid}"
                                        )))
                                        .px(px(S_8))
                                        .py(px(2.0))
                                        .rounded(px(R_4 + 1.0))
                                        .bg(if !step.show_translation {
                                            palette.segment_thumb()
                                        } else {
                                            palette.clear().into()
                                        })
                                        .text_size(px(FS_12))
                                        .text_color(if !step.show_translation {
                                            palette.text()
                                        } else {
                                            palette.text_muted()
                                        })
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.fm.set_trace_step_translation(
                                                &key_orig, group_id, sid, false,
                                            );
                                            cx.notify();
                                        }))
                                        .child("原文"),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!(
                                            "think-trans-{group_id}-{sid}"
                                        )))
                                        .px(px(S_8))
                                        .py(px(2.0))
                                        .rounded(px(R_4 + 1.0))
                                        .bg(if step.show_translation {
                                            palette.segment_thumb()
                                        } else {
                                            palette.clear().into()
                                        })
                                        .text_size(px(FS_12))
                                        .text_color(if step.show_translation {
                                            palette.text()
                                        } else {
                                            palette.text_muted()
                                        })
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.fm.set_trace_step_translation(
                                                &key_trans, group_id, sid, true,
                                            );
                                            cx.notify();
                                        }))
                                        .child("译文"),
                                ),
                        )
                    })
                    .when_some(step.duration.clone(), |el, dur| {
                        el.child(
                            div()
                                .text_size(px(FS_13))
                                .text_color(palette.text_subtle())
                                .child(dur),
                        )
                    })
                    .child(icon(LucideIcon::ChevronUp, 13.0, palette.text_subtle())),
            );
        body = body.child(hdr);

        // 根据步骤类型渲染图 2~5 对应细节体
        match step.kind {
            // 图 2：思考卡片正文 + 展开/收起
            TraceKind::Thought => {
                let paras = if step.show_translation && !step.thought_translated.is_empty() {
                    &step.thought_translated
                } else {
                    &step.thought_body
                };
                let visible_count = if step.body_expanded || paras.len() <= 5 {
                    paras.len()
                } else {
                    5
                };
                let has_more = paras.len() > 5;
                body =
                    body.child(
                        div()
                            .px(px(14.0))
                            .py(px(12.0))
                            .flex()
                            .flex_col()
                            .gap(px(S_8))
                            .children(paras.iter().take(visible_count).enumerate().map(
                                |(pi, line)| {
                                    div()
                                        .text_size(px(FS_14))
                                        .italic()
                                        .text_color(if pi == 0 {
                                            palette.text()
                                        } else {
                                            palette.text_muted()
                                        })
                                        .child(line.clone())
                                },
                            ))
                            .when(has_more, |el| {
                                el.child(
                                    div()
                                        .id(SharedString::from(format!(
                                            "think-body-toggle-{group_id}-{sid}"
                                        )))
                                        .pt(px(S_4))
                                        .text_size(px(FS_13))
                                        .text_color(palette.text_muted())
                                        .cursor_pointer()
                                        .hover(|s| s.text_color(palette.text()))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.fm
                                                .toggle_trace_step_body(&key_body, group_id, sid);
                                            cx.notify();
                                        }))
                                        .child(if step.body_expanded {
                                            "收起"
                                        } else {
                                            "展开"
                                        }),
                                )
                            }),
                    );
            }
            // 图 3：读取文件带行号代码块 + 复制按钮 + 再显示 N 行
            TraceKind::ReadFile => {
                body = body.child(
                    div()
                        .px(px(14.0))
                        .py(px(12.0))
                        .flex()
                        .flex_col()
                        .gap(px(S_8))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(FS_13))
                                        .text_color(palette.text_subtle())
                                        .child("内容"),
                                )
                                .child(
                                    icon_button(
                                        format!("copy-read-{group_id}-{sid}"),
                                        LucideIcon::ClipboardPaste,
                                        IconButtonSize::Compact,
                                        false,
                                        true,
                                        palette,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            copy_toast(this, "Mock：已复制文件内容");
                                            cx.notify();
                                        },
                                    )),
                                ),
                        )
                        .child(div().flex().flex_col().gap(px(3.0)).children(
                            step.lines.iter().map(|(ln, text, _)| {
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(S_12))
                                    .mono_font()
                                    .text_size(px(FS_13))
                                    .child(
                                        div()
                                            .w(px(28.0))
                                            .flex()
                                            .justify_end()
                                            .text_color(palette.text_subtle())
                                            .child(ln.map(|n| n.to_string()).unwrap_or_default()),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_color(palette.text())
                                            .truncate()
                                            .child(text.clone()),
                                    )
                            }),
                        ))
                        .when_some(step.extra_lines_note.clone(), |el, note| {
                            el.child(
                                div()
                                    .pt(px(S_4))
                                    .text_size(px(FS_13))
                                    .text_color(palette.text_subtle())
                                    .child(note),
                            )
                        }),
                );
            }
            // 图 4：运行命令（命令 + 复制，输出 + 复制）
            TraceKind::RunCommand => {
                body =
                    body.child(
                        div()
                            .px(px(14.0))
                            .py(px(12.0))
                            .flex()
                            .flex_col()
                            .gap(px(S_12))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(S_6))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                div()
                                                    .text_size(px(FS_13))
                                                    .text_color(palette.text_subtle())
                                                    .child("命令"),
                                            )
                                            .child(
                                                icon_button(
                                                    format!("copy-cmd-{group_id}-{sid}"),
                                                    LucideIcon::ClipboardPaste,
                                                    IconButtonSize::Compact,
                                                    false,
                                                    true,
                                                    palette,
                                                )
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    copy_toast(this, "Mock：已复制命令");
                                                    cx.notify();
                                                })),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .p(px(S_8))
                                            .rounded(px(R_8))
                                            .bg(palette.wash())
                                            .mono_font()
                                            .text_size(px(FS_13))
                                            .text_color(palette.text())
                                            .child(
                                                step.command_text
                                                    .clone()
                                                    .unwrap_or_else(|| step.detail.clone()),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(S_6))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                div()
                                                    .text_size(px(FS_13))
                                                    .text_color(palette.text_subtle())
                                                    .child("输出"),
                                            )
                                            .child(
                                                icon_button(
                                                    format!("copy-out-{group_id}-{sid}"),
                                                    LucideIcon::ClipboardPaste,
                                                    IconButtonSize::Compact,
                                                    false,
                                                    true,
                                                    palette,
                                                )
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    copy_toast(this, "Mock：已复制输出");
                                                    cx.notify();
                                                })),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(3.0))
                                            .mono_font()
                                            .text_size(px(FS_13))
                                            .text_color(palette.text_muted())
                                            .children(step.lines.iter().map(|(_, text, _)| {
                                                div().truncate().child(text.clone())
                                            })),
                                    ),
                            ),
                    );
            }
            // 图 5：编辑文件红绿 Diff（左侧 3px 状态条 + 行号）
            TraceKind::EditFile => {
                let del_bg = if palette.is_dark {
                    gpui::rgba(0xef444422)
                } else {
                    gpui::rgba(0xfee2e2cc)
                };
                let add_bg = if palette.is_dark {
                    gpui::rgba(0x22c55e22)
                } else {
                    gpui::rgba(0xdcfce7cc)
                };
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .px(px(14.0))
                                .py(px(8.0))
                                .text_size(px(FS_13))
                                .text_color(palette.text_subtle())
                                .child("更改"),
                        )
                        .children(step.lines.iter().map(|(ln, text, kind)| {
                            let (bg, bar, num_color) = match kind {
                                DiffLineKind::Removed => (del_bg, rgb(0xef4444), rgb(0xdc2626)),
                                DiffLineKind::Added => (add_bg, rgb(0x22c55e), rgb(0x16a34a)),
                                DiffLineKind::Context => (
                                    gpui::rgba(0x00000000),
                                    gpui::rgb(0x000000),
                                    palette.text_subtle(),
                                ),
                            };
                            div()
                                .w_full()
                                .bg(bg)
                                .flex()
                                .items_stretch()
                                .child(
                                    div()
                                        .w(px(3.0))
                                        .flex_none()
                                        .when(*kind != DiffLineKind::Context, |b| b.bg(bar)),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .px(px(S_12))
                                        .py(px(3.0))
                                        .flex()
                                        .items_center()
                                        .gap(px(S_12))
                                        .mono_font()
                                        .text_size(px(FS_13))
                                        .child(
                                            div()
                                                .w(px(22.0))
                                                .flex()
                                                .justify_end()
                                                .text_color(num_color)
                                                .child(
                                                    ln.map(|n| n.to_string()).unwrap_or_default(),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_color(palette.text())
                                                .truncate()
                                                .child(text.clone()),
                                        ),
                                )
                        })),
                );
            }
            // 补充状态：调用工具 / 搜索文件 / 联网检索
            TraceKind::CallTool | TraceKind::SearchFiles | TraceKind::WebFetch => {
                body = body.child(
                    div()
                        .px(px(14.0))
                        .py(px(12.0))
                        .text_size(px(FS_13))
                        .text_color(palette.text_muted())
                        .child(format!("执行详情（Mock）：{}", step.detail)),
                );
            }
        }

        // 第 11 条：流畅淡入过渡动画（零新增依赖，复用 motion.rs）
        let anim_id = SharedString::from(format!("tstep-anim-{group_id}-{sid}"));
        Some(fade_in_slide(body, anim_id, 0.0, 5.0, BASE))
    } else {
        None
    };

    div()
        .w_full()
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
                        .h(px(14.0))
                        .when(!is_first, |l| l.bg(palette.line_strong())),
                )
                .child(
                    div()
                        .size(px(7.0))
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
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(if let Some(card) = expanded_card {
                    card.into_any_element()
                } else {
                    collapsed_row.into_any_element()
                }),
        )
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
    let toggle_key_bottom = thread_key.clone();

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
                .gap(px(S_8))
                .text_size(px(FS_14))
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
                    14.0,
                    palette.text_subtle(),
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(3.0))
                        .child(render_mini_icon_badge(LucideIcon::FileText, palette))
                        .child(render_mini_icon_badge(LucideIcon::Terminal, palette))
                        .child(render_mini_icon_badge(LucideIcon::Brain, palette)),
                )
                .child(div().min_w_0().truncate().child(group.summary)),
        )
        .when(expanded, |el| {
            let count = group.steps.len();
            el.child(div().w_full().pl(px(4.0)).flex().flex_col().children(
                group.steps.into_iter().enumerate().map(|(si, step)| {
                    render_trace_step(
                        thread_key.clone(),
                        gid,
                        step,
                        si == 0,
                        si + 1 == count,
                        palette,
                        cx,
                    )
                }),
            ))
            .child(
                div()
                    .id(SharedString::from(format!("trace-collapse-{gid}")))
                    .pt(px(S_4))
                    .flex()
                    .items_center()
                    .gap(px(S_4))
                    .text_size(px(FS_13))
                    .text_color(palette.text_subtle())
                    .cursor_pointer()
                    .hover(|s| s.text_color(palette.text()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.fm.toggle_trace_group(&toggle_key_bottom, gid);
                        cx.notify();
                    }))
                    .child(icon(LucideIcon::ChevronUp, 13.0, palette.text_subtle()))
                    .child("收起"),
            )
        })
}

/// 正在使用中的对话界面（大字号可读排版 + 零依赖弹簧磁吸鱼眼导航条 + 真实 ScrollHandle 跳转 + 图 2~10 完整细节）。
pub fn render_active_chat_page(
    fm: &FmState,
    chat_scroll: &ScrollHandle,
    nav_wave_center: f32,
    nav_open_t: f32,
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
        rgb(0x60a5fa)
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

    let nav_key_leave = tab_key.clone();
    let nav_open = thread.nav_open;
    let nav_active = thread.nav_active_idx;
    let nav_hover = thread.nav_hover_tick;
    let nav_items = thread.nav_items.clone();
    let nav_item_count = nav_items.len();
    let last_msg_idx = thread.items.len().saturating_sub(1);
    let git_branch_opt = thread.git_branch.clone();
    let git_ahead = thread.git_ahead;

    let tick_count: usize = 24;
    let active_tick = if nav_item_count <= 1 {
        tick_count / 2
    } else {
        (nav_active * (tick_count - 1)) / (nav_item_count - 1)
    };
    let show_nav_card = nav_open || nav_open_t > 0.01;
    let nav_hover_strength = nav_open_t.clamp(0.0, 1.0);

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
        // 中央滚动消息流（每条消息直接挂在 track_scroll 下，确保 scroll_to_item 精准跳转）
        .child(
            div()
                .id("active-chat-scroll")
                .track_scroll(chat_scroll)
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .pl(px(40.0))
                .pr(px(S_24))
                .pt(px(S_24))
                .pb(px(S_24))
                .flex()
                .flex_col()
                .children(thread.items.into_iter().enumerate().map(|(mi, item)| {
                    let inner = match item {
                                // 图 6：用户气泡悬浮显示来源、时间、编辑与复制图标
                                ChatMessageItem::User {
                                    text,
                                    source,
                                    timestamp,
                                } => {
                                    let grp: SharedString = format!("user-msg-{mi}").into();
                                    div()
                                        .w_full()
                                        .group(grp.clone())
                                        .flex()
                                        .flex_col()
                                        .items_end()
                                        .gap(px(S_4))
                                        .child(
                                            div()
                                                .max_w(px(560.0))
                                                .px(px(16.0))
                                                .py(px(10.0))
                                                .rounded(px(14.0))
                                                .bg(palette.wash_strong())
                                                .text_size(px(FS_15))
                                                .text_color(palette.text())
                                                .child(text),
                                        )
                                        .child(
                                            div()
                                                .invisible()
                                                .group_hover(grp, |s| s.visible())
                                                .flex()
                                                .items_center()
                                                .gap(px(S_8))
                                                .text_size(px(FS_13))
                                                .text_color(palette.text_subtle())
                                                .child(format!("从 {source} 发送 · {timestamp}"))
                                                .child(
                                                    icon_button(
                                                        format!("usr-edit-{mi}"),
                                                        LucideIcon::Pencil,
                                                        IconButtonSize::Compact,
                                                        false,
                                                        true,
                                                        &palette,
                                                    )
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.fm.chat_reply_focused = true;
                                                        copy_toast(this, "Mock：编辑历史输入占位");
                                                        cx.notify();
                                                    })),
                                                )
                                                .child(
                                                    icon_button(
                                                        format!("usr-copy-{mi}"),
                                                        LucideIcon::ClipboardPaste,
                                                        IconButtonSize::Compact,
                                                        false,
                                                        true,
                                                        &palette,
                                                    )
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        copy_toast(this, "Mock：已复制用户输入");
                                                        cx.notify();
                                                    })),
                                                ),
                                        )
                                        .into_any_element()
                                }
                                ChatMessageItem::Trace(group) => {
                                    render_trace_group(tab_key.clone(), group, &palette, cx)
                                        .into_any_element()
                                }
                                // 图 7：输出正文悬浮时下方显示复制、分支、时间/用时/token 信息
                                ChatMessageItem::Assistant { parts, meta } => {
                                    let grp: SharedString = format!("asst-msg-{mi}").into();
                                    div()
                                        .w_full()
                                        .group(grp.clone())
                                        .flex()
                                        .flex_col()
                                        .gap(px(S_8))
                                        .child(
                                            div()
                                                .w_full()
                                                .flex()
                                                .flex_wrap()
                                                .items_center()
                                                .gap(px(S_2))
                                                .text_size(px(FS_15))
                                                .text_color(palette.text())
                                                .children(parts.into_iter().map(|(is_code, seg)| {
                                                    if is_code {
                                                        div()
                                                            .px(px(6.0))
                                                            .py(px(1.0))
                                                            .rounded(px(R_4))
                                                            .bg(palette.wash_strong())
                                                            .text_size(px(FS_13))
                                                            .mono_font()
                                                            .text_color(palette.text())
                                                            .child(seg)
                                                            .into_any_element()
                                                    } else {
                                                        div().child(seg).into_any_element()
                                                    }
                                                })),
                                        )
                                        .child(
                                            div()
                                                .invisible()
                                                .group_hover(grp, |s| s.visible())
                                                .flex()
                                                .items_center()
                                                .gap(px(S_8))
                                                .text_size(px(FS_13))
                                                .text_color(palette.text_subtle())
                                                .child(
                                                    icon_button(
                                                        format!("asst-copy-{mi}"),
                                                        LucideIcon::ClipboardPaste,
                                                        IconButtonSize::Compact,
                                                        false,
                                                        true,
                                                        &palette,
                                                    )
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        copy_toast(this, "Mock：已复制输出内容");
                                                        cx.notify();
                                                    })),
                                                )
                                                .child(
                                                    icon_button(
                                                        format!("asst-fork-{mi}"),
                                                        LucideIcon::ArrowUpDown,
                                                        IconButtonSize::Compact,
                                                        false,
                                                        true,
                                                        &palette,
                                                    )
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        copy_toast(this, "Mock：分叉对话占位");
                                                        cx.notify();
                                                    })),
                                                )
                                                .child(meta),
                                        )
                                        .into_any_element()
                                }
                            };
                    div()
                        .w_full()
                        .flex()
                        .justify_center()
                        .pb(px(S_20))
                        .child(div().w_full().max_w(px(820.0)).child(inner))
                })),
        )
        // Codex 风格磁吸鱼眼左侧对话导航栏（悬浮展开曲线 + 实时预览卡片 + 点击精准滚动跳转）
        .child(
            div()
                .id("chat-nav-zone")
                .absolute()
                .left(px(4.0))
                .top(px(28.0))
                .bottom(px(148.0))
                .flex()
                .items_center()
                .gap(px(S_8))
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if !*hovered {
                        this.fm.set_chat_nav_hover(&nav_key_leave, None, false);
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .id("chat-nav-ruler")
                        .w(px(28.0))
                        .h_full()
                        .pl(px(4.0))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .children((0..tick_count).map(|i| {
                            let dist = (i as f32 - nav_wave_center).abs();
                            let wave = fisheye_weight(dist, 2.05);
                            let is_active = i == active_tick;
                            let is_hover = nav_hover == Some(i);
                            let base_w = if is_active { 14.0 } else { 5.0 };
                            let w =
                                base_w + (24.0 - base_w) * wave * (0.45 + 0.55 * nav_hover_strength);
                            let h = 1.0
                                + 1.3 * wave * nav_hover_strength
                                + if is_active { 0.7 } else { 0.0 };
                            let bar_color = if is_hover || is_active || wave > 0.78 {
                                palette.text()
                            } else if wave > 0.35 && nav_hover_strength > 0.1 {
                                palette.text_muted()
                            } else {
                                palette.line_strong()
                            };
                            let mapped_turn = if nav_item_count <= 1 {
                                0
                            } else {
                                (i * (nav_item_count - 1) + (tick_count - 1) / 2)
                                    / (tick_count - 1)
                            };
                            let jump_idx = nav_items
                                .get(mapped_turn)
                                .map(|c| c.item_idx)
                                .unwrap_or(0);
                            let key_hov = tab_key.clone();
                            let key_clk = tab_key.clone();
                            div()
                                .id(SharedString::from(format!("chat-nav-tick-{i}")))
                                .w_full()
                                .h(px(10.0))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                    if *hovered {
                                        this.fm.set_chat_nav_hover(&key_hov, Some(i), true);
                                        cx.notify();
                                    }
                                }))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.fm.select_chat_nav_item(&key_clk, mapped_turn);
                                    this.chat_scroll.scroll_to_item(jump_idx);
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .w(px(w))
                                        .h(px(h))
                                        .rounded(px(R_FULL))
                                        .bg(bar_color),
                                )
                        })),
                )
                .when(show_nav_card, |el| {
                    let hover_turn = nav_hover.map(|t| {
                        if nav_item_count <= 1 {
                            0
                        } else {
                            (t * (nav_item_count - 1) + (tick_count - 1) / 2) / (tick_count - 1)
                        }
                    });
                    let card = div()
                        .id("chat-nav-card-scroll")
                        .relative()
                        .left(px(-14.0 * (1.0 - nav_hover_strength)))
                        .opacity(nav_hover_strength)
                        .w(px(320.0))
                        .max_h(px(380.0))
                        .p(px(S_6))
                        .rounded(px(14.0))
                        .bg(palette.overlay())
                        .border_1()
                        .border_color(palette.line_strong())
                        .shadow(palette.elev_menu())
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .children(nav_items.into_iter().enumerate().map(|(idx, item)| {
                            let highlighted = hover_turn.unwrap_or(nav_active) == idx;
                            let pick_key = tab_key.clone();
                            let jump_idx = item.item_idx;
                            div()
                                .id(SharedString::from(format!("chat-nav-item-{idx}")))
                                .h(px(34.0))
                                .px(px(S_12))
                                .rounded(px(R_8))
                                .bg(if highlighted {
                                    palette.wash_strong()
                                } else {
                                    palette.clear().into()
                                })
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_between()
                                .gap(px(S_12))
                                .cursor_pointer()
                                .when(!highlighted, |r| r.hover(|s| s.bg(palette.wash())))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.fm.select_chat_nav_item(&pick_key, idx);
                                    this.chat_scroll.scroll_to_item(jump_idx);
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(FS_14))
                                        .text_color(if highlighted {
                                            palette.text()
                                        } else {
                                            palette.text_muted()
                                        })
                                        .truncate()
                                        .child(item.label),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(FS_13))
                                        .text_color(palette.text_subtle())
                                        .child(item.date),
                                )
                        }));
                    el.child(card)
                }),
        )
        // 底部一体式「回复...」托盘区 + 悬浮回底按钮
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
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.chat_scroll.scroll_to_item(last_msg_idx);
                            cx.notify();
                        }))
                        .child(icon(LucideIcon::ChevronDown, 14.0, palette.text_muted())),
                )
                .child(
                    div()
                        .w_full()
                        .max_w(px(820.0))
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
                                        .min_h(px(42.0))
                                        .text_size(px(FS_15))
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
                                                        .h(px(28.0))
                                                        .px(px(S_8))
                                                        .rounded(px(R_8))
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(S_6))
                                                        .text_size(px(FS_14))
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
                                                        .h(px(28.0))
                                                        .px(px(S_8))
                                                        .rounded(px(R_8))
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(S_6))
                                                        .text_size(px(FS_14))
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
                                                        .size(px(30.0))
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
                                                            15.0,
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
                        // 托盘底部元信息条
                        // 第 7 条：进入正式对话后「本机」与项目名变为静态不可弹窗标签
                        // 第 8 条：有 Git 时显示分支按钮弹窗（纯 UI Mock）
                        // 第 9/10 条：右侧速度和上下文按钮分别弹出图 9 / 图 10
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
                                        // 静态本机/WSL 标签（不可点击弹窗）
                                        .child(
                                            div()
                                                .h(px(26.0))
                                                .px(px(S_6))
                                                .flex()
                                                .items_center()
                                                .gap(px(S_6))
                                                .text_size(px(FS_13))
                                                .text_color(palette.text_muted())
                                                .child(icon(host_icon, 14.0, palette.text_subtle()))
                                                .child(host_label),
                                        )
                                        // 静态项目文件夹标签（不可点击弹窗）
                                        .child(
                                            div()
                                                .h(px(26.0))
                                                .px(px(S_6))
                                                .flex()
                                                .items_center()
                                                .gap(px(S_6))
                                                .text_size(px(FS_13))
                                                .text_color(palette.text_muted())
                                                .child(render_folder_icon(&palette, 14.0, false))
                                                .child(project_label),
                                        )
                                        // 第 8 条 / 图 8：条件显示 Git 分支按钮（Mock UI）
                                        .when_some(git_branch_opt, |el, branch| {
                                            el.child(
                                                div()
                                                    .id("ac-git-btn")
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
                                                            this.fm.overlay = match this.fm.overlay
                                                            {
                                                                Some(FmOverlay::ChatGitMenu) => {
                                                                    None
                                                                }
                                                                _ => Some(FmOverlay::ChatGitMenu),
                                                            };
                                                            cx.notify();
                                                        },
                                                    ))
                                                    .child(icon(
                                                        LucideIcon::ArrowUpDown,
                                                        13.0,
                                                        palette.text_subtle(),
                                                    ))
                                                    .child(branch)
                                                    .when(git_ahead > 0, |d| {
                                                        d.child(
                                                            div()
                                                                .text_size(px(FS_12))
                                                                .text_color(palette.text_subtle())
                                                                .child(format!("↑{git_ahead}")),
                                                        )
                                                    }),
                                            )
                                        }),
                                )
                                // 右侧：速度按钮（图 9）+ 上下文按钮（图 10）
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_8))
                                        .child(
                                            div()
                                                .id("ac-speed-btn")
                                                .h(px(26.0))
                                                .px(px(S_8))
                                                .rounded(px(R_8))
                                                .bg(if matches!(
                                                    fm.overlay,
                                                    Some(FmOverlay::ChatSpeedMenu)
                                                ) {
                                                    palette.wash_strong()
                                                } else {
                                                    palette.clear().into()
                                                })
                                                .flex()
                                                .items_center()
                                                .gap(px(S_6))
                                                .text_size(px(FS_13))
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
                                                            Some(FmOverlay::ChatSpeedMenu) => None,
                                                            _ => Some(FmOverlay::ChatSpeedMenu),
                                                        };
                                                        cx.notify();
                                                    },
                                                ))
                                                .child(icon(
                                                    LucideIcon::Radio,
                                                    13.0,
                                                    palette.text_subtle(),
                                                ))
                                                .child(format!("{} tok/s", thread.tok_per_sec)),
                                        )
                                        .child(
                                            div()
                                                .id("ac-context-btn")
                                                .h(px(26.0))
                                                .px(px(S_8))
                                                .rounded(px(R_8))
                                                .bg(if matches!(
                                                    fm.overlay,
                                                    Some(FmOverlay::ChatContextMenu)
                                                ) {
                                                    palette.wash_strong()
                                                } else {
                                                    palette.clear().into()
                                                })
                                                .flex()
                                                .items_center()
                                                .gap(px(S_6))
                                                .text_size(px(FS_13))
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
                                                            Some(FmOverlay::ChatContextMenu) => {
                                                                None
                                                            }
                                                            _ => Some(FmOverlay::ChatContextMenu),
                                                        };
                                                        cx.notify();
                                                    },
                                                ))
                                                .child(
                                                    div()
                                                        .size(px(12.0))
                                                        .rounded(px(R_FULL))
                                                        .border_1()
                                                        .border_color(palette.line_strong())
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .child(
                                                            div()
                                                                .size(px(5.0))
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
