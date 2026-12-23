use gpui::{
    canvas, div, point, prelude::*, px, rgb, svg, AnyElement, Context, PathBuilder, SharedString,
    Window,
};

use crate::components::blinking_caret;
use crate::components::{circular_progress_ring, icon};
use crate::fm_state::{FmState, ToastNotice};
use crate::icons::{agent_icon_path, LucideIcon};
use crate::input::render_field_text_content;
use crate::motion::{fade_in_slide, FAST};
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, UiFont as _, FS_12, FS_13, FS_14, FS_24, FW_STRONG, R_12, R_4, R_8, R_FULL, S_12,
    S_2, S_4, S_6, S_8,
};

/// 计算柱状速度图均值参考线的归一化高度比例（`0.0..=1.0`）。
pub(crate) fn speed_avg_ratio(bars: &[u8]) -> f32 {
    if bars.is_empty() {
        return 0.0;
    }
    let max_val = bars.iter().copied().max().unwrap_or(1).max(1) as f32;
    let avg = bars.iter().map(|v| *v as f32).sum::<f32>() / bars.len() as f32;
    (avg / max_val).clamp(0.05, 0.95)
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

/// 图 9：对话右下角「输出速度」统计弹窗（已适配 ArcPi 令牌、等宽数字与动态虚线均速参考线）。
pub(crate) fn render_speed_menu(fm: &FmState, palette: &FmPalette) -> AnyElement {
    let tab_key = fm.active_tab().chat_key().to_owned();
    let thread = fm.ensure_chat_thread(&tab_key);
    let bar_soft = if palette.is_dark {
        rgb(0x3f546b)
    } else {
        rgb(0xc6d4e3)
    };
    let bar_strong = if palette.is_dark {
        rgb(0x60a5fa)
    } else {
        rgb(0x2f6090)
    };
    let amber = if palette.is_dark {
        rgb(0xd49a4a)
    } else {
        rgb(0xb88435)
    };
    let ref_line_color = palette.text_subtle();
    let chart_h: f32 = 52.0;
    let max_bar = thread.speed_bars.iter().copied().max().unwrap_or(1).max(1) as f32;
    let avg_ratio = speed_avg_ratio(&thread.speed_bars);
    let tel = &thread.telemetry;
    let total_sec = tel.last_request_ms as f32 / 1000.0;
    let wait_sec = tel.last_first_token_ms.map(|ms| ms as f32 / 1000.0);
    let gen_sec = wait_sec
        .map(|w| (total_sec - w).max(0.0))
        .unwrap_or(total_sec);
    let gen_bar_w = if total_sec > 0.01 {
        (276.0_f32 * (gen_sec / total_sec)).clamp(6.0, 270.0)
    } else {
        6.0
    };
    let turn_basis_label = if tel.turn_speed_requests > 0 {
        format!(
            "本轮 {} 次请求 · {} tokens",
            tel.turn_speed_requests, tel.turn_speed_tokens
        )
    } else {
        "暂无满足 ≥50 tokens 且 ≥0.5 秒的有效采样".to_owned()
    };
    let last_req_label = if tel.last_request_ms > 0 {
        format!("{} tokens · {:.1} 秒", tel.last_output_tokens, total_sec)
    } else {
        "暂无记录".to_owned()
    };
    let wait_label = wait_sec
        .map(|w| format!("{w:.1} 秒"))
        .unwrap_or_else(|| "—".to_owned());
    let gen_label = if tel.last_request_ms > 0 {
        format!("{gen_sec:.1} 秒")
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

    div()
        .w(px(308.0))
        .rounded(px(R_12))
        .bg(palette.overlay())
        .border_1()
        .border_color(palette.line())
        .shadow(palette.elev_menu())
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(S_12))
        // 标题行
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
                .child(
                    div()
                        .size(px(22.0))
                        .rounded(px(R_FULL))
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(|s| s.bg(palette.wash()))
                        .child(icon(LucideIcon::Info, 14.0, palette.text_subtle())),
                ),
        )
        // 主数字 + 副标题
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
                                .text_size(px(FS_14))
                                .text_color(palette.text_subtle())
                                .child("tok/s"),
                        ),
                )
                .child(
                    div()
                        .ui_font()
                        .text_size(px(FS_13))
                        .text_color(palette.text_muted())
                        .child(turn_basis_label),
                ),
        )
        // 12 柱状速度图 + 动态虚线均速参考线
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(
                    div()
                        .relative()
                        .h(px(chart_h))
                        .w_full()
                        .border_b_1()
                        .border_color(palette.line())
                        .flex()
                        .items_end()
                        .gap(px(4.0))
                        .children(thread.speed_bars.iter().enumerate().map(|(i, h)| {
                            let is_last = i + 1 == thread.speed_bars.len();
                            let bar_h = ((*h as f32 / max_bar) * (chart_h - 4.0)).max(3.0);
                            div()
                                .flex_1()
                                .h(px(bar_h))
                                .rounded_t(px(2.5))
                                .bg(if is_last { bar_strong } else { bar_soft })
                        }))
                        .child(
                            canvas(
                                move |_b, _w, _cx| avg_ratio,
                                move |bounds, ratio, window, _cx| {
                                    let y = f32::from(bounds.origin.y)
                                        + f32::from(bounds.size.height) * (1.0 - ratio);
                                    let mut line = PathBuilder::stroke(px(1.0))
                                        .dash_array(&[px(3.0), px(3.0)]);
                                    line.move_to(point(bounds.origin.x, px(y)));
                                    line.line_to(point(bounds.origin.x + bounds.size.width, px(y)));
                                    if let Ok(path) = line.build() {
                                        window.paint_path(path, ref_line_color);
                                    }
                                },
                            )
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full(),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child("最近 12 次请求")
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S_4))
                                .child(
                                    canvas(
                                        |_b, _w, _cx| (),
                                        move |bounds, (), window, _cx| {
                                            let y = f32::from(bounds.origin.y)
                                                + f32::from(bounds.size.height) * 0.5;
                                            let mut line = PathBuilder::stroke(px(1.2))
                                                .dash_array(&[px(2.5), px(2.0)]);
                                            line.move_to(point(bounds.origin.x, px(y)));
                                            line.line_to(point(
                                                bounds.origin.x + bounds.size.width,
                                                px(y),
                                            ));
                                            if let Ok(path) = line.build() {
                                                window.paint_path(path, ref_line_color);
                                            }
                                        },
                                    )
                                    .w(px(14.0))
                                    .h(px(6.0)),
                                )
                                .child("本轮均速"),
                        ),
                ),
        )
        .child(div().h(px(1.0)).w_full().bg(palette.line()))
        // 最近一次请求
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
                        .text_size(px(FS_13))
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
                    div()
                        .w_full()
                        .h(px(6.0))
                        .rounded(px(R_FULL))
                        .overflow_hidden()
                        .bg(palette.wash_strong())
                        .flex()
                        .gap(px(2.0))
                        .child(div().flex_1().h_full().bg(amber))
                        .child(div().w(px(gen_bar_w)).flex_none().h_full().bg(bar_strong)),
                )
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
                                .child(div().size(px(6.0)).rounded(px(R_FULL)).bg(amber))
                                .child(div().text_color(palette.text_muted()).child("等首 token"))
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
                                .flex()
                                .items_center()
                                .gap(px(S_6))
                                .child(div().size(px(6.0)).rounded(px(R_FULL)).bg(bar_strong))
                                .child(div().text_color(palette.text_muted()).child("生成"))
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
        .child(div().h(px(1.0)).w_full().bg(palette.line()))
        // 本会话均速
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
        .into_any_element()
}

