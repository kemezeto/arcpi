use gpui::{
    canvas, div, point, prelude::*, px, rgb, AnyElement, Context, Hsla, PathBuilder, SharedString,
    Window,
};
use gpui_component::alert::Alert;
use gpui_component::chart::BarChart;
use gpui_component::progress::{Progress, ProgressCircle};
use gpui_component::separator::Separator;
use gpui_component::tag::Tag;
use gpui_component::Sizable as _;

use crate::components::{agent_icon, blinking_caret, icon, menu_row, menu_surface, ContextSegment};
use crate::fm_state::{FmOverlay, FmState, SettingsCategory, ToastNotice};
use crate::icons::LucideIcon;
use crate::input::render_field_text_content;
use crate::motion::{fade_in_slide, FAST};
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, UiFont as _, FS_11, FS_12, FS_13, FS_14, FS_24, FW_STRONG, R_12, R_4, R_8, R_FULL,
    S_12, S_2, S_4, S_6, S_8,
};

/// 计算柱状速度图均值参考线的归一化高度比例（委托给 `arcpi-kit`）。
#[cfg(test)]
pub(crate) fn speed_avg_ratio(bars: &[u8]) -> f32 {
    crate::components::normalized_avg_ratio(bars)
}

fn close_chat_popover(this: &mut ArcPiShell) {
    this.fm.overlay = None;
    this.fm.menu_anchor = None;
    let key = this.fm.active_tab().chat_key().to_owned();
    if let Some(t) = this.fm.chat_threads.get_mut(&key) {
        t.git_search_focused = false;
    }
}

