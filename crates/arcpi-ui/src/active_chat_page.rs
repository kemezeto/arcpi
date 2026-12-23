use gpui::{
    canvas, div, linear_color_stop, linear_gradient, prelude::*, px, rgb, svg, Animation,
    AnimationExt as _, ClipboardItem, Context, ScrollHandle, SharedString, Window,
};
use std::time::Duration;

use crate::components::{
    animated_arc_spinner, blinking_caret, button, circular_progress_ring, icon, icon_button,
    ButtonSize, ButtonVariant, IconButtonSize,
};
use crate::file_changes_view::{render_file_changes_card, ChangeAnimState};
use crate::fm_state::{
    format_elapsed, ChatMessageItem, ComposerProbes, FmOverlay, FmState, HostKind, LivePhase,
    ToastNotice,
};
use crate::fm_views::render_folder_icon;
use crate::icons::{agent_icon_path, LucideIcon};
use crate::input::render_field_text_content;
use crate::markdown_view::{render_assistant_markdown, render_assistant_plain};
use crate::motion::{fade_in, MENU};
use crate::outline_rail::{render_outline_rail, OutlineItem, OutlineRailProps};
use crate::right_panel::render_chat_corner_actions;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, UiFont as _, FS_12, FS_13, FS_14, FS_15, R_8, R_FULL, R_PAPER, S_12, S_16, S_2,
    S_20, S_24, S_4, S_6, S_8,
};
use crate::trace_view::{render_trace_group, TraceAnimState};

/// 正式对话页当帧动画快照（保持 `render_active_chat_page` 参数精简）。
pub struct ChatAnimFrame<'a> {
    pub nav_wave_center: f32,
    pub nav_spread_t: f32,
    pub nav_open_t: f32,
    pub outline_glide: (f32, f32, f32),
    pub rail_compact: bool,
    pub changes: &'a [(usize, ChangeAnimState)],
    pub traces: &'a [(u64, TraceAnimState)],
    pub find: &'a crate::session_find::SessionFindState,
    pub decision_selections: &'a std::collections::HashMap<String, usize>,
}

fn copy_toast(this: &mut ArcPiShell, msg: &'static str) {
    this.fm.toast = Some(ToastNotice {
        message: msg.to_owned(),
        can_undo: false,
    });
}

