use gpui::{div, prelude::*, px, rgb, rgba, Context, Rgba, SharedString};

use crate::components::{icon, icon_button, IconButtonSize};
use crate::fm_state::{DiffLineKind, ToastNotice, TraceGroup, TraceKind, TraceStep};
use crate::icons::LucideIcon;
use crate::motion::{fade_in_slide, BASE, FAST};
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, UiFont as _, FS_12, FS_13, FS_14, FW_STRONG, R_12, R_4, R_8, R_FULL, S_12, S_2, S_4,
    S_6, S_8,
};

struct KindStyle {
    glyph: LucideIcon,
    short_label: &'static str,
    accent: Rgba,
    tint: Rgba,
}

fn kind_style(kind: TraceKind, palette: &FmPalette) -> KindStyle {
    let dark = palette.is_dark;
    let (glyph, short_label, accent, tint) = match kind {
        TraceKind::Thought => (
            LucideIcon::Brain,
            "思考",
            if dark { rgb(0xa78bfa) } else { rgb(0x7c3aed) },
            if dark {
                rgba(0xa78bfa20)
            } else {
                rgba(0x7c3aed14)
            },
        ),
        TraceKind::ReadFile => (
            LucideIcon::FileText,
            "读取",
            if dark { rgb(0x60a5fa) } else { rgb(0x2563eb) },
            if dark {
                rgba(0x60a5fa20)
            } else {
                rgba(0x2563eb14)
            },
        ),
        TraceKind::RunCommand => (
            LucideIcon::Terminal,
            "命令",
            palette.signal(),
            palette.signal_wash(),
        ),
        TraceKind::EditFile => (
            LucideIcon::Pencil,
            "编辑",
            if dark { rgb(0x34d399) } else { rgb(0x059669) },
            if dark {
                rgba(0x34d39920)
            } else {
                rgba(0x05966914)
            },
        ),
        TraceKind::CallTool => (
            LucideIcon::Wrench,
            "工具",
            if dark { rgb(0x38bdf8) } else { rgb(0x0284c7) },
            if dark {
                rgba(0x38bdf820)
            } else {
                rgba(0x0284c714)
            },
        ),
        TraceKind::SearchFiles => (
            LucideIcon::Search,
            "搜索",
            if dark { rgb(0xfbbf24) } else { rgb(0xd97706) },
            if dark {
                rgba(0xfbbf2420)
            } else {
                rgba(0xd9770614)
            },
        ),
        TraceKind::WebFetch => (
            LucideIcon::Globe,
            "联网",
            if dark { rgb(0x2dd4bf) } else { rgb(0x0d9488) },
            if dark {
                rgba(0x2dd4bf20)
            } else {
                rgba(0x0d948814)
            },
        ),
    };
    KindStyle {
        glyph,
        short_label,
        accent,
        tint,
    }
}

fn parse_duration_ms(raw: &str) -> u64 {
    let trimmed = raw.trim();
    if let Some(ms) = trimmed.strip_suffix("ms") {
        ms.trim().parse::<f64>().unwrap_or(0.0).round() as u64
    } else if let Some(s) = trimmed.strip_suffix('s') {
        (s.trim().parse::<f64>().unwrap_or(0.0) * 1000.0).round() as u64
    } else {
        0
    }
}

fn format_total_duration(steps: &[TraceStep]) -> Option<String> {
    let total_ms: u64 = steps
        .iter()
        .filter_map(|s| s.duration.as_deref())
        .map(parse_duration_ms)
        .sum();
    if total_ms == 0 {
        return None;
    }
    if total_ms < 1000 {
        Some(format!("{total_ms}ms"))
    } else {
        Some(format!("{:.1}s", total_ms as f64 / 1000.0))
    }
}

fn copy_toast(this: &mut ArcPiShell, msg: &'static str) {
    this.fm.toast = Some(ToastNotice {
        message: msg.to_owned(),
        can_undo: false,
    });
}

fn render_stat_pill(kind: TraceKind, count: usize, palette: &FmPalette) -> impl IntoElement {
    let st = kind_style(kind, palette);
    div()
        .h(px(22.0))
        .px(px(7.0))
        .rounded(px(R_FULL))
        .bg(st.tint)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S_4))
        .text_size(px(FS_12))
        .text_color(st.accent)
        .child(div().size(px(5.0)).rounded(px(R_FULL)).bg(st.accent))
        .child(format!("{} {count}", st.short_label))
}

fn render_step_icon_chip(st: &KindStyle) -> impl IntoElement {
    div()
        .size(px(22.0))
        .rounded(px(R_4 + 2.0))
        .bg(st.tint)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .child(icon(st.glyph, 12.0, st.accent))
}