/// 图 8：对话底栏 Git 分支切换弹窗（已接入 `arcpi_core::git_service` 本地真实分支探测与切换）。
pub(crate) fn render_git_menu(
    fm: &FmState,
    window: &Window,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let tab_key = fm.active_tab().chat_key().to_owned();
    let thread = fm.ensure_chat_thread(&tab_key);
    let current = thread
        .git_branch
        .clone()
        .unwrap_or_else(|| "main".to_owned());
    let query_raw = thread.git_search.value.trim().to_owned();
    let query = query_raw.to_lowercase();
    let git_search_view = thread.git_search.clone();
    git_search_view.prepare_layout(14.0);
    let git_layout_paint = git_search_view.layout_cell();
    let git_search_focused = thread.git_search_focused;
    let branches: Vec<(String, String)> = thread
        .git_branches
        .into_iter()
        .filter(|(name, _)| query.is_empty() || name.to_lowercase().contains(&query))
        .collect();
    let key_for_focus = tab_key.clone();
    let key_for_right = tab_key.clone();
    let key_for_curr = tab_key.clone();
    let key_for_new = tab_key.clone();
    let curr_clone = current.clone();
    let new_branch_name = query_raw.clone();

    div()
        .w(px(300.0))
        .rounded(px(R_12))
        .bg(palette.overlay())
        .border_1()
        .border_color(palette.line())
        .shadow(palette.elev_menu())
        .flex()
        .flex_col()
        // 搜索框
        .child(
            div()
                .id("chat-git-search")
                .role(gpui::Role::TextInput)
                .aria_label("查找或新建分支")
                .relative()
                .m(px(S_6))
                .px(px(S_12))
                .h(px(34.0))
                .rounded(px(R_8))
                .bg(palette.wash())
                .flex()
                .items_center()
                .gap(px(S_8))
                .cursor_text()
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                        let t = this
                            .fm
                            .chat_threads
                            .entry(key_for_focus.clone())
                            .or_insert_with(|| {
                                crate::fm_state::ChatThread::sample_for("开始实现吧")
                            });
                        t.git_search_focused = true;
                        this.fm.chat_reply_focused = false;
                        this.text_menu = None;
                        let byte = t
                            .git_search
                            .byte_at_point(
                                window,
                                f32::from(ev.position.x),
                                f32::from(ev.position.y),
                            )
                            .unwrap_or(t.git_search.value.len());
                        if ev.click_count >= 3 {
                            t.git_search.select_all();
                        } else if ev.click_count == 2 {
                            t.git_search.select_word_at_byte(byte);
                        } else {
                            t.git_search.set_caret_byte(byte, ev.modifiers.shift);
                        }
                        t.git_search.dragging = true;
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        let t = this
                            .fm
                            .chat_threads
                            .entry(key_for_right.clone())
                            .or_insert_with(|| {
                                crate::fm_state::ChatThread::sample_for("开始实现吧")
                            });
                        t.git_search_focused = true;
                        this.fm.chat_reply_focused = false;
                        this.text_menu = Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                        cx.notify();
                    }),
                )
                .child(
                    canvas(
                        move |bounds, _w, _cx| {
                            let l = f32::from(bounds.origin.x) + 30.0;
                            let t = f32::from(bounds.origin.y);
                            let w = (f32::from(bounds.size.width) - 42.0).max(0.0);
                            let h = f32::from(bounds.size.height);
                            let mut info = git_layout_paint.get().unwrap_or_default();
                            info.left = l;
                            info.top = t;
                            info.width = w;
                            info.height = h;
                            git_layout_paint.set(Some(info));
                        },
                        |_bounds, (), _w, _cx| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .child(icon(LucideIcon::Search, 14.0, palette.text_subtle()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(git_search_view.value.is_empty(), |d| {
                            d.flex()
                                .items_center()
                                .gap(px(1.0))
                                .when(git_search_focused, |d| {
                                    d.child(blinking_caret(
                                        "git-caret-empty",
                                        16.0,
                                        palette.signal(),
                                    ))
                                })
                                .child(
                                    div()
                                        .text_size(px(FS_14))
                                        .text_color(palette.text_subtle())
                                        .child("查找或新建分支"),
                                )
                        })
                        .when(!git_search_view.value.is_empty(), |d| {
                            d.child(render_field_text_content(
                                &git_search_view,
                                palette,
                                git_search_focused,
                                "git-caret",
                                16.0,
                                14.0,
                                window,
                            ))
                        }),
                ),
        )
        // 此会话
        .child(
            div()
                .px(px(S_6))
                .pb(px(S_4))
                .flex()
                .flex_col()
                .gap(px(S_2))
                .child(
                    div()
                        .px(px(S_8))
                        .py(px(S_2))
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child("此会话"),
                )
                .child(
                    div()
                        .id("git-branch-current")
                        .h(px(34.0))
                        .px(px(S_8))
                        .rounded(px(R_8))
                        .bg(palette.wash_strong())
                        .flex()
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm
                                .set_chat_git_branch(&key_for_curr, curr_clone.clone());
                            close_chat_popover(this);
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S_8))
                                .text_size(px(FS_14))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child(div().text_size(px(FS_13)).child("✓"))
                                .child(icon(LucideIcon::ArrowUpDown, 13.0, palette.text_muted()))
                                .child(current.clone()),
                        )
                        .when(thread.git_ahead > 0, |el| {
                            el.child(
                                div()
                                    .text_size(px(FS_13))
                                    .text_color(palette.text_subtle())
                                    .child(format!("↑{}", thread.git_ahead)),
                            )
                        }),
                ),
        )
        // 最近
        .child(
            div()
                .px(px(S_6))
                .pb(px(S_6))
                .flex()
                .flex_col()
                .gap(px(S_2))
                .child(
                    div()
                        .px(px(S_8))
                        .py(px(S_2))
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child("最近"),
                )
                .children(branches.into_iter().map(|(name, age)| {
                    let is_cur = name == current;
                    let key_pick = tab_key.clone();
                    let name_pick = name.clone();
                    div()
                        .id(SharedString::from(format!("git-branch-{name}")))
                        .h(px(34.0))
                        .px(px(S_8))
                        .rounded(px(R_8))
                        .flex()
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .when(is_cur, |el| el.bg(palette.wash()))
                        .hover(|s| s.bg(palette.wash()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.spawn_git_checkout(key_pick.clone(), name_pick.clone(), false, cx);
                            close_chat_popover(this);
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S_8))
                                .pl(px(18.0))
                                .text_size(px(FS_14))
                                .text_color(palette.text())
                                .child(icon(LucideIcon::ArrowUpDown, 13.0, palette.text_muted()))
                                .child(name),
                        )
                        .child(
                            div()
                                .text_size(px(FS_13))
                                .text_color(palette.text_subtle())
                                .child(age),
                        )
                })),
        )
        // 底部：从此处新建分支...
        .child(
            div()
                .border_t_1()
                .border_color(palette.line())
                .p(px(S_6))
                .child(
                    div()
                        .id("git-branch-new")
                        .h(px(34.0))
                        .px(px(S_8))
                        .rounded(px(R_8))
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .text_size(px(FS_14))
                        .text_color(palette.text())
                        .cursor_pointer()
                        .hover(|s| s.bg(palette.wash()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if new_branch_name.is_empty() {
                                this.fm.toast = Some(ToastNotice {
                                    message: "请先在上方输入框输入新分支名称".to_owned(),
                                    can_undo: false,
                                });
                            } else {
                                this.spawn_git_checkout(
                                    key_for_new.clone(),
                                    new_branch_name.clone(),
                                    true,
                                    cx,
                                );
                                close_chat_popover(this);
                            }
                            cx.notify();
                        }))
                        .child(icon(LucideIcon::Plus, 14.0, palette.text_muted()))
                        .child(if query_raw.is_empty() {
                            "从此处新建分支...".to_owned()
                        } else {
                            format!("新建分支「{query_raw}」")
                        }),
                ),
        )
        .into_any_element()
}

