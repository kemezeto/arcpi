use gpui::{div, prelude::*, px, rgb, svg, AnyElement, Context, SharedString};

use crate::components::icon;
use crate::fm_state::{FmState, ToastNotice};
use crate::icons::{agent_icon_path, LucideIcon};
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, UiFont as _, FS_12, FS_13, FS_14, FS_15, FS_24, FW_STRONG, R_4, R_8, R_FULL, S_12,
    S_2, S_4, S_6, S_8,
};

fn close_chat_popover(this: &mut ArcPiShell) {
    this.fm.overlay = None;
    this.fm.menu_anchor = None;
    let key = this.fm.active_tab().path.clone();
    if let Some(t) = this.fm.chat_threads.get_mut(&key) {
        t.git_search_focused = false;
    }
}

/// 图 8：对话底栏 Git 分支切换弹窗（已接入 `arcpi_core::git_service` 本地真实分支探测与切换）。
pub(crate) fn render_git_menu(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let tab_key = fm.active_tab().path.clone();
    let thread = fm.ensure_chat_thread(&tab_key);
    let current = thread
        .git_branch
        .clone()
        .unwrap_or_else(|| "main".to_owned());
    let query_raw = thread.git_search.value.trim().to_owned();
    let query = query_raw.to_lowercase();
    let search_text = if thread.git_search.value.is_empty() {
        "查找或新建分支".to_owned()
    } else if thread.git_search_focused {
        format!("{}|", thread.git_search.value)
    } else {
        thread.git_search.value.clone()
    };
    let branches: Vec<(String, String)> = thread
        .git_branches
        .into_iter()
        .filter(|(name, _)| query.is_empty() || name.to_lowercase().contains(&query))
        .collect();
    let key_for_focus = tab_key.clone();
    let key_for_curr = tab_key.clone();
    let key_for_new = tab_key.clone();
    let curr_clone = current.clone();
    let new_branch_name = query_raw.clone();

    div()
        .w(px(300.0))
        .rounded(px(12.0))
        .bg(palette.overlay())
        .border_1()
        .border_color(palette.line_strong())
        .shadow(palette.elev_menu())
        .overflow_hidden()
        .flex()
        .flex_col()
        // 搜索框
        .child(
            div()
                .id("chat-git-search")
                .m(px(S_6))
                .px(px(S_12))
                .h(px(34.0))
                .rounded(px(R_8))
                .bg(palette.wash())
                .flex()
                .items_center()
                .gap(px(S_8))
                .cursor_text()
                .on_click(cx.listener(move |this, _, _, cx| {
                    let t = this
                        .fm
                        .chat_threads
                        .entry(key_for_focus.clone())
                        .or_insert_with(|| crate::fm_state::ChatThread::sample_for("开始实现吧"));
                    t.git_search_focused = true;
                    this.fm.chat_reply_focused = false;
                    cx.notify();
                }))
                .child(icon(LucideIcon::Search, 14.0, palette.text_subtle()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(FS_14))
                        .text_color(if thread.git_search.value.is_empty() {
                            palette.text_subtle()
                        } else {
                            palette.text()
                        })
                        .truncate()
                        .child(search_text),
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

/// 图 9：对话右下角「输出速度」统计弹窗。
pub(crate) fn render_speed_menu(fm: &FmState, palette: &FmPalette) -> AnyElement {
    let tab_key = fm.active_tab().path.clone();
    let thread = fm.ensure_chat_thread(&tab_key);
    let bar_soft = if palette.is_dark {
        rgb(0x4b637c)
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

    div()
        .w(px(300.0))
        .rounded(px(14.0))
        .bg(palette.overlay())
        .border_1()
        .border_color(palette.line_strong())
        .shadow(palette.elev_menu())
        .p(px(14.0))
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
                .child(icon(LucideIcon::Info, 15.0, palette.text_subtle())),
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
                                .text_size(px(FS_24))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child(format!("{}", thread.tok_per_sec)),
                        )
                        .child(
                            div()
                                .text_size(px(FS_15))
                                .text_color(palette.text_subtle())
                                .child("tok/s"),
                        ),
                )
                .child(
                    div()
                        .text_size(px(FS_13))
                        .text_color(palette.text_muted())
                        .child("本轮 2 次请求 · 169 tokens"),
                ),
        )
        // 12 柱状速度图
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_6))
                .child(
                    div()
                        .h(px(48.0))
                        .border_b_1()
                        .border_color(palette.line_strong())
                        .flex()
                        .items_end()
                        .gap(px(4.0))
                        .children(thread.speed_bars.iter().enumerate().map(|(i, h)| {
                            let is_last = i + 1 == thread.speed_bars.len();
                            div()
                                .flex_1()
                                .h(px((*h as f32 * 5.0).max(3.0)))
                                .rounded_t(px(2.0))
                                .bg(if is_last { bar_strong } else { bar_soft })
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child("最近 12 次请求")
                        .child("---- 本轮均速"),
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
                                .text_color(palette.text_subtle())
                                .child("65 tokens · 3.7 秒"),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(5.0))
                        .rounded(px(R_FULL))
                        .overflow_hidden()
                        .flex()
                        .gap(px(2.0))
                        .child(div().flex_1().h_full().bg(amber))
                        .child(div().w(px(12.0)).h_full().bg(bar_strong)),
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
                                .gap(px(S_6))
                                .child(div().size(px(6.0)).rounded(px(R_FULL)).bg(amber))
                                .child(div().text_color(palette.text_muted()).child("等首 token"))
                                .child(div().text_color(palette.text()).child("3.6 秒")),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S_6))
                                .child(div().size(px(6.0)).rounded(px(R_FULL)).bg(bar_strong))
                                .child(div().text_color(palette.text_muted()).child("生成"))
                                .child(div().text_color(palette.text()).child("0.1 秒")),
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
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child("188 tok/s · 90 次请求"),
                ),
        )
        .into_any_element()
}