/// 正在使用中的对话界面（大字号可读排版 + 零依赖弹簧磁吸鱼眼导航条 + 真实 ScrollHandle 跳转 + 图 2~10 完整细节）。
#[allow(clippy::too_many_arguments)]
pub fn render_active_chat_page(
    fm: &FmState,
    tab_key: &str,
    pane_focused: bool,
    chat_scroll: &ScrollHandle,
    probes: ComposerProbes,
    anim: ChatAnimFrame<'_>,
    window: &Window,
    palette: FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> impl IntoElement {
    let nav_wave_center = anim.nav_wave_center;
    let nav_spread_t = anim.nav_spread_t;
    let nav_open_t = anim.nav_open_t;
    let changes_anim = anim.changes;
    let trace_anim = anim.traces;
    let tab_key = tab_key.to_owned();
    let thread = fm.ensure_chat_thread(&tab_key);
    let render_limit = thread.render_limit.max(40);
    let expanded_long = thread.expanded_long_messages.clone();
    let current_turn_plan = crate::plan_progress::extract_current_turn_plan(&thread.items);
    let queued_prompts = thread.queued_prompts.clone();
    let draft = &fm.new_chat;
    let reply_value = &fm.chat_reply_input.value;
    let has_text = !reply_value.trim().is_empty();
    let input_focused = fm.chat_reply_focused && pane_focused;
    let send_lit = has_text;
    fm.chat_reply_input.prepare_layout(15.0);
    let reply_layout_paint = fm.chat_reply_input.layout_cell();

    let active_agent_label = if thread.agent_label.trim().is_empty() {
        draft.agent.as_str()
    } else {
        thread.agent_label.as_str()
    };
    let agent_color = palette.agent_color(active_agent_label);
    let active_model_label = thread
        .telemetry
        .live_model
        .clone()
        .or_else(|| thread.launch_model.clone())
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| draft.model_button_label());

    let (project_label, host_kind) = fm
        .active_thread_project_host(&tab_key)
        .or_else(|| {
            tab_key
                .rsplit_once('/')
                .map(|(proj, _)| (proj.to_owned(), HostKind::ThisPc))
        })
        .or_else(|| {
            fm.project_path_for_chat_key(&tab_key).map(|p| {
                let name = p
                    .rsplit(['\\', '/'])
                    .find(|s| !s.is_empty())
                    .unwrap_or(&p)
                    .to_owned();
                (name, HostKind::ThisPc)
            })
        })
        .unwrap_or_else(|| ("未关联项目".to_owned(), draft.host));

    let host_label = match host_kind {
        HostKind::ThisPc => "本机",
        HostKind::Wsl => "WSL",
    };
    let host_brand = match host_kind {
        HostKind::ThisPc => arcpi_kit::OsBrandIcon::Windows,
        HostKind::Wsl => arcpi_kit::OsBrandIcon::Linux,
    };
    let show_speed_btn =
        !thread.telemetry.speed_readings.is_empty() || (!thread.is_live && thread.tok_per_sec > 0);
    let show_context_btn =
        thread.telemetry.context_window.is_some() || (!thread.is_live && thread.context_pct > 0);

    // 将连续的 (Trace, Assistant) 合并为同一显示块：执行过程 → 输出正文 → 文件改动 → 悬浮操作/元信息条
    enum DisplayItem {
        User {
            mi: usize,
            text: String,
            source: String,
            timestamp: String,
        },
        AssistantTurn {
            trace: Option<crate::fm_state::TraceGroup>,
            asst_mi: usize,
            parts: Vec<(bool, String)>,
            meta: String,
            changes: Option<crate::fm_state::FileChangeSet>,
        },
        TraceOnly(crate::fm_state::TraceGroup),
    }

    let find_active = pane_focused && anim.find.open;
    let find_matches = if find_active {
        crate::session_find::find_matches_in_thread(&thread.items, &anim.find.query)
    } else {
        Vec::new()
    };
    let find_hits = if find_active && !find_matches.is_empty() {
        crate::session_find::hit_counts_by_nav_turn(&thread.nav_items, &find_matches)
    } else {
        Vec::new()
    };
    let raw_count = thread.items.len();
    let mut item_to_display_idx = vec![0usize; raw_count];
    let mut display_items: Vec<DisplayItem> = Vec::with_capacity(raw_count);
    let mut iter = thread.items.into_iter().enumerate().peekable();
    while let Some((mi, item)) = iter.next() {
        let disp_idx = display_items.len();
        item_to_display_idx[mi] = disp_idx;
        match item {
            ChatMessageItem::User {
                text,
                source,
                timestamp,
            } => display_items.push(DisplayItem::User {
                mi,
                text,
                source,
                timestamp,
            }),
            ChatMessageItem::Trace(group) => {
                if matches!(iter.peek(), Some((_, ChatMessageItem::Assistant { .. }))) {
                    if let Some((
                        asst_mi,
                        ChatMessageItem::Assistant {
                            parts,
                            meta,
                            changes,
                        },
                    )) = iter.next()
                    {
                        item_to_display_idx[asst_mi] = disp_idx;
                        display_items.push(DisplayItem::AssistantTurn {
                            trace: Some(group),
                            asst_mi,
                            parts,
                            meta,
                            changes,
                        });
                    }
                } else {
                    display_items.push(DisplayItem::TraceOnly(group));
                }
            }
            ChatMessageItem::Assistant {
                parts,
                meta,
                changes,
            } => display_items.push(DisplayItem::AssistantTurn {
                trace: None,
                asst_mi: mi,
                parts,
                meta,
                changes,
            }),
        }
    }

    let nav_open = thread.nav_open;
    let nav_active = thread.nav_active_idx;
    let nav_hover = thread.nav_hover_tick;
    let nav_items = thread.nav_items.clone();
    let nav_item_count = nav_items.len();
    let total_display = display_items.len();
    let visible_limit = render_limit.min(total_display).max(1);
    let render_start = total_display.saturating_sub(visible_limit);
    let hidden_display = render_start;
    let last_msg_idx = total_display.saturating_sub(1);
    let last_rendered_idx = total_display.saturating_sub(render_start).saturating_sub(1);
    let git_branch_opt = thread.git_branch.clone();
    let git_ahead = thread.git_ahead;
    let is_streaming = thread.is_streaming;
    let live_phase = thread.live_phase;
    let live_status_hint = thread.live_status_hint.clone();
    let live_elapsed_label = thread
        .stream_started_at
        .map(|t| format_elapsed(t.elapsed().as_secs_f32()));
    let pending_approvals = thread.pending_approvals;

    let _ = nav_item_count;
    let outline_glide = anim.outline_glide;
    let rail_compact = anim.rail_compact;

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
                .id(SharedString::from(format!("active-chat-scroll-{tab_key}")))
                .track_scroll(chat_scroll)
                .when(pane_focused, |el| {
                    el.on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, window, cx| {
                        this.on_chat_scroll(ev, window, cx);
                    }))
                })
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .pl(px(40.0))
                .pr(px(S_24))
                .pt(px(36.0))
                .pb(px(52.0))
                .flex()
                .flex_col()
                .when_some(current_turn_plan.as_ref(), |el, snap| {
                    el.child(crate::plan_progress::render_plan_progress_bar(
                        snap, &palette,
                    ))
                })
                .when(hidden_display > 0, |el| {
                    let key_load = tab_key.clone();
                    el.child(
                        div()
                            .w_full()
                            .flex()
                            .justify_center()
                            .pb(px(S_12))
                            .child(
                                button(
                                    "chat-load-earlier",
                                    format!("显示更早的 {hidden_display} 条消息"),
                                    None,
                                    ButtonVariant::Subtle,
                                    ButtonSize::Small,
                                    &palette,
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.fm.grow_chat_render_limit(&key_load, 80);
                                    cx.notify();
                                })),
                            ),
                    )
                })
                .children(
                    display_items
                        .into_iter()
                        .enumerate()
                        .filter(move |(idx, _)| *idx >= render_start)
                        .map(|(disp_idx, block)| {
                    let inner = match block {
                        // 图 6：用户气泡悬浮显示来源、时间、编辑与复制图标
                        DisplayItem::User {
                            mi,
                            text,
                            source,
                            timestamp,
                        } => {
                            let grp: SharedString = format!("user-msg-{mi}").into();
                            let forward_text_base = text.clone();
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
                                            .on_click({
                                                let edit_text = forward_text_base.clone();
                                                cx.listener(move |this, _, _, cx| {
                                                    this.fm.chat_reply_input.set_value(edit_text.clone());
                                                    this.fm.chat_reply_focused = true;
                                                    this.fm.new_chat.focused = false;
                                                    cx.notify();
                                                })
                                            }),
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
                                            .on_click({
                                                let copy_text = forward_text_base.clone();
                                                cx.listener(move |this, _, _, cx| {
                                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                                        copy_text.clone(),
                                                    ));
                                                    copy_toast(this, "已复制用户输入");
                                                    cx.notify();
                                                })
                                            }),
                                        )
                                        .child(
                                            icon_button(
                                                format!("usr-forward-{mi}"),
                                                LucideIcon::MessageSquare,
                                                IconButtonSize::Compact,
                                                false,
                                                true,
                                                &palette,
                                            )
                                            .on_click({
                                                let forward_text = forward_text_base.clone();
                                                cx.listener(move |this, _, _, cx| {
                                                    this.fm.overlay = Some(
                                                        crate::fm_state::FmOverlay::ForwardToSessionMenu {
                                                            text: forward_text.clone(),
                                                        },
                                                    );
                                                    this.fm.menu_anchor = None;
                                                    cx.notify();
                                                })
                                            }),
                                        ),
                                )
                                .into_any_element()
                        }
                        DisplayItem::TraceOnly(group) => {
                            let fallback_trace = TraceAnimState {
                                group_t: if group.expanded { 1.0 } else { 0.0 },
                                step_ts: group
                                    .steps
                                    .iter()
                                    .map(|s| (s.id, if s.expanded { 1.0 } else { 0.0 }))
                                    .collect(),
                            };
                            let t_anim = trace_anim
                                .iter()
                                .find(|(gid, _)| *gid == group.id)
                                .map(|(_, a)| a)
                                .unwrap_or(&fallback_trace);
                            render_trace_group(tab_key.clone(), group, t_anim, &palette, cx)
                                .into_any_element()
                        }
                        // 统一回答块：执行过程 → 输出正文 → 文件改动 → 悬浮操作/元信息条
                        DisplayItem::AssistantTurn {
                            trace,
                            asst_mi,
                            parts,
                            meta,
                            changes,
                        } => {
                            let grp: SharedString = format!("asst-msg-{asst_mi}").into();
                            let trace_elem = trace.map(|group| {
                                let fallback_trace = TraceAnimState {
                                    group_t: if group.expanded { 1.0 } else { 0.0 },
                                    step_ts: group
                                        .steps
                                        .iter()
                                        .map(|s| (s.id, if s.expanded { 1.0 } else { 0.0 }))
                                        .collect(),
                                };
                                let t_anim = trace_anim
                                    .iter()
                                    .find(|(gid, _)| *gid == group.id)
                                    .map(|(_, a)| a)
                                    .unwrap_or(&fallback_trace);
                                render_trace_group(tab_key.clone(), group, t_anim, &palette, cx)
                            });
                            let is_last_turn = disp_idx == last_msg_idx;
                            let show_reply_dot = pane_focused
                                && is_last_turn
                                && is_streaming
                                && live_phase == LivePhase::Replying;
                            let total_chars: usize =
                                parts.iter().map(|(_, text)| text.chars().count()).sum();
                            let long_collapsed =
                                total_chars > 12_000 && !expanded_long.contains(&asst_mi);
                            let render_parts = if long_collapsed {
                                truncate_parts_for_display(&parts, 6000)
                            } else {
                                parts.clone()
                            };
                            let assistant_body = if fm.settings.stream_markdown {
                                render_assistant_markdown(
                                    format!("md-{asst_mi}"),
                                    &render_parts,
                                    show_reply_dot,
                                    &palette,
                                    cx,
                                )
                            } else {
                                render_assistant_plain(
                                    format!("md-{asst_mi}"),
                                    &render_parts,
                                    show_reply_dot,
                                    &palette,
                                    cx,
                                )
                            };
                            div()
                                .w_full()
                                .group(grp.clone())
                                .flex()
                                .flex_col()
                                .gap(px(S_12))
                                .when_some(trace_elem, |el, te| el.child(te))
                                .child(assistant_body)
                                .when(long_collapsed, |el| {
                                    let key_long = tab_key.clone();
                                    el.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(S_8))
                                            .child(
                                                button(
                                                    format!("expand-long-{asst_mi}"),
                                                    format!("展开完整回复（共 {total_chars} 字符）"),
                                                    None,
                                                    ButtonVariant::Subtle,
                                                    ButtonSize::Small,
                                                    &palette,
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.fm
                                                        .toggle_long_message(&key_long, asst_mi);
                                                    cx.notify();
                                                })),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(FS_12))
                                                    .text_color(palette.text_subtle())
                                                    .child("长回复默认折叠显示前 6000 字符"),
                                            ),
                                    )
                                })
                                .when_some(
                                    changes.as_ref().filter(|s| !s.files.is_empty()),
                                    |el, set| {
                                        let fallback_anim = ChangeAnimState {
                                            group_t: if set.expanded { 1.0 } else { 0.0 },
                                            file_ts: set
                                                .files
                                                .iter()
                                                .map(|f| (f.id, if f.expanded { 1.0 } else { 0.0 }))
                                                .collect(),
                                        };
                                        let anim = changes_anim
                                            .iter()
                                            .find(|(idx, _)| *idx == asst_mi)
                                            .map(|(_, a)| a)
                                            .unwrap_or(&fallback_anim);
                                        el.child(render_file_changes_card(
                                            &tab_key, asst_mi, set, anim, &palette, cx,
                                        ))
                                    },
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
                                                format!("asst-copy-{asst_mi}"),
                                                LucideIcon::ClipboardPaste,
                                                IconButtonSize::Compact,
                                                false,
                                                true,
                                                &palette,
                                            )
                                            .on_click({
                                                let copy_text = parts
                                                    .iter()
                                                    .map(|(_, text)| text.as_str())
                                                    .collect::<Vec<_>>()
                                                    .join("\n");
                                                cx.listener(move |this, _, _, cx| {
                                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                                        copy_text.clone(),
                                                    ));
                                                    copy_toast(this, "已复制输出内容");
                                                    cx.notify();
                                                })
                                            }),
                                        )
                                        .child(
                                            icon_button(
                                                format!("asst-forward-{asst_mi}"),
                                                LucideIcon::MessageSquare,
                                                IconButtonSize::Compact,
                                                false,
                                                true,
                                                &palette,
                                            )
                                            .on_click({
                                                let forward_text = parts
                                                    .iter()
                                                    .map(|(_, text)| text.as_str())
                                                    .collect::<Vec<_>>()
                                                    .join("\n");
                                                cx.listener(move |this, _, _, cx| {
                                                    this.fm.overlay = Some(
                                                        crate::fm_state::FmOverlay::ForwardToSessionMenu {
                                                            text: forward_text.clone(),
                                                        },
                                                    );
                                                    this.fm.menu_anchor = None;
                                                    cx.notify();
                                                })
                                            }),
                                        )
                                        .child({
                                            let fork_tab = tab_key.clone();
                                            icon_button(
                                                format!("asst-fork-{asst_mi}"),
                                                LucideIcon::ArrowUpDown,
                                                IconButtonSize::Compact,
                                                false,
                                                true,
                                                &palette,
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if this
                                                    .fm
                                                    .fork_chat_at_message(&fork_tab, asst_mi)
                                                    .is_some()
                                                {
                                                    this.nav_open_spring.snap_to(0.0);
                                                    copy_toast(this, "已从该回复分叉出新会话");
                                                } else {
                                                    copy_toast(this, "无法分叉当前回复");
                                                }
                                                cx.notify();
                                            }))
                                        })
                                        .child({
                                            let quote_src = parts
                                                .iter()
                                                .map(|(_, text)| text.as_str())
                                                .collect::<Vec<_>>()
                                                .join("\n");
                                            div()
                                                .id(SharedString::from(format!(
                                                    "asst-quote-{asst_mi}"
                                                )))
                                                .px(px(S_6))
                                                .py(px(2.0))
                                                .rounded(px(R_8))
                                                .text_size(px(FS_12))
                                                .text_color(palette.text_subtle())
                                                .cursor_pointer()
                                                .hover(|s| {
                                                    s.bg(palette.wash())
                                                        .text_color(palette.text())
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    let quoted =
                                                        crate::chat_export::format_selection_quote(
                                                            &quote_src,
                                                        );
                                                    if !quoted.is_empty() {
                                                        let next = if this
                                                            .fm
                                                            .chat_reply_input
                                                            .value
                                                            .trim()
                                                            .is_empty()
                                                        {
                                                            quoted
                                                        } else {
                                                            format!(
                                                                "{}\n\n{quoted}",
                                                                this.fm
                                                                    .chat_reply_input
                                                                    .value
                                                                    .trim_end()
                                                            )
                                                        };
                                                        this.fm.chat_reply_input.set_value(next);
                                                        this.fm.chat_reply_focused = true;
                                                        copy_toast(this, "已引用到回复框");
                                                    }
                                                    cx.notify();
                                                }))
                                                .child("引用")
                                        })
                                        .child({
                                            let export_tab = tab_key.clone();
                                            div()
                                                .id(SharedString::from(format!(
                                                    "asst-export-{asst_mi}"
                                                )))
                                                .px(px(S_6))
                                                .py(px(2.0))
                                                .rounded(px(R_8))
                                                .text_size(px(FS_12))
                                                .text_color(palette.text_subtle())
                                                .cursor_pointer()
                                                .hover(|s| {
                                                    s.bg(palette.wash())
                                                        .text_color(palette.text())
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if let Some(t) =
                                                        this.fm.chat_threads.get(&export_tab)
                                                    {
                                                        let title = this
                                                            .fm
                                                            .tabs
                                                            .iter()
                                                            .find(|tb| tb.chat_key() == export_tab)
                                                            .map(|tb| {
                                                                tb.path
                                                                    .rsplit('/')
                                                                    .next()
                                                                    .filter(|s| !s.is_empty())
                                                                    .unwrap_or("ArcPi 对话")
                                                                    .to_owned()
                                                            })
                                                            .unwrap_or_else(|| {
                                                                "ArcPi 对话".to_owned()
                                                            });
                                                        let md = crate::chat_export::export_thread_markdown(
                                                            &title,
                                                            &t.agent_label,
                                                            &t.items,
                                                        );
                                                        cx.write_to_clipboard(
                                                            ClipboardItem::new_string(md),
                                                        );
                                                        copy_toast(
                                                            this,
                                                            "已复制 Markdown 对话记录",
                                                        );
                                                    }
                                                    cx.notify();
                                                }))
                                                .child("导出")
                                        })
                                        .child(meta),
                                )
                                .into_any_element()
                        }
                    };
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .justify_center()
                        .pb(px(S_20))
                        .child(div().w_full().min_w_0().max_w(px(720.0)).child(inner))
                }))
                .when(
                    matches!(
                        live_phase,
                        LivePhase::StartingSession | LivePhase::Processing
                    ),
                    |el| {
                        let (row_id, title, detail) = match live_phase {
                            LivePhase::StartingSession => (
                                "live-row-starting",
                                "正在启动会话…",
                                if live_status_hint.is_empty() {
                                    "初始化本地进程与工具环境".to_owned()
                                } else {
                                    live_status_hint.clone()
                                },
                            ),
                            _ => (
                                "live-row-processing",
                                "正在思考…",
                                live_status_hint.clone(),
                            ),
                        };
                        let spinner_color = match live_phase {
                            LivePhase::StartingSession => palette.signal(),
                            _ => palette.text_muted(),
                        };
                        let show_detail = !detail.is_empty() && detail != title;
                        let row = div()
                            .id(row_id)
                            .w_full()
                            .min_w_0()
                            .h(px(28.0))
                            .flex()
                            .items_center()
                            .gap(px(S_8))
                            .child(animated_arc_spinner(14.0, spinner_color))
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(FS_13))
                                    .text_color(palette.text_muted())
                                    .with_animation(
                                        SharedString::from(format!("{row_id}-pulse")),
                                        Animation::new(Duration::from_millis(1400)).repeat(),
                                        |txt, t| {
                                            let w =
                                                0.5 - 0.5 * (t * std::f32::consts::TAU).cos();
                                            txt.opacity(0.62 + 0.38 * w)
                                        },
                                    )
                                    .child(title),
                            )
                            .when_some(live_elapsed_label.clone(), |r, elapsed| {
                                r.child(
                                    div()
                                        .flex_none()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .child(elapsed),
                                )
                            })
                            .when(show_detail, |r| {
                                r.child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_disabled())
                                        .truncate()
                                        .child(format!("· {detail}")),
                                )
                            });
                        el.child(
                            div().w_full().flex().justify_center().pb(px(S_16)).child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .max_w(px(720.0))
                                    .child(fade_in(row, "live-phase-fade", MENU)),
                            ),
                        )
                    },
                ),
        )
        // 顶部三段式柔化渐隐遮罩（与底部输入框上方呼应；左避开磁吸导航刻度轨，滚轮与点击完全穿透）
        .child({
            let surf = palette.surface();
            let stop_top = surf.alpha(1.0);
            let stop_1 = surf.alpha(0.72);
            let stop_2 = surf.alpha(0.28);
            let stop_0 = surf.alpha(0.0);
            div()
                .absolute()
                .left(px(34.0))
                .right_0()
                .top_0()
                .h(px(32.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .w_full()
                        .h(px(8.0))
                        .bg(linear_gradient(
                            180.0,
                            linear_color_stop(stop_top, 0.0),
                            linear_color_stop(stop_1, 1.0),
                        )),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(11.0))
                        .bg(linear_gradient(
                            180.0,
                            linear_color_stop(stop_1, 0.0),
                            linear_color_stop(stop_2, 1.0),
                        )),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(13.0))
                        .bg(linear_gradient(
                            180.0,
                            linear_color_stop(stop_2, 0.0),
                            linear_color_stop(stop_0, 1.0),
                        )),
                )
        })
        // 右上角三个拓展按钮（与新建对话页完全一致，点击从右侧弹簧滑出并缩小主内容区）
        .child(
            div()
                .absolute()
                .top(px(S_12))
                .right(px(S_16))
                .p(px(2.0))
                .rounded(px(R_8))
                .bg(palette.surface().alpha(0.88))
                .child(render_chat_corner_actions(fm, "ac", &palette, cx)),
        )
        .when(find_active, |el| {
            el.child(crate::session_find::render_session_find_bar(
                &tab_key,
                anim.find,
                &find_matches,
                &item_to_display_idx,
                &palette,
                cx,
            ))
        })
        // Codex 风格磁吸鱼眼左侧对话导航栏（悬浮展开曲线 + 实时预览卡片 + 点击精准滚动跳转）
        .child({
            let outline_items: Vec<OutlineItem> = nav_items
                .into_iter()
                .map(|c| OutlineItem {
                    label: c.label,
                    meta: c.date,
                    target_idx: item_to_display_idx.get(c.item_idx).copied().unwrap_or(0),
                })
                .collect();
            render_outline_rail(
                OutlineRailProps {
                    scope: &tab_key,
                    items: outline_items,
                    active_idx: nav_active,
                    hover_idx: nav_hover,
                    open: nav_open,
                    wave_center: nav_wave_center,
                    spread_t: nav_spread_t,
                    open_t: nav_open_t,
                    glide: outline_glide,
                    compact: rail_compact,
                    viewport_h: 720.0,
                    hit_counts: (!find_hits.is_empty()).then_some(find_hits.as_slice()),
                },
                &palette,
                cx,
            )
        })
        // 非聚焦分屏栏保留底部操作提示（输入草稿按会话线程键独立保存）
        .when(!pane_focused, |el| {
            el.child(
                div()
                    .w_full()
                    .flex_none()
                    .px(px(S_16))
                    .py(px(S_8))
                    .border_t_1()
                    .border_color(palette.line())
                    .bg(palette.surface())
                    .text_size(px(FS_12))
                    .text_color(palette.text_subtle())
                    .child("点击此栏聚焦后可输入；草稿按会话独立保存"),
            )
        })
        // 底部一体式「回复...」托盘区（顶部叠加 Codex 风格三段柔化渐隐遮罩，消除正文与输入框之间的硬切边界）
        .when(pane_focused, |el| el.child({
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
                        .max_w(px(720.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(S_8))
                        // 流式期间待发送排队列表
                        .when(!queued_prompts.is_empty(), |el| {
                            el.child(crate::prompt_queue::render_prompt_queue_bar(
                                &tab_key,
                                &queued_prompts,
                                &palette,
                                cx,
                            ))
                        })
                        // 权限审批内联卡片（C4：仅由用户显式允许或拒绝；结构化问题使用决策卡片）
                        .children(pending_approvals.into_iter().map(|req| {
                            let questions =
                                crate::decision_card::parse_decision_questions(&req.raw_details_json);
                            if !questions.is_empty() {
                                let selected_idx = anim
                                    .decision_selections
                                    .get(&req.external_request_id)
                                    .copied();
                                return crate::decision_card::render_decision_card(
                                    &tab_key,
                                    &req,
                                    &questions,
                                    selected_idx,
                                    &palette,
                                    cx,
                                );
                            }
                            let req_id_allow = req.external_request_id.clone();
                            let req_id_deny = req.external_request_id.clone();
                            let tab_allow = tab_key.clone();
                            let tab_deny = tab_key.clone();
                            div()
                                .id(SharedString::from(format!(
                                    "ac-approval-{}",
                                    req.external_request_id
                                )))
                                .w_full()
                                .p(px(S_12))
                                .rounded(px(12.0))
                                .bg(palette.card())
                                .border_1()
                                .border_color(if req.safety_warning.is_some() {
                                    palette.warning.alpha(0.55)
                                } else {
                                    palette.line_strong()
                                })
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(S_12))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(S_2))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(S_6))
                                                .child(icon(
                                                    LucideIcon::Shield,
                                                    13.0,
                                                    palette.signal(),
                                                ))
                                                .child(
                                                    div()
                                                        .text_size(px(FS_13))
                                                        .text_color(palette.text())
                                                        .truncate()
                                                        .child(format!(
                                                            "{} · {}",
                                                            req.kind_label, req.summary
                                                        )),
                                                ),
                                        )
                                        .when_some(req.safety_warning.clone(), |el, warn| {
                                            el.child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(S_6))
                                                    .text_size(px(FS_12))
                                                    .text_color(palette.warning)
                                                    .truncate()
                                                    .child(format!("风险提示：{warn}")),
                                            )
                                        })
                                        .when(!req.details.is_empty(), |el| {
                                            let req_toggle = req.external_request_id.clone();
                                            let tab_toggle = tab_key.clone();
                                            el.child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "ac-approval-details-{}",
                                                        req.external_request_id
                                                    )))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(S_6))
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.fm.toggle_pending_approval_details(
                                                            &tab_toggle,
                                                            &req_toggle,
                                                        );
                                                        cx.notify();
                                                    }))
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .mono_font()
                                                            .text_size(px(FS_12))
                                                            .text_color(palette.text_subtle())
                                                            .when(!req.expanded, |d| d.truncate())
                                                            .child(req.details),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_none()
                                                            .text_size(px(FS_12))
                                                            .text_color(palette.text_subtle())
                                                            .child(if req.expanded {
                                                                "收起"
                                                            } else {
                                                                "详情"
                                                            }),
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
                                        .child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "ac-approve-deny-{}",
                                                    req.external_request_id
                                                )))
                                                .h(px(26.0))
                                                .px(px(S_12))
                                                .rounded(px(R_8))
                                                .bg(palette.wash())
                                                .text_size(px(FS_12))
                                                .text_color(palette.text())
                                                .flex()
                                                .items_center()
                                                .cursor_pointer()
                                                .hover(|s| s.bg(palette.wash_strong()))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.respond_to_approval(
                                                        &tab_deny,
                                                        &req_id_deny,
                                                        false,
                                                        cx,
                                                    );
                                                }))
                                                .child("拒绝"),
                                        )
                                        .child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "ac-approve-allow-{}",
                                                    req.external_request_id
                                                )))
                                                .h(px(26.0))
                                                .px(px(S_12))
                                                .rounded(px(R_8))
                                                .bg(palette.signal())
                                                .text_size(px(FS_12))
                                                .text_color(palette.on_accent)
                                                .flex()
                                                .items_center()
                                                .cursor_pointer()
                                                .hover(|s| s.opacity(0.9))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.respond_to_approval(
                                                        &tab_allow,
                                                        &req_id_allow,
                                                        true,
                                                        cx,
                                                    );
                                                }))
                                                .child("允许一次"),
                                        ),
                                )
                                .into_any_element()
                        }))
                        .when(input_focused && reply_value.trim_start().starts_with('/'), |el| {
                            el.child(crate::slash_commands::render_slash_menu(
                                reply_value,
                                &palette,
                                cx,
                            ))
                        })
                        .child(
                            div()
                                .relative()
                                .w_full()
                                .rounded(px(16.0))
                                .bg(palette.segment_track())
                                .border_1()
                                .border_color(if input_focused {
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
                                        .role(gpui::Role::TextInput)
                                        .aria_label("回复输入框")
                                        .w_full()
                                        .min_h(px(42.0))
                                        .text_size(px(FS_15))
                                        .flex()
                                        .items_start()
                                        .cursor_text()
                                        .on_mouse_down(
                                            gpui::MouseButton::Left,
                                            cx.listener(
                                                move |this, ev: &gpui::MouseDownEvent, window, cx| {
                                                    this.fm.chat_reply_focused = true;
                                                    this.fm.new_chat.focused = false;
                                                    this.fm.search_focused = false;
                                                    this.fm.settings.search_focused = false;
                                                    this.fm.overlay = None;
                                                    this.text_menu = None;
                                                    let byte = this
                                                        .fm
                                                        .chat_reply_input
                                                        .byte_at_point(
                                                            window,
                                                            f32::from(ev.position.x),
                                                            f32::from(ev.position.y),
                                                        )
                                                        .unwrap_or(
                                                            this.fm.chat_reply_input.value.len(),
                                                        );
                                                    if ev.click_count >= 3 {
                                                        this.fm.chat_reply_input.select_all();
                                                    } else if ev.click_count == 2 {
                                                        this.fm
                                                            .chat_reply_input
                                                            .select_word_at_byte(byte);
                                                    } else {
                                                        this.fm.chat_reply_input.set_caret_byte(
                                                            byte,
                                                            ev.modifiers.shift,
                                                        );
                                                    }
                                                    this.fm.chat_reply_input.dragging = true;
                                                    cx.notify();
                                                },
                                            ),
                                        )
                                        .on_mouse_down(
                                            gpui::MouseButton::Right,
                                            cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                                                cx.stop_propagation();
                                                this.fm.chat_reply_focused = true;
                                                this.fm.new_chat.focused = false;
                                                this.fm.overlay = None;
                                                this.text_menu = Some((
                                                    f32::from(ev.position.x),
                                                    f32::from(ev.position.y),
                                                ));
                                                cx.notify();
                                            }),
                                        )
                                        .child(
                                            div()
                                                .relative()
                                                .w_full()
                                                .min_w_0()
                                                .child(
                                                    canvas(
                                                        move |bounds, _w, _cx| {
                                                            let l = f32::from(bounds.origin.x);
                                                            let t = f32::from(bounds.origin.y);
                                                            let w = f32::from(bounds.size.width);
                                                            let h = f32::from(bounds.size.height);
                                                            let mut info = reply_layout_paint
                                                                .get()
                                                                .unwrap_or_default();
                                                            info.left = l;
                                                            info.top = t;
                                                            info.width = w;
                                                            info.height = h;
                                                            reply_layout_paint.set(Some(info));
                                                        },
                                                        |_bounds, (), _w, _cx| {},
                                                    )
                                                    .absolute()
                                                    .top_0()
                                                    .left_0()
                                                    .size_full(),
                                                )
                                                .when(reply_value.is_empty(), |el| {
                                                    el.flex().items_center().when(input_focused, |d| {
                                                        d.child(blinking_caret(
                                                            "ac-caret-empty",
                                                            17.0,
                                                            palette.signal(),
                                                        ))
                                                    })
                                                    .child(
                                                        div()
                                                            .text_color(palette.text_subtle())
                                                            .child("回复..."),
                                                    )
                                                })
                                                .when(!reply_value.is_empty(), |el| {
                                                    el.child(render_field_text_content(
                                                        &fm.chat_reply_input,
                                                        &palette,
                                                        input_focused,
                                                        "ac-caret-text",
                                                        17.0,
                                                        15.0,
                                                        window,
                                                    ))
                                                }),
                                        ),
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
                                                                .path(agent_icon_path(
                                                                    active_agent_label,
                                                                ))
                                                                .size(px(14.0))
                                                                .flex_none()
                                                                .text_color(agent_color),
                                                        )
                                                        .child(active_model_label)
                                                        .child(icon(
                                                            LucideIcon::ChevronDown,
                                                            12.0,
                                                            palette.text_subtle(),
                                                        )),
                                                )
                                                .when(is_streaming && has_text, |el| {
                                                    el.child(
                                                        div()
                                                            .id("ac-enqueue-btn")
                                                            .h(px(28.0))
                                                            .px(px(S_12))
                                                            .rounded(px(R_FULL))
                                                            .bg(palette.wash_strong())
                                                            .text_size(px(FS_12))
                                                            .text_color(palette.text())
                                                            .flex()
                                                            .items_center()
                                                            .cursor_pointer()
                                                            .hover(|s| s.opacity(0.86))
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.submit_active_chat_reply(
                                                                        cx,
                                                                    );
                                                                },
                                                            ))
                                                            .child("排队"),
                                                    )
                                                })
                                                .child({
                                                    let stop_tab = tab_key.clone();
                                                    div()
                                                        .id("ac-send-btn")
                                                        .size(px(30.0))
                                                        .rounded(px(R_FULL))
                                                        .bg(if is_streaming {
                                                            palette.text()
                                                        } else if send_lit {
                                                            palette.signal()
                                                        } else {
                                                            palette.wash_strong()
                                                        })
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .when(is_streaming || send_lit, |el| {
                                                            el.cursor_pointer()
                                                                .hover(|s| s.opacity(0.86))
                                                        })
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                if is_streaming {
                                                                    this.interrupt_active_chat(
                                                                        &stop_tab, cx,
                                                                    );
                                                                } else {
                                                                    this.submit_active_chat_reply(
                                                                        cx,
                                                                    );
                                                                }
                                                            },
                                                        ))
                                                        .child(if is_streaming {
                                                            div()
                                                                .size(px(10.0))
                                                                .rounded(px(2.5))
                                                                .bg(palette.surface())
                                                                .into_any_element()
                                                        } else {
                                                            icon(
                                                                LucideIcon::ArrowUp,
                                                                15.0,
                                                                if send_lit {
                                                                    palette.on_accent
                                                                } else {
                                                                    palette.text_disabled()
                                                                },
                                                            )
                                                            .into_any_element()
                                                        })
                                                }),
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
                                                .child(arcpi_kit::components::os_icon(
                                                    host_brand,
                                                    13.0,
                                                    host_brand.brand_color(&palette),
                                                ))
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
                                // 右侧：仅在有真实采样/窗口数据时显示速度与上下文（对齐 Kettu 口径，不显示假 0）
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_8))
                                        .when(show_speed_btn, |el| {
                                            el.child(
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
                                        })
                                        .when(show_context_btn, |el| {
                                            el.child({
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
                                        })
                                        }),
                                ),
                        ),
                        )
                        // 悬浮回底按钮：距底部 <= 16px 或内容未超一屏时隐藏（复刻 Kettu `MessageScrollerButton`），弹窗打开时亦隐藏
                        .when(
                            should_show_scroll_bottom(
                                f32::from(chat_scroll.offset().y),
                                f32::from(chat_scroll.max_offset().y),
                            ) && !matches!(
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
                                            this.request_scroll_to_bottom();
                                            let max_y =
                                                f32::from(this.chat_scroll.max_offset().y).max(0.0);
                                            if max_y > 0.0 {
                                                let cur_y = f32::from(this.chat_scroll.offset().y)
                                                    .clamp(-max_y, 0.0);
                                                if !this.chat_scroll_spring.is_animating() {
                                                    this.chat_scroll_spring.snap_to(cur_y);
                                                }
                                                this.chat_scroll_spring.set_target(-max_y);
                                            } else {
                                                this.chat_scroll
                                                    .scroll_to_item(last_rendered_idx);
                                            }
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
        }))
}