#[derive(Clone)]
struct SpeedBarPoint {
    slot: SharedString,
    value: f64,
    is_last: bool,
    is_empty: bool,
}

/// 对话右下角「输出速度」统计弹窗（基于 `gpui-component` 的 `BarChart` / `Progress` / `Tag` / `Separator`）。
pub(crate) fn render_speed_menu(fm: &FmState, palette: &FmPalette) -> AnyElement {
    let tab_key = fm.active_tab().chat_key().to_owned();
    let thread = fm.ensure_chat_thread(&tab_key);
    let tel = &thread.telemetry;
    let total_sec = tel.last_request_ms as f32 / 1000.0;
    let wait_sec = tel.last_first_token_ms.map(|ms| ms as f32 / 1000.0);
    let gen_sec = wait_sec
        .map(|w| (total_sec - w).max(0.0))
        .unwrap_or(total_sec);
    let gen_ratio = (total_sec > 0.01).then(|| (gen_sec / total_sec).clamp(0.0, 1.0));
    let turn_basis = if tel.turn_speed_requests > 0 {
        format!(
            "本轮 {} 次有效请求 · {} tokens",
            tel.turn_speed_requests, tel.turn_speed_tokens
        )
    } else if !thread.is_live && thread.tok_per_sec > 0 {
        "演示采样数据".to_owned()
    } else {
        "等待满足 ≥50 tokens 且 ≥0.5s 的有效采样".to_owned()
    };
    let last_req_label = if tel.last_request_ms > 0 {
        format!("{} tokens · {:.1} 秒", tel.last_output_tokens, total_sec)
    } else {
        "暂无记录".to_owned()
    };
    let wait_label = wait_sec
        .map(|w| format!("{w:.1}s"))
        .unwrap_or_else(|| "—".to_owned());
    let gen_label = if tel.last_request_ms > 0 {
        format!("{gen_sec:.1}s")
    } else {
        "—".to_owned()
    };
    let session_avg_label = if tel.session_speed_requests > 0 && tel.session_speed_ms > 0 {
        let rate = ((tel.session_speed_tokens as f64 * 1000.0) / tel.session_speed_ms as f64)
            .round() as u32;
        format!("{rate} tok/s · {} 次请求", tel.session_speed_requests)
    } else {
        "—".to_owned()
    };
    let bars = if tel.speed_readings.is_empty() && thread.is_live {
        Vec::new()
    } else {
        thread.speed_bars.clone()
    };

    let bar_soft: Hsla = if palette.is_dark {
        rgb(0x3f546b)
    } else {
        rgb(0xc6d4e3)
    }
    .into();
    let bar_strong: Hsla = if palette.is_dark {
        rgb(0x60a5fa)
    } else {
        rgb(0x2f6090)
    }
    .into();
    let bar_empty: Hsla = palette.line_strong().into();
    let amber = if palette.is_dark {
        rgb(0xd49a4a)
    } else {
        rgb(0xb88435)
    };
    let line_hsla: Hsla = palette.line().into();
    let ref_line_color = palette.text_subtle();

    let slot_count = 12usize;
    let raw_values: Vec<f64> = if !tel.speed_readings.is_empty() {
        tel.speed_readings
            .iter()
            .map(|(tok, ms)| (*tok as f64 * 1000.0) / (*ms).max(1) as f64)
            .collect()
    } else {
        bars.iter().map(|v| *v as f64).collect()
    };
    let sample_slice = &raw_values[raw_values.len().saturating_sub(slot_count)..];
    let bar_count = sample_slice.len();
    let empty_slots = slot_count.saturating_sub(bar_count);
    let mut points: Vec<SpeedBarPoint> = (0..empty_slots)
        .map(|i| SpeedBarPoint {
            slot: SharedString::from(format!("#{i}")),
            value: 0.0,
            is_last: false,
            is_empty: true,
        })
        .collect();
    for (i, val) in sample_slice.iter().enumerate() {
        points.push(SpeedBarPoint {
            slot: SharedString::from(format!("采样 {}", i + 1)),
            value: *val,
            is_last: i + 1 == bar_count,
            is_empty: false,
        });
    }
    let show_avg_line = bar_count >= 2;
    let avg_ratio = if show_avg_line {
        let max_v = sample_slice
            .iter()
            .copied()
            .fold(0.0_f64, f64::max)
            .max(1.0);
        let avg_v = sample_slice.iter().sum::<f64>() / bar_count as f64;
        (avg_v / max_v).clamp(0.06, 0.94) as f32
    } else {
        0.0
    };
    let has_real_readings = !tel.speed_readings.is_empty();
    let gen_pct = gen_ratio.map(|r| r * 100.0).unwrap_or(0.0);

    div()
        .w(px(316.0))
        .rounded(px(R_12))
        .bg(palette.overlay())
        .border_1()
        .border_color(palette.line())
        .shadow(palette.elev_menu())
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(S_12))
        // 标题行 + 统计口径标签
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(FS_14))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child("输出速度"),
                )
                .child(Tag::secondary().small().rounded_full().child("含首字等待")),
        )
        // 主指标与采样依据
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_2))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(S_6))
                        .child(
                            div()
                                .ui_font()
                                .text_size(px(FS_24))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child(format!("{}", thread.tok_per_sec)),
                        )
                        .child(
                            div()
                                .text_size(px(FS_13))
                                .text_color(palette.text_subtle())
                                .child("tok/s"),
                        ),
                )
                .child(
                    div()
                        .ui_font()
                        .text_size(px(FS_12))
                        .text_color(palette.text_muted())
                        .child(turn_basis),
                ),
        )
        // 12 槽柱状图（gpui-component BarChart + 均值虚线参考线）
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_6))
                .child(
                    div()
                        .relative()
                        .w_full()
                        .h(px(84.0))
                        .px(px(S_8))
                        .py(px(S_6))
                        .rounded(px(R_8))
                        .bg(palette.surface())
                        .border_1()
                        .border_color(palette.line())
                        .child(
                            BarChart::new(points)
                                .id("chat-speed-bar-chart")
                                .name("输出速度")
                                .band(|p| p.slot.clone())
                                .value(|p| p.value)
                                .label_axis(false)
                                .value_axis(false)
                                .grid(false)
                                .padding_inner(0.28)
                                .padding_outer(0.1)
                                .min_length(2.5)
                                .corner_radii(gpui::Corners {
                                    top_left: px(3.0),
                                    top_right: px(3.0),
                                    bottom_left: px(1.0),
                                    bottom_right: px(1.0),
                                })
                                .fill(move |p, _, _, _| {
                                    if p.is_empty {
                                        bar_empty
                                    } else if p.is_last {
                                        bar_strong
                                    } else {
                                        bar_soft
                                    }
                                })
                                .tooltip_title(|p| {
                                    if p.is_empty {
                                        SharedString::from("空槽位")
                                    } else {
                                        p.slot.clone()
                                    }
                                })
                                .tooltip_value(move |p, v| {
                                    if p.is_empty {
                                        SharedString::from("暂无采样")
                                    } else if has_real_readings {
                                        SharedString::from(format!("{v:.0} tok/s"))
                                    } else {
                                        SharedString::from(format!("相对热度 {v:.0}"))
                                    }
                                }),
                        )
                        .when(show_avg_line, |el| {
                            el.child(
                                canvas(
                                    move |_b, _w, _cx| avg_ratio,
                                    move |bounds, ratio, window, _cx| {
                                        let y = f32::from(bounds.origin.y)
                                            + 6.0
                                            + (f32::from(bounds.size.height) - 12.0)
                                                * (1.0 - ratio);
                                        let mut line = PathBuilder::stroke(px(1.0))
                                            .dash_array(&[px(3.0), px(3.0)]);
                                        line.move_to(point(bounds.origin.x + px(6.0), px(y)));
                                        line.line_to(point(
                                            bounds.origin.x + bounds.size.width - px(6.0),
                                            px(y),
                                        ));
                                        if let Ok(path) = line.build() {
                                            window.paint_path(path, ref_line_color);
                                        }
                                    },
                                )
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full(),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(FS_11))
                        .text_color(palette.text_subtle())
                        .child(format!("最近 {bar_count}/{slot_count} 次有效采样"))
                        .when(show_avg_line, |el| el.child("虚线：本轮均速")),
                ),
        )
        .child(Separator::horizontal().color(line_hsla))
        // 最近一次请求（TTFT vs 生成占比 Progress）
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(FS_12))
                        .child(
                            div()
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child("最近一次请求"),
                        )
                        .child(
                            div()
                                .ui_font()
                                .text_color(palette.text_subtle())
                                .child(last_req_label),
                        ),
                )
                .child(
                    Progress::new("chat-speed-gen-progress")
                        .small()
                        .value(gen_pct)
                        .color(bar_strong)
                        .accessibility_label("生成时长占比"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_8))
                        .child(
                            div()
                                .flex_1()
                                .px(px(10.0))
                                .py(px(S_6))
                                .rounded(px(R_8))
                                .bg(palette.surface())
                                .border_1()
                                .border_color(palette.line())
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(FS_12))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_4))
                                        .child(div().size(px(6.0)).rounded(px(R_FULL)).bg(amber))
                                        .child(
                                            div().text_color(palette.text_muted()).child("首字"),
                                        ),
                                )
                                .child(
                                    div()
                                        .ui_font()
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text())
                                        .child(wait_label),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .px(px(10.0))
                                .py(px(S_6))
                                .rounded(px(R_8))
                                .bg(palette.surface())
                                .border_1()
                                .border_color(palette.line())
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(FS_12))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_4))
                                        .child(
                                            div().size(px(6.0)).rounded(px(R_FULL)).bg(bar_strong),
                                        )
                                        .child(
                                            div().text_color(palette.text_muted()).child("生成"),
                                        ),
                                )
                                .child(
                                    div()
                                        .ui_font()
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text())
                                        .child(gen_label),
                                ),
                        ),
                ),
        )
        .child(Separator::horizontal().color(line_hsla))
        // 本会话均速与计算口径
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
                        .text_size(px(FS_13))
                        .child(div().text_color(palette.text_muted()).child("本会话均速"))
                        .child(
                            div()
                                .ui_font()
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child(session_avg_label),
                        ),
                )
                .child(
                    div()
                        .text_size(px(FS_11))
                        .text_color(palette.text_subtle())
                        .child("口径：输出 token ÷ 总耗时（≥50 tok · ≥0.5s）"),
                ),
        )
        .into_any_element()
}