/// 图 10：对话右下角「上下文占用」明细弹窗。
pub(crate) fn render_context_menu(fm: &FmState, palette: &FmPalette) -> AnyElement {
    let tab_key = fm.active_tab().path.clone();
    let thread = fm.ensure_chat_thread(&tab_key);
    let agent = &fm.new_chat.agent;
    let lower = agent.to_lowercase();
    let agent_color = if lower.contains("claude") {
        rgb(0xd97757)
    } else if lower.contains("pi") {
        rgb(0xa78bfa)
    } else {
        rgb(0x60a5fa)
    };
    let blue = rgb(0x7ca1c4);
    let purple = rgb(0x8e6fb3);
    let yellow = rgb(0xcab66e);
    let teal = rgb(0x68ab9f);
    let coral = rgb(0xc87f68);

    div()
        .w(px(336.0))
        .rounded(px(14.0))
        .bg(palette.overlay())
        .border_1()
        .border_color(palette.line_strong())
        .shadow(palette.elev_menu())
        .overflow_hidden()
        .flex()
        .flex_col()
        // 上部：标题 + 模型徽章 + 多段进度条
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
                                .text_color(palette.text_muted())
                                .child("上下文"),
                        )
                        .child(
                            div()
                                .px(px(S_8))
                                .py(px(3.0))
                                .rounded(px(R_4 + 2.0))
                                .bg(palette.wash())
                                .flex()
                                .items_center()
                                .gap(px(S_6))
                                .text_size(px(FS_12))
                                .text_color(palette.text_muted())
                                .child(
                                    svg()
                                        .path(agent_icon_path(agent))
                                        .size(px(12.0))
                                        .text_color(agent_color),
                                )
                                .child(fm.new_chat.model_button_label()),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(6.0))
                        .rounded(px(R_FULL))
                        .bg(palette.wash_strong())
                        .overflow_hidden()
                        .flex()
                        .gap(px(1.0))
                        .child(div().w(px(58.0)).h_full().bg(blue))
                        .child(div().w(px(6.0)).h_full().bg(purple))
                        .child(div().w(px(6.0)).h_full().bg(yellow))
                        .child(div().w(px(8.0)).h_full().bg(teal))
                        .child(div().w(px(5.0)).h_full().bg(coral)),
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
                                .gap(px(S_6))
                                .child(
                                    div()
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text())
                                        .child(format!("{}%", thread.context_pct)),
                                )
                                .child(
                                    div()
                                        .text_color(palette.text_subtle())
                                        .child(format!("· {}", thread.context_used_label)),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S_2))
                                .text_color(rgb(0x4a7bb0))
                                .child("详情")
                                .child(icon(LucideIcon::ChevronDown, 12.0, rgb(0x4a7bb0))),
                        ),
                ),
        )
        .child(div().h(px(1.0)).w_full().bg(palette.line()))
        // 中部：本会话 + 上次请求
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
                        .gap(px(S_4))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(FS_14))
                                .child(
                                    div()
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text())
                                        .child("本会话"),
                                )
                                .child(
                                    div()
                                        .mono_font()
                                        .text_size(px(FS_13))
                                        .text_color(palette.text_muted())
                                        .child("16.3亿 tokens · ≈ US$131.17"),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(FS_13))
                                .text_color(palette.text_subtle())
                                .child("输入 16.3亿")
                                .child("输出 221.9万")
                                .child("缓存命中 99%"),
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
                                .text_size(px(FS_14))
                                .child(
                                    div()
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text())
                                        .child("上次请求"),
                                )
                                .child(
                                    div()
                                        .mono_font()
                                        .text_size(px(FS_13))
                                        .text_color(palette.text_muted())
                                        .child("20.6万 tokens"),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(FS_13))
                                .text_color(palette.text_subtle())
                                .child("输入 20.6万")
                                .child("输出 65")
                                .child("缓存命中 —"),
                        ),
                ),
        )
        .child(div().h(px(1.0)).w_full().bg(palette.line()))
        // 底部：每次请求 >
        .child(
            div()
                .h(px(40.0))
                .px(px(14.0))
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(FS_13))
                .text_color(palette.text())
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
