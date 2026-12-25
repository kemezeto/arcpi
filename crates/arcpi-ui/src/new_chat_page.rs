use gpui::{canvas, div, prelude::*, px, rgb, svg, Context, SharedString, Window};

use crate::components::{blinking_caret, icon, icon_button, IconButtonSize};
use crate::fm_state::{ComposerProbes, FmOverlay, FmState, HostKind, ToastNotice};
use crate::fm_views::render_folder_icon;
use crate::icons::{agent_icon_path, LucideIcon};
use crate::input::render_field_text_content;
use crate::right_panel::render_chat_corner_actions;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, FS_12, FS_13, FS_14, FW_STRONG, R_8, R_FULL, R_PAPER, S_12, S_16, S_20, S_24, S_4,
    S_6, S_8,
};

/// 新建对话页（精简居中任务卡片；按需去掉「对话/工作流」与「接着上次继续」，外围保留极细 1px 边框）。
pub fn render_new_chat_page(
    fm: &FmState,
    probes: ComposerProbes,
    window: &Window,
    palette: FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> impl IntoElement {
    let draft = &fm.new_chat;
    let has_project = draft.project_id.is_some();
    let has_text = !draft.input.value.trim().is_empty();
    let has_attachments = !fm.composer_attachments.is_empty();
    let input_focused = has_project && draft.focused;
    let send_lit = has_project && (has_text || has_attachments);
    fm.new_chat.input.prepare_layout(14.0);
    let input_layout_paint = fm.new_chat.input.layout_cell();

    let lower_agent = draft.agent.to_lowercase();
    let agent_color = if lower_agent.contains("claude") {
        rgb(0xd97757)
    } else if lower_agent.contains("pi") {
        rgb(0xa78bfa)
    } else {
        palette.text_muted()
    };

    let selected_project = draft.project_id.and_then(|pid| fm.host_project_by_id(pid));
    let project_label = selected_project
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "选择项目".to_owned());
    let selected_project_path = selected_project.map(|p| p.path.as_str());
    let profile_label = draft
        .profile_id
        .as_ref()
        .and_then(|id| fm.profiles.iter().find(|p| &p.id == id))
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "自动模板".to_owned());

    let host_label =
        crate::composer_tray::format_host_tray_label(draft.host, selected_project_path);
    let host_brand = match draft.host {
        HostKind::ThisPc => arcpi_kit::OsBrandIcon::Windows,
        HostKind::Wsl => arcpi_kit::OsBrandIcon::Linux,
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
        // 右上角三个拓展按钮（网格预留 / 项目文件目录 / 侧边面板启动器）
        .child(
            div()
                .w_full()
                .px(px(S_16))
                .pt(px(S_12))
                .flex()
                .flex_none()
                .items_center()
                .justify_end()
                .child(render_chat_corner_actions(fm, "nc", &palette, cx)),
        )
        // 中央垂直居中：问候语 + 任务输入卡 + 精简元信息栏（仅左侧主机与项目）
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .px(px(S_24))
                .pb(px(76.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w_full()
                        .max_w(px(680.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(S_20))
                        .child(
                            div()
                                .text_size(px(28.0))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child("早上好"),
                        )
                        .when(input_focused, |el| {
                            el.child(crate::slash_commands::render_slash_menu(
                                crate::slash_commands::SlashMenuTarget::NewChat,
                                &draft.input.value,
                                draft.input.selection_bytes().end,
                                &[],
                                fm.slash_menu_selected,
                                fm.slash_menu_dismissed_start,
                                &palette,
                                cx,
                            ))
                        })
                        .child(
                            // 外层一体式托盘：上方纯白/亮面输入卡 + 下方微 tinted 底座（含「本机 / 项目」），对齐参考图
                            div()
                                .relative()
                                .w_full()
                                .rounded(px(16.0))
                                .bg(palette.segment_track())
                                .border_1()
                                .border_color(if draft.focused {
                                    palette.line_strong()
                                } else {
                                    palette.line()
                                })
                                .overflow_hidden()
                                .flex()
                                .flex_col()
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
                                // 内层任务输入主卡片（圆角下沿嵌入托盘底座）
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
                                        .pt(px(14.0))
                                        .pb(px(S_12))
                                        .flex()
                                        .flex_col()
                                        .gap(px(S_16))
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
                                        .when(!fm.composer_attachments.is_empty(), |el| {
                                            el.child(
                                                div()
                                                    .w_full()
                                                    .flex()
                                                    .flex_wrap()
                                                    .gap(px(S_6))
                                                    .children(fm.composer_attachments.iter().map(|att| {
                                                        let att_id = att.id;
                                                        let att_icon = if att.is_image {
                                                            LucideIcon::Palette
                                                        } else {
                                                            LucideIcon::FileText
                                                        };
                                                        div()
                                                            .h(px(24.0))
                                                            .px(px(S_8))
                                                            .rounded(px(R_8))
                                                            .bg(palette.wash())
                                                            .border_1()
                                                            .border_color(palette.line())
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(S_4))
                                                            .text_size(px(FS_12))
                                                            .text_color(palette.text())
                                                            .child(icon(att_icon, 12.0, palette.text_muted()))
                                                            .child(att.label.clone())
                                                            .child(
                                                                div()
                                                                    .id(SharedString::from(format!(
                                                                        "nc-att-rm-{att_id}"
                                                                    )))
                                                                    .cursor_pointer()
                                                                    .text_color(palette.text_subtle())
                                                                    .hover(|s| s.text_color(palette.danger))
                                                                    .on_click(cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            this.fm
                                                                                .composer_attachments
                                                                                .retain(|a| a.id != att_id);
                                                                            cx.notify();
                                                                        },
                                                                    ))
                                                                    .child(icon(
                                                                        LucideIcon::X,
                                                                        11.0,
                                                                        palette.text_subtle(),
                                                                    )),
                                                            )
                                                    })),
                                            )
                                        })
                                        .child(
                                            div()
                                                .id("nc-prompt-input")
                                                .role(gpui::Role::TextInput)
                                                .aria_label("任务描述输入框")
                                                .w_full()
                                                .min_h(px(58.0))
                                                .text_size(px(FS_14))
                                                .flex()
                                                .items_start()
                                                .when(has_project, |el| el.cursor_text())
                                                .when(!has_project, |el| el.cursor_pointer())
                                                .on_mouse_down(
                                                    gpui::MouseButton::Left,
                                                    cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                                                        cx.stop_propagation();
                                                        this.fm.search_focused = false;
                                                        this.fm.settings.search_focused = false;
                                                        if this.fm.new_chat.project_id.is_none() {
                                                            let pos = ev.position;
                                                            this.fm.menu_anchor = Some((
                                                                f32::from(pos.x),
                                                                f32::from(pos.y),
                                                            ));
                                                            this.fm.new_chat.focused = false;
                                                            this.fm.new_chat.project_search.clear();
                                                            this.fm.new_chat.project_search_focused = true;
                                                            this.fm.overlay =
                                                                Some(FmOverlay::NewChatProjectMenu);
                                                            this.fm.toast = Some(ToastNotice {
                                                                message: "请先选择项目后再输入"
                                                                    .to_owned(),
                                                                can_undo: false,
                                                            });
                                                            cx.notify();
                                                            return;
                                                        }
                                                        this.fm.new_chat.focused = true;
                                                        this.fm.overlay = None;
                                                        this.text_menu = None;
                                                        let byte = this
                                                            .fm
                                                            .new_chat
                                                            .input
                                                            .byte_at_point(
                                                                window,
                                                                f32::from(ev.position.x),
                                                                f32::from(ev.position.y),
                                                            )
                                                            .unwrap_or(this.fm.new_chat.input.value.len());
                                                        if ev.click_count >= 3 {
                                                            this.fm.new_chat.input.select_all();
                                                        } else if ev.click_count == 2 {
                                                            this.fm
                                                                .new_chat
                                                                .input
                                                                .select_word_at_byte(byte);
                                                        } else {
                                                            this.fm.new_chat.input.set_caret_byte(
                                                                byte,
                                                                ev.modifiers.shift,
                                                            );
                                                        }
                                                        this.fm.new_chat.input.dragging = true;
                                                        cx.notify();
                                                    }),
                                                )
                                                .on_mouse_down(
                                                    gpui::MouseButton::Right,
                                                    cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                                                        if this.fm.new_chat.project_id.is_none() {
                                                            return;
                                                        }
                                                        cx.stop_propagation();
                                                        this.fm.search_focused = false;
                                                        this.fm.settings.search_focused = false;
                                                        this.fm.new_chat.focused = true;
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
                                                                    let mut info = input_layout_paint
                                                                        .get()
                                                                        .unwrap_or_default();
                                                                    info.left = l;
                                                                    info.top = t;
                                                                    info.width = w;
                                                                    info.height = h;
                                                                    input_layout_paint.set(Some(info));
                                                                },
                                                                |_bounds, (), _w, _cx| {},
                                                            )
                                                            .absolute()
                                                            .top_0()
                                                            .left_0()
                                                            .size_full(),
                                                        )
                                                        .when(draft.input.value.is_empty(), |el| {
                                                            el.flex().items_center().when(input_focused, |d| {
                                                                d.child(blinking_caret(
                                                                    "nc-caret-empty",
                                                                    16.0,
                                                                    palette.signal(),
                                                                ))
                                                            })
                                                            .child(
                                                                div()
                                                                    .text_color(
                                                                        palette.text_subtle(),
                                                                    )
                                                                    .child(if has_project {
                                                                        "描述一个任务..."
                                                                    } else {
                                                                        "请先选择项目后再输入..."
                                                                    }),
                                                            )
                                                        })
                                                        .when(!draft.input.value.is_empty(), |el| {
                                                            el.child(render_field_text_content(
                                                                &draft.input,
                                                                &palette,
                                                                input_focused,
                                                                "nc-caret-text",
                                                                16.0,
                                                                14.0,
                                                                window,
                                                            ))
                                                        }),
                                                ),
                                        )
                                        // 卡片底部操作栏：左（+ / 审批模式）· 右（Agent 模型 / 发送按钮）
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
                                                            let inner_bar_top =
                                                                probes.inner_bar_top.clone();
                                                            move |bounds, _w, _cx| {
                                                                inner_bar_top.set(Some(f32::from(
                                                                    bounds.origin.y,
                                                                )));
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
                                                                "nc-attach-btn",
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
                                                                |this,
                                                                 ev: &gpui::ClickEvent,
                                                                 _,
                                                                 cx| {
                                                                    cx.stop_propagation();
                                                                    let pos = ev.position();
                                                                    this.fm.menu_anchor = Some((
                                                                        f32::from(pos.x),
                                                                        f32::from(pos.y),
                                                                    ));
                                                                    this.fm.overlay = match this.fm.overlay {
                                                                        Some(FmOverlay::NewChatAttachMenu) => None,
                                                                        _ => Some(FmOverlay::NewChatAttachMenu),
                                                                    };
                                                                    cx.notify();
                                                                },
                                                            )),
                                                        )
                                                        .child(
                                                            div()
                                                                .id("nc-approval-btn")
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
                                                                    |this,
                                                                     ev: &gpui::ClickEvent,
                                                                     _,
                                                                     cx| {
                                                                        cx.stop_propagation();
                                                                        let pos = ev.position();
                                                                        this.fm.menu_anchor = Some((
                                                                            f32::from(pos.x),
                                                                            f32::from(pos.y),
                                                                        ));
                                                                        this.fm.overlay = match this.fm.overlay {
                                                                            Some(FmOverlay::NewChatApprovalMenu) => None,
                                                                            _ => Some(FmOverlay::NewChatApprovalMenu),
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
                                                        )
                                                        .child(
                                                            div()
                                                                .id("nc-profile-btn")
                                                                .h(px(26.0))
                                                                .px(px(S_8))
                                                                .rounded(px(R_8))
                                                                .flex()
                                                                .items_center()
                                                                .gap(px(S_6))
                                                                .text_size(px(FS_12))
                                                                .text_color(if draft.profile_id.is_some() {
                                                                    palette.text()
                                                                } else {
                                                                    palette.text_muted()
                                                                })
                                                                .cursor_pointer()
                                                                .hover(|s| {
                                                                    s.bg(palette.wash())
                                                                        .text_color(palette.text())
                                                                })
                                                                .on_click(cx.listener(
                                                                    |this,
                                                                     ev: &gpui::ClickEvent,
                                                                     _,
                                                                     cx| {
                                                                        cx.stop_propagation();
                                                                        let pos = ev.position();
                                                                        this.fm.menu_anchor = Some((
                                                                            f32::from(pos.x),
                                                                            f32::from(pos.y),
                                                                        ));
                                                                        this.fm.overlay = match this.fm.overlay {
                                                                            Some(FmOverlay::NewChatProfileMenu) => None,
                                                                            _ => Some(FmOverlay::NewChatProfileMenu),
                                                                        };
                                                                        cx.notify();
                                                                    },
                                                                ))
                                                                .child(icon(
                                                                    LucideIcon::Cpu,
                                                                    13.0,
                                                                    palette.text_subtle(),
                                                                ))
                                                                .child(profile_label.clone()),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(S_8))
                                                        .child(
                                                            div()
                                                                .id("nc-model-btn")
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
                                                                .text_size(px(FS_13))
                                                                .text_color(palette.text())
                                                                .cursor_pointer()
                                                                .hover(|s| s.bg(palette.wash()))
                                                                .on_click(cx.listener(
                                                                    |this,
                                                                     ev: &gpui::ClickEvent,
                                                                     _,
                                                                     cx| {
                                                                        cx.stop_propagation();
                                                                        let pos = ev.position();
                                                                        this.fm.menu_anchor = Some((
                                                                            f32::from(pos.x),
                                                                            f32::from(pos.y),
                                                                        ));
                                                                        this.fm.overlay = match this.fm.overlay {
                                                                            Some(FmOverlay::NewChatModelMenu) => None,
                                                                            _ => Some(FmOverlay::NewChatModelMenu),
                                                                        };
                                                                        this.fm.model_menu_highlight = None;
                                                                        this.fm.model_menu_query.clear();
                                                                        cx.notify();
                                                                    },
                                                                ))
                                                                .child(
                                                                    svg()
                                                                        .path(agent_icon_path(
                                                                            &draft.agent,
                                                                        ))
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
                                                                .id("nc-send-btn")
                                                                .size(px(28.0))
                                                                .rounded(px(R_FULL))
                                                                .bg(if send_lit {
                                                                    palette.signal()
                                                                } else {
                                                                    palette.wash_strong()
                                                                })
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .when(send_lit, |el| {
                                                                    el.cursor_pointer()
                                                                        .hover(|s| s.opacity(0.9))
                                                                })
                                                                .on_click(cx.listener(
                                                                    |this, _, _, cx| {
                                                                        this.submit_new_chat_and_dispatch(cx);
                                                                    },
                                                                ))
                                                                .child(icon(
                                                                    LucideIcon::ArrowUp,
                                                                    14.0,
                                                                    if send_lit {
                                                                        palette.on_accent
                                                                    } else {
                                                                        palette.text_disabled()
                                                                    },
                                                                )),
                                                        ),
                                                ),
                                        ),
                                )
                                // 托盘底座元信息行（内嵌于一体式浅底托盘中，仅保留主机与项目）
                                .child(
                                    div()
                                        .w_full()
                                        .px(px(S_12))
                                        .py(px(6.0))
                                        .flex()
                                        .items_center()
                                        .gap(px(S_12))
                                        .child(
                                            div()
                                                .id("nc-host-btn")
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
                                                .child(arcpi_kit::components::os_icon(
                                                    host_brand, 12.0,
                                                ))
                                                .child(host_label),
                                        )
                                        .child(
                                            div()
                                                .id("nc-project-btn")
                                                .h(px(24.0))
                                                .px(px(S_6))
                                                .rounded(px(R_8))
                                                .bg(if has_project {
                                                    palette.clear().into()
                                                } else {
                                                    palette.wash_strong()
                                                })
                                                .flex()
                                                .items_center()
                                                .gap(px(S_6))
                                                .text_size(px(FS_12))
                                                .text_color(if has_project {
                                                    palette.text_muted()
                                                } else {
                                                    palette.text()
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
                                                            Some(FmOverlay::NewChatProjectMenu) => {
                                                                this.fm.new_chat.project_search_focused = false;
                                                                None
                                                            }
                                                            _ => {
                                                                this.fm.new_chat.project_search.clear();
                                                                this.fm.new_chat.project_search_focused = true;
                                                                this.fm.new_chat.focused = false;
                                                                Some(FmOverlay::NewChatProjectMenu)
                                                            }
                                                        };
                                                        cx.notify();
                                                    },
                                                ))
                                                .child(render_folder_icon(
                                                    &palette,
                                                    13.0,
                                                    !has_project,
                                                ))
                                                .child(project_label),
                                        ),
                                ),
                        )
                        .when(fm.should_show_new_chat_install_guide(), |el| {
                            el.child(crate::agent_install_ui::render_new_chat_install_guide_card(
                                fm, &palette, cx,
                            ))
                        }),
                ),
        )
}