fn context_summary_box(
    title: &'static str,
    head: SharedString,
    col_in: SharedString,
    col_out: SharedString,
    col_cache: SharedString,
    palette: &FmPalette,
) -> AnyElement {
    div()
        .w_full()
        .p(px(10.0))
        .rounded(px(R_8))
        .bg(palette.surface())
        .border_1()
        .border_color(palette.line())
        .flex()
        .flex_col()
        .gap(px(S_6))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(FS_13))
                .child(
                    div()
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child(title),
                )
                .child(
                    div()
                        .ui_font()
                        .text_size(px(FS_12))
                        .text_color(palette.text_muted())
                        .child(head),
                ),
        )
        .child(
            div()
                .ui_font()
                .flex()
                .items_center()
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child(div().flex_1().child(col_in))
                .child(div().flex_1().flex().justify_center().child(col_out))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .justify_end()
                        .child(Tag::secondary().xsmall().rounded_full().child(col_cache)),
                ),
        )
        .into_any_element()
}

/// 对话右下角「上下文占用」统计弹窗（基于 `gpui-component` 的 `Progress` / `ProgressCircle` / `Alert` / `Tag` / `Separator`）。
pub(crate) fn render_context_menu(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let tab_key = fm.active_tab().chat_key().to_owned();
    let thread = fm.ensure_chat_thread(&tab_key);
    let tel = &thread.telemetry;
    let agent = if thread.agent_label.trim().is_empty() {
        fm.new_chat.agent.as_str()
    } else {
        thread.agent_label.as_str()
    };
    let model_badge_label = tel
        .live_model
        .clone()
        .or_else(|| thread.launch_model.clone())
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| fm.new_chat.model_button_label());
    let last_ctx_input = tel
        .last_input_tokens
        .saturating_add(tel.last_cache_read)
        .saturating_add(tel.last_cache_creation);
    let sess_ctx_input = tel
        .total_input_tokens
        .saturating_add(tel.total_cache_read)
        .saturating_add(tel.total_cache_creation);
    let sess_total = sess_ctx_input.saturating_add(tel.total_output_tokens);
    let last_total = last_ctx_input.saturating_add(tel.last_output_tokens);
    let win_f = tel.context_window.unwrap_or(0).max(1) as f32;
    let share_pct = |v: u64| -> f32 {
        if tel.context_window.is_some() {
            ((v as f32 / win_f) * 100.0).min(100.0)
        } else {
            0.0
        }
    };
    let fmt_tok = crate::fm_state::format_compact_tokens;
    let segments = [
        ContextSegment {
            label: "新增输入",
            color: rgb(0x6c96be),
            share_pct: share_pct(tel.last_input_tokens),
            value_label: SharedString::from(fmt_tok(tel.last_input_tokens)),
        },
        ContextSegment {
            label: "缓存读取",
            color: rgb(0x5fa89b),
            share_pct: share_pct(tel.last_cache_read),
            value_label: SharedString::from(fmt_tok(tel.last_cache_read)),
        },
        ContextSegment {
            label: "缓存写入",
            color: rgb(0x9577bd),
            share_pct: share_pct(tel.last_cache_creation),
            value_label: SharedString::from(fmt_tok(tel.last_cache_creation)),
        },
        ContextSegment {
            label: "本轮输出",
            color: rgb(0xc97b63),
            share_pct: share_pct(tel.last_output_tokens),
            value_label: SharedString::from(fmt_tok(tel.last_output_tokens)),
        },
    ];
    let sess_cache_hit = if sess_ctx_input > 0 && tel.total_cache_read > 0 {
        format!(
            "缓存 {}%",
            ((tel.total_cache_read.saturating_mul(100)) / sess_ctx_input).min(100)
        )
    } else {
        "缓存 —".to_owned()
    };
    let last_cache_hit = if last_ctx_input > 0 && tel.last_cache_read > 0 {
        format!(
            "缓存 {}%",
            ((tel.last_cache_read.saturating_mul(100)) / last_ctx_input).min(100)
        )
    } else {
        "缓存 —".to_owned()
    };
    let key_detail = tab_key.clone();
    let detail_open = thread.context_detail_open;
    let line_hsla: Hsla = palette.line().into();
    let ring_color: Hsla = if thread.context_pct >= 90 {
        palette.danger
    } else if thread.context_pct >= 70 {
        palette.warning
    } else {
        palette.signal()
    }
    .into();

    let detail_toggle = div()
        .id("ctx-detail-toggle")
        .px(px(S_6))
        .py(px(2.0))
        .rounded(px(R_4))
        .flex()
        .items_center()
        .gap(px(S_2))
        .text_size(px(FS_12))
        .font_weight(FW_STRONG)
        .text_color(palette.signal())
        .cursor_pointer()
        .hover(|s| s.bg(palette.wash()))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.fm.toggle_chat_context_detail(&key_detail);
            cx.notify();
        }))
        .child(if detail_open { "收起" } else { "详情" })
        .child(icon(
            if detail_open {
                LucideIcon::ChevronUp
            } else {
                LucideIcon::ChevronDown
            },
            12.0,
            palette.signal(),
        ))
        .into_any_element();

    let detail_drawer = detail_open.then(|| {
        fade_in_slide(
            div()
                .relative()
                .p(px(S_8))
                .rounded(px(R_8))
                .bg(palette.surface())
                .border_1()
                .border_color(palette.line())
                .flex()
                .flex_col()
                .gap(px(S_6))
                .children(segments.iter().enumerate().map(|(i, seg)| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(FS_12))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_6))
                                        .child(
                                            div().size(px(7.0)).rounded(px(R_FULL)).bg(seg.color),
                                        )
                                        .child(
                                            div().text_color(palette.text_muted()).child(seg.label),
                                        ),
                                )
                                .child(
                                    div()
                                        .ui_font()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_8))
                                        .child(
                                            div()
                                                .text_color(palette.text_subtle())
                                                .child(format!("{:.1}%", seg.share_pct)),
                                        )
                                        .child(
                                            div()
                                                .w(px(48.0))
                                                .flex()
                                                .justify_end()
                                                .text_color(palette.text())
                                                .child(seg.value_label.clone()),
                                        ),
                                ),
                        )
                        .child(
                            Progress::new(SharedString::from(format!("ctx-seg-progress-{i}")))
                                .xsmall()
                                .value(seg.share_pct)
                                .color(seg.color),
                        )
                })),
            "ctx-detail-drawer",
            0.0,
            -4.0,
            FAST,
        )
        .into_any_element()
    });

    let req_drawer_open = tel.requests_drawer_open;
    let req_count = tel.recent_requests.len();
    let req_key = tab_key.clone();
    let sess_head = match tel.total_cost_microusd {
        Some(micro) if micro > 0 => format!(
            "{} tokens · ≈ US${:.2}",
            fmt_tok(sess_total),
            micro as f64 / 1_000_000.0
        ),
        _ => format!("{} tokens", fmt_tok(sess_total)),
    };

    let req_list = req_drawer_open.then(|| {
        div()
            .id("ctx-requests-list")
            .w_full()
            .max_h(px(164.0))
            .overflow_y_scroll()
            .px(px(12.0))
            .pb(px(S_8))
            .flex()
            .flex_col()
            .gap(px(S_4))
            .when(tel.recent_requests.is_empty(), |el| {
                el.child(
                    div()
                        .py(px(S_6))
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child("暂无单次请求记录"),
                )
            })
            .children(tel.recent_requests.iter().enumerate().map(|(i, req)| {
                let in_all = req
                    .input_tokens
                    .saturating_add(req.cache_read_tokens)
                    .saturating_add(req.cache_creation_tokens);
                let ts = req
                    .timestamp
                    .as_deref()
                    .and_then(|s| {
                        s.split('T')
                            .nth(1)
                            .map(|t| t.chars().take(8).collect::<String>())
                    })
                    .or_else(|| req.timestamp.clone())
                    .unwrap_or_else(|| format!("#{}", req_count.saturating_sub(i)));
                div()
                    .w_full()
                    .px(px(S_8))
                    .py(px(S_4))
                    .rounded(px(R_8))
                    .bg(palette.surface())
                    .border_1()
                    .border_color(palette.line())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(S_8))
                    .text_size(px(FS_12))
                    .ui_font()
                    .child(
                        div()
                            .text_color(palette.text_subtle())
                            .flex_none()
                            .child(ts),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(palette.text_muted())
                            .truncate()
                            .child(format!(
                                "入 {} · 缓 {} · 出 {}",
                                fmt_tok(in_all),
                                fmt_tok(req.cache_read_tokens),
                                fmt_tok(req.output_tokens)
                            )),
                    )
            }))
    });

    let footer_row = div()
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .id("ctx-open-requests-row")
                .h(px(36.0))
                .px(px(14.0))
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(FS_12))
                .text_color(palette.text_muted())
                .cursor_pointer()
                .hover(|s| s.bg(palette.wash()).text_color(palette.text()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.fm.toggle_chat_requests_drawer(&req_key);
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .child(icon(LucideIcon::List, 14.0, palette.text_muted()))
                        .child(format!("每次请求（{req_count}）")),
                )
                .child(icon(
                    if req_drawer_open {
                        LucideIcon::ChevronUp
                    } else {
                        LucideIcon::ChevronDown
                    },
                    14.0,
                    palette.text_subtle(),
                )),
        )
        .when_some(req_list, |el, list| el.child(list))
        .child(Separator::horizontal().color(line_hsla))
        .child(
            div()
                .id("ctx-open-usage-row")
                .h(px(34.0))
                .px(px(14.0))
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .cursor_pointer()
                .hover(|s| s.bg(palette.wash()).text_color(palette.text()))
                .on_click(cx.listener(|this, _, _, cx| {
                    close_chat_popover(this);
                    this.fm.settings.active = SettingsCategory::Usage;
                    this.fm.open_settings_page();
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .child(icon(LucideIcon::ChartColumn, 13.0, palette.text_subtle()))
                        .child("查看全局用量统计"),
                )
                .child(icon(LucideIcon::ChevronRight, 13.0, palette.text_subtle())),
        )
        .into_any_element();

    div()
        .w(px(356.0))
        .rounded(px(R_12))
        .bg(palette.overlay())
        .border_1()
        .border_color(palette.line())
        .shadow(palette.elev_menu())
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(
            div()
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(S_12))
                // 标题 + 当前模型 Tag
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_8))
                        .child(
                            div()
                                .text_size(px(FS_14))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child("上下文"),
                        )
                        .child(
                            Tag::secondary()
                                .small()
                                .rounded_full()
                                .gap(px(S_6))
                                .child(agent_icon(agent, 12.0, palette))
                                .child(
                                    div()
                                        .max_w(px(196.0))
                                        .truncate()
                                        .child(SharedString::from(model_badge_label)),
                                ),
                        ),
                )
                // 线性占用进度条（gpui-component Progress）
                .child(
                    Progress::new("chat-ctx-progress")
                        .small()
                        .value(thread.context_pct as f32)
                        .color(ring_color)
                        .accessibility_label("上下文占用比例"),
                )
                // 进度环（gpui-component ProgressCircle） + 占比 + 详情折叠开关
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(FS_13))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S_8))
                                .child(
                                    ProgressCircle::new("chat-ctx-ring")
                                        .with_size(px(22.0))
                                        .value(thread.context_pct as f32)
                                        .color(ring_color)
                                        .accessibility_label("上下文占比"),
                                )
                                .child(
                                    div()
                                        .ui_font()
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text())
                                        .child(format!("{}%", thread.context_pct)),
                                )
                                .child(
                                    div()
                                        .ui_font()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .child(format!("· {}", thread.context_used_label)),
                                ),
                        )
                        .child(detail_toggle),
                )
                // 可展开细分抽屉
                .when_some(detail_drawer, |el, drawer| el.child(drawer))
                // 高占用预警提示（gpui-component Alert）
                .when(thread.context_pct >= 70, |el| {
                    el.child(if thread.context_pct >= 90 {
                        Alert::error(
                            "chat-ctx-alert",
                            "上下文接近上限，建议立即执行 /compact 压缩",
                        )
                        .xsmall()
                    } else {
                        Alert::warning("chat-ctx-alert", "上下文占用较高，可考虑适时执行 /compact")
                            .xsmall()
                    })
                }),
        )
        .child(Separator::horizontal().color(line_hsla))
        // 本会话 / 上次请求汇总卡
        .child(
            div()
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(context_summary_box(
                    "本会话",
                    SharedString::from(sess_head),
                    SharedString::from(format!("输入 {}", fmt_tok(sess_ctx_input))),
                    SharedString::from(format!("输出 {}", fmt_tok(tel.total_output_tokens))),
                    SharedString::from(sess_cache_hit),
                    palette,
                ))
                .child(context_summary_box(
                    "上次请求",
                    SharedString::from(format!("{} tokens", fmt_tok(last_total))),
                    SharedString::from(format!("输入 {}", fmt_tok(last_ctx_input))),
                    SharedString::from(format!("输出 {}", fmt_tok(tel.last_output_tokens))),
                    SharedString::from(last_cache_hit),
                    palette,
                )),
        )
        .child(Separator::horizontal().color(line_hsla))
        .child(footer_row)
        .into_any_element()
}