/// 内容超出视口且距底部超过 16px 时显示回底箭头（复刻 Kettu `MessageScrollerButton` 可见性条件）。
pub(crate) fn should_show_scroll_bottom(offset_y: f32, max_offset_y: f32) -> bool {
    let max_y = max_offset_y.max(0.0);
    max_y > 1.0 && (max_y + offset_y) > 16.0
}

fn truncate_parts_for_display(parts: &[(bool, String)], max_chars: usize) -> Vec<(bool, String)> {
    let mut remaining = max_chars;
    let mut out = Vec::new();
    for (is_code, text) in parts {
        if remaining == 0 {
            break;
        }
        let count = text.chars().count();
        if count <= remaining {
            out.push((*is_code, text.clone()));
            remaining -= count;
        } else {
            let clipped: String = text.chars().take(remaining).collect();
            out.push((*is_code, format!("{clipped}\n…")));
            remaining = 0;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_bottom_button_hides_at_bottom_and_short_threads() {
        assert!(!should_show_scroll_bottom(0.0, 0.0));
        assert!(!should_show_scroll_bottom(-500.0, 500.0));
        assert!(!should_show_scroll_bottom(-488.0, 500.0));
        assert!(should_show_scroll_bottom(-450.0, 500.0));
        assert!(should_show_scroll_bottom(0.0, 200.0));
    }

    #[test]
    fn long_message_truncation_keeps_char_boundaries_and_marks_ellipsis() {
        let parts = vec![
            (false, "中文内容".repeat(5)),
            (true, "fn main() { println!(\"hi\"); }".to_owned()),
        ];
        let clipped = truncate_parts_for_display(&parts, 12);
        let joined: String = clipped.iter().map(|(_, t)| t.as_str()).collect();
        assert!(joined.chars().count() <= 15);
        assert!(joined.ends_with('…'));
        assert!(clipped.iter().all(|(_, text)| text.is_char_boundary(0)));
    }
}