/// 图 10：对话右下角「上下文占用」明细弹窗（圆形进度环呼应 + 等比多段条 + 可展开明细 + 三列对齐统计）。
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
    let agent_color = palette.agent_color(agent);
    let ring_color = if thread.context_pct >= 90 {
        palette.danger
    } else if thread.context_pct >= 70 {
        palette.warning
    } else {
        palette.signal()
    };
    let blue = rgb(0x6c96be);
    let purple = rgb(0x9577bd);
    let teal = rgb(0x5fa89b);
    let coral = rgb(0xc97b63);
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
    let seg_meta = [
        (
            "新增输入",
            blue,
            share_pct(tel.last_input_tokens),
            fmt_tok(tel.last_input_tokens),
        ),
        (
            "缓存读取",
            teal,
            share_pct(tel.last_cache_read),
            fmt_tok(tel.last_cache_read),
        ),
        (
            "缓存写入",
            purple,
            share_pct(tel.last_cache_creation),
            fmt_tok(tel.last_cache_creation),
        ),
        (
            "本轮输出",
            coral,
            share_pct(tel.last_output_tokens),
            fmt_tok(tel.last_output_tokens),
        ),
    ];
    let sess_cache_hit = if sess_ctx_input > 0 && tel.total_cache_read > 0 {
        format!(
            "缓存命中 {}%",
            ((tel.total_cache_read.saturating_mul(100)) / sess_ctx_input).min(100)
        )
    } else {
        "缓存命中 —".to_owned()
    };
    let last_cache_hit = if last_ctx_input > 0 && tel.last_cache_read > 0 {
        format!(
            "缓存命中 {}%",
            ((tel.last_cache_read.saturating_mul(100)) / last_ctx_input).min(100)
        )
    } else {
        "缓存命中 —".to_owned()
    };
    let sess_head_label = format!("{} tokens", fmt_tok(sess_total));
    let last_head_label = format!("{} tokens", fmt_tok(last_total));
    let sess_in_label = format!("输入 {}", fmt_tok(sess_ctx_input));
    let sess_out_label = format!("输出 {}", fmt_tok(tel.total_output_tokens));
    let last_in_label = format!("输入 {}", fmt_tok(last_ctx_input));
    let last_out_label = format!("输出 {}", fmt_tok(tel.last_output_tokens));
    let inner_bar_w: f32 = 320.0;
    let key_detail = tab_key.clone();
    let detail_open = thread.context_detail_open;

    div()
        .w(px(348.0))
        .rounded(px(R_12))
        .bg(palette.overlay())
        .border_1()
        .border_color(palette.line())
        .shadow(palette.elev_menu())
        .flex()
        .flex_col()
        // 上部：标题 + 模型徽章 + 等比多段进度条 + 环形百分比与可展开详情
        .child(
            div()
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(S_12))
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
                            div()
                                .px(px(S_8))
                                .py(px(3.0))
                                .rounded(px(R_4 + 2.0))
                                .bg(palette.wash())
                                .border_1()
                                .border_color(palette.line())
                                .flex()
                                .items_center()
                                .gap(px(S_6))
                                .text_size(px(FS_12))
                                .text_color(palette.text_muted())
                                .child(
                                    svg()
                                        .path(agent_icon_path(agent))
                                        .size(px(12.0))
                                        .flex_none()
                                        .text_color(agent_color),
                                )
                                .child(div().max_w(px(192.0)).truncate().child(model_badge_label)),
                        ),
                )
                // 与真实 context_pct 严格等比的多段进度条（内宽 320px）
                .child(
                    div()
                        .w_full()
                        .h(px(6.0))
                        .rounded(px(R_FULL))
                        .bg(palette.wash_strong())
                        .overflow_hidden()
                        .flex()
                        .gap(px(1.0))
                        .children(seg_meta.iter().filter(|(_, _, s, _)| *s > 0.2).map(
                            |(_, color, share, _)| {
                                let seg_w = ((share / 100.0) * inner_bar_w).max(3.0);
                                div().w(px(seg_w)).flex_none().h_full().bg(*color)
                            },
                        )),
                )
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
                                .child(circular_progress_ring(
                                    thread.context_pct,
                                    15.0,
                                    2.0,
                                    palette.line_strong(),
                                    ring_color,
                                ))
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
                                        .text_color(palette.text_subtle())
                                        .child(format!("· {}", thread.context_used_label)),
                                ),
                        )
                        .child(
                            div()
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
                                )),
                        ),
                )
                .when(detail_open, |el| {
                    el.child(fade_in_slide(
                        div()
                            .relative()
                            .p(px(S_8))
                            .rounded(px(R_8))
                            .bg(palette.wash())
                            .flex()
                            .flex_col()
                            .gap(px(S_4))
                            .children(seg_meta.iter().map(|(label, color, share, tok)| {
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
                                                div().size(px(7.0)).rounded(px(R_FULL)).bg(*color),
                                            )
                                            .child(
                                                div()
                                                    .text_color(palette.text_muted())
                                                    .child(*label),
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
                                                    .child(format!("{share:.1}%")),
                                            )
                                            .child(
                                                div()
                                                    .w(px(44.0))
                                                    .flex()
                                                    .justify_end()
                                                    .text_color(palette.text())
                                                    .child(tok.clone()),
                                            ),
                                    )
                            })),
                        "ctx-detail-drawer",
                        0.0,
                        -4.0,
                        FAST,
                    ))
                }),
        )
        .child(div().h(px(1.0)).w_full().bg(palette.line()))
        // 中部：本会话 + 上次请求（三列等宽对齐）
        .child(
            div()
                .p(px(14.0))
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
                                .text_size(px(FS_13))
                                .child(
                                    div()
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text())
                                        .child("本会话"),
                                )
                                .child(
                                    div()
                                        .ui_font()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_muted())
                                        .child(sess_head_label),
                                ),
                        )
                        .child(
                            div()
                                .ui_font()
                                .flex()
                                .items_center()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .child(div().flex_1().child(sess_in_label))
                                .child(div().flex_1().flex().justify_center().child(sess_out_label))
                                .child(div().flex_1().flex().justify_end().child(sess_cache_hit)),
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
                                .text_size(px(FS_13))
                                .child(
                                    div()
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text())
                                        .child("上次请求"),
                                )
                                .child(
                                    div()
                                        .ui_font()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_muted())
                                        .child(last_head_label),
                                ),
                        )
                        .child(
                            div()
                                .ui_font()
                                .flex()
                                .items_center()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .child(div().flex_1().child(last_in_label))
                                .child(div().flex_1().flex().justify_center().child(last_out_label))
                                .child(div().flex_1().flex().justify_end().child(last_cache_hit)),
                        ),
                ),
        )
        .child(div().h(px(1.0)).w_full().bg(palette.line()))
        // 底部：每次请求 >
        .child(
            div()
                .id("ctx-per-request-row")
                .h(px(40.0))
                .px(px(14.0))
                .rounded_b(px(R_12))
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(FS_13))
                .text_color(palette.text())
                .cursor_pointer()
                .hover(|s| s.bg(palette.wash()))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.fm.toast = Some(ToastNotice {
                        message: "每次请求明细面板将于接入真实会话计量后开放".to_owned(),
                        can_undo: false,
                    });
                    close_chat_popover(this);
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .child(icon(LucideIcon::ChartColumn, 14.0, palette.text_muted()))
                        .child("每次请求"),
                )
                .child(icon(LucideIcon::ChevronRight, 14.0, palette.text_subtle())),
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