/// 对话输入托盘「更多」菜单：导出 Markdown、输出速度与上下文用量。
pub(crate) fn render_chat_more_menu(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let tab_key = fm.active_tab().chat_key().to_owned();
    let export_key = tab_key.clone();
    menu_surface(220.0, palette)
        .child(
            div()
                .px(px(S_8))
                .py(px(S_4))
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child("更多"),
        )
        .child(
            menu_row(
                "chat-more-export",
                "导出 Markdown",
                Some(LucideIcon::FileText),
                false,
                None,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                close_chat_popover(this);
                this.export_chat_markdown_for_tab(&export_key, cx);
            })),
        )
        .child(
            menu_row(
                "chat-more-speed",
                "输出速度",
                Some(LucideIcon::Radio),
                false,
                None,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.fm.overlay = Some(FmOverlay::ChatSpeedMenu);
                cx.notify();
            })),
        )
        .child(
            menu_row(
                "chat-more-context",
                "上下文用量",
                Some(LucideIcon::Cpu),
                false,
                None,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.fm.overlay = Some(FmOverlay::ChatContextMenu);
                cx.notify();
            })),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context_segment_shares(pct: u8) -> [f32; 5] {
        let total = (pct as f32).clamp(0.0, 100.0);
        let weights = [0.68, 0.07, 0.07, 0.11, 0.07];
        weights.map(|w| total * w)
    }

    #[test]
    fn speed_avg_and_context_segments_are_proportional() {
        let ratio = speed_avg_ratio(&[2, 2, 1, 2, 2, 1, 8, 1, 1, 1, 1, 1]);
        assert!(ratio > 0.2 && ratio < 0.3);
        assert_eq!(speed_avg_ratio(&[]), 0.0);

        let segs = context_segment_shares(20);
        let sum: f32 = segs.iter().sum();
        assert!((sum - 20.0).abs() < 1e-4);
    }
}