/// 在原行上就地展开的步骤抽屉（标题行始终固定同一高度与位置，无左侧彩色竖条，消除割裂感）。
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
    let st = kind_style(step.kind, palette);
    let is_mono_hdr = !matches!(step.kind, TraceKind::Thought | TraceKind::CallTool);
    let row_group: SharedString = format!("arcpi-tstep-{group_id}-{sid}").into();

    let key_toggle = thread_key.clone();
    let key_orig = thread_key.clone();
    let key_trans = thread_key.clone();
    let key_body = thread_key;

    // 固定不动的标题行：无论收起或展开，高度、图标、动词列、路径与右侧信息完全一致
    let header_row = div()
        .id(SharedString::from(format!("tstep-row-{group_id}-{sid}")))
        .group(row_group.clone())
        .w_full()
        .min_h(px(34.0))
        .px(px(S_8))
        .py(px(5.0))
        .when(!expanded, |el| {
            el.rounded(px(R_8)).hover(|s| s.bg(palette.wash()))
        })
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_12))
        .cursor_pointer()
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
                .child(render_step_icon_chip(&st))
                .child(
                    div()
                        .w(px(36.0))
                        .flex_none()
                        .text_size(px(FS_13))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child(st.short_label),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(FS_13))
                        .text_color(if expanded {
                            palette.text()
                        } else {
                            palette.text_muted()
                        })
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
                            .text_size(px(FS_12))
                            .font_weight(FW_STRONG)
                            .child(
                                div()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(R_4))
                                    .bg(rgba(0x22c55e1c))
                                    .text_color(if palette.is_dark {
                                        rgb(0x4ade80)
                                    } else {
                                        rgb(0x15803d)
                                    })
                                    .child(format!("+{}", step.additions)),
                            )
                            .child(
                                div()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(R_4))
                                    .bg(rgba(0xef44441c))
                                    .text_color(if palette.is_dark {
                                        rgb(0xf87171)
                                    } else {
                                        rgb(0xb91c1c)
                                    })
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
                .gap(px(S_6))
                .when_some(step.duration.clone(), |el, dur| {
                    el.child(
                        div()
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child(dur),
                    )
                })
                .child(
                    div()
                        .when(!expanded, |el| {
                            el.invisible().group_hover(row_group, |s| s.visible())
                        })
                        .child(icon(
                            if expanded {
                                LucideIcon::ChevronDown
                            } else {
                                LucideIcon::ChevronRight
                            },
                            12.0,
                            palette.text_subtle(),
                        )),
                ),
        );

    // 展开时直接挂在原标题行下方的内联内容区（无左侧竖色条）
    let drawer = if expanded {
        let inner = match step.kind {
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
                div()
                    .w_full()
                    .px(px(S_12))
                    .py(px(10.0))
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
                                    .text_size(px(FS_12))
                                    .text_color(palette.text_subtle())
                                    .child("推理记录"),
                            )
                            .child(
                                div()
                                    .p(px(2.0))
                                    .rounded(px(R_8))
                                    .bg(palette.segment_track())
                                    .flex()
                                    .items_center()
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "think-orig-{group_id}-{sid}"
                                            )))
                                            .px(px(S_8))
                                            .py(px(2.0))
                                            .rounded(px(R_4 + 2.0))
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
                                            .rounded(px(R_4 + 2.0))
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
                            ),
                    )
                    .child(
                        div().flex().flex_col().gap(px(S_6)).children(
                            paras
                                .iter()
                                .take(visible_count)
                                .enumerate()
                                .map(|(pi, line)| {
                                    div()
                                        .text_size(px(FS_13))
                                        .text_color(if pi == 0 {
                                            palette.text()
                                        } else {
                                            palette.text_muted()
                                        })
                                        .child(line.clone())
                                }),
                        ),
                    )
                    .when(has_more, |el| {
                        el.child(
                            div()
                                .id(SharedString::from(format!(
                                    "think-body-toggle-{group_id}-{sid}"
                                )))
                                .text_size(px(FS_12))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text_muted())
                                .cursor_pointer()
                                .hover(|s| s.text_color(palette.text()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.fm.toggle_trace_step_body(&key_body, group_id, sid);
                                    cx.notify();
                                }))
                                .child(if step.body_expanded {
                                    "收起内容"
                                } else {
                                    "展开全部"
                                }),
                        )
                    })
                    .into_any_element()
            }
            TraceKind::ReadFile => div()
                .w_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .px(px(S_12))
                        .py(px(S_6))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .child("文件内容预览"),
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
                            .on_click(cx.listener(|this, _, _, cx| {
                                copy_toast(this, "Mock：已复制文件内容");
                                cx.notify();
                            })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .border_t_1()
                        .border_color(palette.line())
                        .children(step.lines.iter().map(|(ln, text, _)| {
                            div()
                                .flex()
                                .items_stretch()
                                .mono_font()
                                .text_size(px(FS_13))
                                .child(
                                    div()
                                        .w(px(38.0))
                                        .flex_none()
                                        .pr(px(S_8))
                                        .py(px(2.0))
                                        .border_r_1()
                                        .border_color(palette.line())
                                        .flex()
                                        .justify_end()
                                        .text_color(palette.text_subtle())
                                        .child(ln.map(|n| n.to_string()).unwrap_or_default()),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .px(px(S_12))
                                        .py(px(2.0))
                                        .text_color(palette.text())
                                        .truncate()
                                        .child(text.clone()),
                                )
                        })),
                )
                .when_some(step.extra_lines_note.clone(), |el, note| {
                    el.child(
                        div()
                            .px(px(S_12))
                            .py(px(S_6))
                            .border_t_1()
                            .border_color(palette.line())
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child(note),
                    )
                })
                .into_any_element(),
            TraceKind::RunCommand => div()
                .w_full()
                .p(px(S_12))
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(
                    div()
                        .p(px(S_8))
                        .rounded(px(R_8))
                        .bg(palette.segment_track())
                        .flex()
                        .items_start()
                        .justify_between()
                        .gap(px(S_8))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_start()
                                .gap(px(S_6))
                                .mono_font()
                                .text_size(px(FS_13))
                                .child(div().text_color(palette.signal()).child("$"))
                                .child(
                                    div().flex_1().min_w_0().text_color(palette.text()).child(
                                        step.command_text
                                            .clone()
                                            .unwrap_or_else(|| step.detail.clone()),
                                    ),
                                ),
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
                        .flex()
                        .flex_col()
                        .gap(px(S_4))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .child("标准输出"),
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
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            copy_toast(this, "Mock：已复制输出");
                                            cx.notify();
                                        },
                                    )),
                                ),
                        )
                        .child(
                            div()
                                .p(px(S_8))
                                .rounded(px(R_8))
                                .bg(palette.segment_track())
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .mono_font()
                                .text_size(px(FS_12))
                                .text_color(palette.text_muted())
                                .children(
                                    step.lines
                                        .iter()
                                        .map(|(_, text, _)| div().truncate().child(text.clone())),
                                ),
                        ),
                )
                .into_any_element(),
            TraceKind::EditFile => {
                let del_bg = if palette.is_dark {
                    rgba(0xef44441a)
                } else {
                    rgba(0xfee2e2b0)
                };
                let add_bg = if palette.is_dark {
                    rgba(0x22c55e1a)
                } else {
                    rgba(0xdcfce7b0)
                };
                div()
                    .w_full()
                    .py(px(S_4))
                    .flex()
                    .flex_col()
                    .children(step.lines.iter().map(|(ln, text, kind)| {
                        let (bg, num_color, sign) = match kind {
                            DiffLineKind::Removed => (del_bg, rgb(0xdc2626), "-"),
                            DiffLineKind::Added => (add_bg, rgb(0x16a34a), "+"),
                            DiffLineKind::Context => (rgba(0x00000000), palette.text_subtle(), " "),
                        };
                        div()
                            .w_full()
                            .bg(bg)
                            .flex()
                            .items_stretch()
                            .child(
                                div()
                                    .w(px(34.0))
                                    .flex_none()
                                    .pr(px(6.0))
                                    .py(px(2.0))
                                    .mono_font()
                                    .text_size(px(FS_12))
                                    .text_color(num_color)
                                    .flex()
                                    .justify_end()
                                    .child(ln.map(|n| n.to_string()).unwrap_or_default()),
                            )
                            .child(
                                div()
                                    .w(px(14.0))
                                    .flex_none()
                                    .py(px(2.0))
                                    .mono_font()
                                    .text_size(px(FS_12))
                                    .text_color(num_color)
                                    .child(sign),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .pr(px(S_12))
                                    .py(px(2.0))
                                    .mono_font()
                                    .text_size(px(FS_13))
                                    .text_color(palette.text())
                                    .truncate()
                                    .child(text.clone()),
                            )
                    }))
                    .into_any_element()
            }
            TraceKind::CallTool | TraceKind::SearchFiles | TraceKind::WebFetch => div()
                .w_full()
                .px(px(S_12))
                .py(px(10.0))
                .text_size(px(FS_13))
                .text_color(palette.text_muted())
                .child(format!("执行结果（Mock）：{}", step.detail))
                .into_any_element(),
        };

        let anim_id = SharedString::from(format!("tstep-drawer-{group_id}-{sid}"));
        Some(fade_in_slide(
            div()
                .relative()
                .w_full()
                .border_t_1()
                .border_color(palette.line())
                .child(inner),
            anim_id,
            0.0,
            4.0,
            FAST,
        ))
    } else {
        None
    };

    // 单一统一容器：原条就地展开，无跳转、无割裂、无左侧彩色竖条
    let step_container = div()
        .w_full()
        .rounded(px(R_8))
        .when(expanded, |el| {
            el.bg(palette.wash())
                .border_1()
                .border_color(palette.line())
        })
        .flex()
        .flex_col()
        .child(header_row)
        .when_some(drawer, |el, d| el.child(d));

    div()
        .w_full()
        .flex()
        .items_stretch()
        .gap(px(S_8))
        // 左侧时间轴竖线 + 柔和圆点
        .child(
            div()
                .w(px(14.0))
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
                .child(if expanded {
                    div()
                        .size(px(10.0))
                        .flex_none()
                        .rounded(px(R_FULL))
                        .bg(st.tint)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(div().size(px(5.0)).rounded(px(R_FULL)).bg(st.accent))
                        .into_any_element()
                } else {
                    div()
                        .size(px(5.0))
                        .flex_none()
                        .rounded(px(R_FULL))
                        .bg(palette.line_strong())
                        .into_any_element()
                })
                .child(
                    div()
                        .w(px(1.0))
                        .flex_1()
                        .when(!is_last, |l| l.bg(palette.line_strong())),
                ),
        )
        .child(div().flex_1().min_w_0().child(step_container))
}

