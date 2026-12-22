use gpui::{
    canvas, div, linear_color_stop, linear_gradient, prelude::*, px, rgb, svg, Context,
    ScrollHandle, SharedString,
};

use crate::components::{circular_progress_ring, icon, icon_button, IconButtonSize};
use crate::fm_state::{ChatMessageItem, ComposerProbes, FmOverlay, FmState, HostKind, ToastNotice};
use crate::fm_views::render_folder_icon;
use crate::icons::{agent_icon_path, LucideIcon};
use crate::motion::fisheye_weight;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, UiFont as _, FS_12, FS_13, FS_14, FS_15, R_4, R_8, R_FULL, R_PAPER, S_12, S_16, S_2,
    S_20, S_24, S_4, S_6, S_8,
};
use crate::trace_view::render_trace_group;

fn copy_toast(this: &mut ArcPiShell, msg: &'static str) {
    this.fm.toast = Some(ToastNotice {
        message: msg.to_owned(),
        can_undo: false,
    });
}

/// 正在使用中的对话界面（大字号可读排版 + 零依赖弹簧磁吸鱼眼导航条 + 真实 ScrollHandle 跳转 + 图 2~10 完整细节）。
pub fn render_active_chat_page(
    fm: &FmState,
    chat_scroll: &ScrollHandle,
    probes: ComposerProbes,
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

    let tick_count = nav_item_count;
    let active_tick = nav_active.min(tick_count.saturating_sub(1));
    let tick_hit_h = if tick_count <= 8 {
        14.0
    } else if tick_count <= 18 {
        12.0
    } else {
        10.0
    };
    let show_nav_card = tick_count > 0 && (nav_open || nav_open_t > 0.01);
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
                .pb(px(52.0))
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
                            let wave = fisheye_weight(dist, 1.8);
                            let is_active = i == active_tick;
                            let is_hover = nav_hover == Some(i);
                            let base_w = if is_active { 14.0 } else { 6.0 };
                            let w =
                                base_w + (24.0 - base_w) * wave * (0.45 + 0.55 * nav_hover_strength);
                            let h = 1.2
                                + 1.2 * wave * nav_hover_strength
                                + if is_active { 0.6 } else { 0.0 };
                            let bar_color = if is_hover || is_active || wave > 0.78 {
                                palette.text()
                            } else if wave > 0.35 && nav_hover_strength > 0.1 {
                                palette.text_muted()
                            } else {
                                palette.line_strong()
                            };
                            let mapped_turn = i;
                            let jump_idx = nav_items
                                .get(mapped_turn)
                                .map(|c| c.item_idx)
                                .unwrap_or(0);
                            let key_hov = tab_key.clone();
                            let key_clk = tab_key.clone();
                            div()
                                .id(SharedString::from(format!("chat-nav-tick-{i}")))
                                .w_full()
                                .h(px(tick_hit_h))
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
                    let hover_turn = nav_hover.map(|t| t.min(tick_count.saturating_sub(1)));
                    let card = div()
                        .relative()
                        .left(px(-14.0 * (1.0 - nav_hover_strength)))
                        .opacity(nav_hover_strength)
                        .w(px(320.0))
                        .rounded(px(12.0))
                        .bg(palette.overlay())
                        .border_1()
                        .border_color(palette.line_strong())
                        .shadow(palette.elev_menu())
                        .child(
                            div()
                                .id("chat-nav-card-scroll")
                                .w_full()
                                .max_h(px(380.0))
                                .p(px(S_6))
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
                                })),
                        );
                    el.child(card)
                }),
        )
        // 底部一体式「回复...」托盘区（顶部叠加 Codex 风格三段柔化渐隐遮罩，消除正文与输入框之间的硬切边界）
        .child({
            let surf = palette.surface();
            let stop_0 = surf.alpha(0.0);
            let stop_1 = surf.alpha(0.28);
            let stop_2 = surf.alpha(0.72);
            let stop_3 = surf.alpha(1.0);
            div()
                .relative()
                .w_full()
                .flex_none()
                .bg(surf)
                .px(px(S_24))
                .pt(px(22.0))
                .pb(px(30.0))
                .flex()
                .flex_col()
                .items_center()
                // 柔化过渡带（无交互，滚轮与点击完全穿透；左避开磁吸导航刻度轨）
                .child(
                    div()
                        .absolute()
                        .left(px(34.0))
                        .right_0()
                        .top(px(-48.0))
                        .h(px(48.0))
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .w_full()
                                .h(px(20.0))
                                .bg(linear_gradient(
                                    180.0,
                                    linear_color_stop(stop_0, 0.0),
                                    linear_color_stop(stop_1, 1.0),
                                )),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(16.0))
                                .bg(linear_gradient(
                                    180.0,
                                    linear_color_stop(stop_1, 0.0),
                                    linear_color_stop(stop_2, 1.0),
                                )),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(12.0))
                                .bg(linear_gradient(
                                    180.0,
                                    linear_color_stop(stop_2, 0.0),
                                    linear_color_stop(stop_3, 1.0),
                                )),
                        ),
                )
                .child(
                    div()
                        .relative()
                        .w_full()
                        .max_w(px(820.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .child(
                            div()
                                .relative()
                                .w_full()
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
                                // 零开销边界探测：记录托盘在窗口中的真实 [left, top, right, bottom]，供弹窗底部向上锚定
                                .child(
                                    canvas(
                                        {
                                            let tray = probes.tray.clone();
                                            move |bounds, _w, _cx| {
                                                let l = f32::from(bounds.origin.x);
                                                let t = f32::from(bounds.origin.y);
                                                let r = l + f32::from(bounds.size.width);
                                                let b = t + f32::from(bounds.size.height);
                                                tray.set(Some([l, t, r, b]));
                                            }
                                        },
                                        |_bounds, (), _w, _cx| {},
                                    )
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .size_full(),
                                )
                                // 内层回复输入卡片
                        .child(
                            div()
                                .relative()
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
                                    canvas(
                                        {
                                            let card_bottom = probes.card_bottom.clone();
                                            move |bounds, _w, _cx| {
                                                let b = f32::from(bounds.origin.y)
                                                    + f32::from(bounds.size.height);
                                                card_bottom.set(Some(b));
                                            }
                                        },
                                        |_bounds, (), _w, _cx| {},
                                    )
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .size_full(),
                                )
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
                                        .relative()
                                        .w_full()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(S_8))
                                        .child(
                                            canvas(
                                                {
                                                    let inner_bar_top = probes.inner_bar_top.clone();
                                                    move |bounds, _w, _cx| {
                                                        inner_bar_top
                                                            .set(Some(f32::from(bounds.origin.y)));
                                                    }
                                                },
                                                |_bounds, (), _w, _cx| {},
                                            )
                                            .absolute()
                                            .top_0()
                                            .left_0()
                                            .size_full(),
                                        )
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
                                                        .bg(if matches!(
                                                            fm.overlay,
                                                            Some(FmOverlay::NewChatModelMenu)
                                                        ) {
                                                            palette.wash_strong()
                                                        } else {
                                                            palette.clear().into()
                                                        })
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
                                                .child(
                                                    div()
                                                        .ui_font()
                                                        .child(format!("{} tok/s", thread.tok_per_sec)),
                                                ),
                                        )
                                        .child({
                                            let ctx_open = matches!(
                                                fm.overlay,
                                                Some(FmOverlay::ChatContextMenu)
                                            );
                                            let ring_fill = if thread.context_pct >= 90 {
                                                palette.danger
                                            } else if thread.context_pct >= 70 {
                                                if palette.is_dark {
                                                    rgb(0xf59e0b)
                                                } else {
                                                    rgb(0xd97706)
                                                }
                                            } else if ctx_open {
                                                palette.signal()
                                            } else {
                                                palette.text_muted()
                                            };
                                            let ring_track = palette.line_strong();
                                            div()
                                                .id("ac-context-btn")
                                                .h(px(26.0))
                                                .px(px(S_8))
                                                .rounded(px(R_8))
                                                .bg(if ctx_open {
                                                    palette.wash_strong()
                                                } else {
                                                    palette.clear().into()
                                                })
                                                .flex()
                                                .items_center()
                                                .gap(px(S_6))
                                                .text_size(px(FS_13))
                                                .text_color(if ctx_open {
                                                    palette.text()
                                                } else {
                                                    palette.text_muted()
                                                })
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
                                                .child(circular_progress_ring(
                                                    thread.context_pct,
                                                    14.0,
                                                    1.8,
                                                    ring_track,
                                                    ring_fill,
                                                ))
                                                .child(
                                                    div()
                                                        .ui_font()
                                                        .child(format!("{}%", thread.context_pct)),
                                                )
                                        }),
                                ),
                        ),
                        )
                        // 悬浮回底按钮：放在托盘上方 10px 净空处（top = -38px），弹窗打开时隐藏以免穿帮
                        .when(
                            !matches!(
                                fm.overlay,
                                Some(
                                    FmOverlay::NewChatAttachMenu
                                        | FmOverlay::NewChatApprovalMenu
                                        | FmOverlay::NewChatModelMenu
                                        | FmOverlay::ChatGitMenu
                                        | FmOverlay::ChatSpeedMenu
                                        | FmOverlay::ChatContextMenu
                                )
                            ),
                            |el| {
                                el.child(
                                    div()
                                        .id("chat-scroll-bottom")
                                        .absolute()
                                        .top(px(-38.0))
                                        .size(px(28.0))
                                        .rounded(px(R_FULL))
                                        .bg(palette.overlay())
                                        .border_1()
                                        .border_color(palette.line())
                                        .shadow(palette.elev_float())
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(palette.wash_strong()))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.chat_scroll.scroll_to_item(last_msg_idx);
                                            cx.notify();
                                        }))
                                        .child(icon(
                                            LucideIcon::ChevronDown,
                                            14.0,
                                            palette.text_muted(),
                                        )),
                                )
                            },
                        ),
                )
        })
}