/// ArcPi 自研统一风格的「模型执行过程」容器卡片（原条就地展开、无割裂卡片、无侧边色条）。
pub fn render_trace_group(
    thread_key: String,
    group: TraceGroup,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> impl IntoElement {
    let gid = group.id;
    let expanded = group.expanded;
    let step_count = group.steps.len();
    let total_duration = format_total_duration(&group.steps);
    let toggle_key_top = thread_key.clone();
    let toggle_key_bottom = thread_key.clone();

    let mut pills: Vec<(TraceKind, usize)> = Vec::new();
    for k in [
        TraceKind::Thought,
        TraceKind::ReadFile,
        TraceKind::RunCommand,
        TraceKind::EditFile,
        TraceKind::CallTool,
        TraceKind::SearchFiles,
        TraceKind::WebFetch,
    ] {
        let n = group.steps.iter().filter(|s| s.kind == k).count();
        if n > 0 {
            pills.push((k, n));
        }
    }

    let body_elem = if expanded {
        let inner = div()
            .relative()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(S_8))
                    .border_t_1()
                    .border_color(palette.line())
                    .flex()
                    .flex_col()
                    .gap(px(S_2))
                    .children(group.steps.into_iter().enumerate().map(|(si, step)| {
                        render_trace_step(
                            thread_key.clone(),
                            gid,
                            step,
                            si == 0,
                            si + 1 == step_count,
                            palette,
                            cx,
                        )
                    })),
            )
            .child(
                div()
                    .id(SharedString::from(format!("trace-collapse-{gid}")))
                    .w_full()
                    .px(px(S_12))
                    .py(px(7.0))
                    .border_t_1()
                    .border_color(palette.line())
                    .rounded_b(px(R_12))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(S_4))
                    .text_size(px(FS_12))
                    .text_color(palette.text_subtle())
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.wash()).text_color(palette.text()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.fm.toggle_trace_group(&toggle_key_bottom, gid);
                        cx.notify();
                    }))
                    .child(icon(LucideIcon::ChevronUp, 12.0, palette.text_subtle()))
                    .child(format!("收起执行过程 · 共 {step_count} 步")),
            );
        Some(fade_in_slide(
            inner,
            SharedString::from(format!("trace-group-anim-{gid}")),
            0.0,
            5.0,
            BASE,
        ))
    } else {
        None
    };

    div()
        .w_full()
        .rounded(px(R_12))
        .bg(palette.card())
        .border_1()
        .border_color(palette.line())
        .flex()
        .flex_col()
        .child(
            div()
                .id(SharedString::from(format!("trace-hdr-{gid}")))
                .w_full()
                .px(px(S_12))
                .py(px(9.0))
                .when(expanded, |el| el.rounded_t(px(R_12)))
                .when(!expanded, |el| el.rounded(px(R_12)))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_8))
                .cursor_pointer()
                .hover(|s| s.bg(palette.wash()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.fm.toggle_trace_group(&toggle_key_top, gid);
                    cx.notify();
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(S_6))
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
                                .text_size(px(FS_14))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child("执行过程"),
                        )
                        .children(
                            pills
                                .into_iter()
                                .map(|(k, n)| render_stat_pill(k, n, palette)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(S_8))
                        .when_some(total_duration, |el, dur| {
                            el.child(
                                div()
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(R_FULL))
                                    .bg(palette.wash_strong())
                                    .text_size(px(FS_12))
                                    .text_color(palette.text_muted())
                                    .child(dur),
                            )
                        })
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .child(if expanded { "收起" } else { "展开" }),
                        ),
                ),
        )
        .when_some(body_elem, |el, body| el.child(body))
}
