use gpui::{canvas, div, prelude::*, px, rgb, svg, AnyElement, Context, SharedString, Window};

use crate::components::blinking_caret;
use crate::components::{check_mark, icon, keycap, menu_row, menu_surface, switch};
use crate::fm_state::{
    ApprovalMode, EffortLevel, FmState, HostKind, SettingsCategory, ToastNotice, AGENT_TABS,
    MODEL_PRESETS,
};
use crate::fm_views::render_folder_icon;
use crate::icons::{agent_icon_path, LucideIcon};
use crate::input::render_field_text_content;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, UiFont as _, FS_11, FS_12, FS_13, FW_STRONG, R_12, R_8, R_FULL, SEGMENT_RADIUS,
    S_12, S_2, S_4, S_6, S_8,
};

fn agent_brand_color(agent: &str, palette: &FmPalette) -> gpui::Rgba {
    let lower = agent.to_lowercase();
    if lower.contains("claude") {
        rgb(0xd97757)
    } else if lower.contains("pi") {
        rgb(0xa78bfa)
    } else if lower.contains("codex") {
        rgb(0x60a5fa)
    } else {
        palette.text_muted()
    }
}

fn rating_meter(
    level: u8,
    active: bool,
    accent: gpui::Rgba,
    palette: &FmPalette,
) -> impl IntoElement {
    let fill = if active { accent } else { palette.text_muted() };
    let track = palette.line_strong();
    div()
        .w(px(42.0))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(2.5))
        .children((0..5u8).map(|i| {
            div()
                .w(px(6.0))
                .h(px(4.0))
                .rounded(px(2.0))
                .bg(if i < level { fill } else { track })
        }))
}

fn close_overlay(this: &mut ArcPiShell) {
    this.fm.overlay = None;
    this.fm.menu_anchor = None;
    this.fm.new_chat.project_search_focused = false;
}

/// 图 1：左下角「+」按钮附加菜单弹窗。
pub(crate) fn render_attach_menu(palette: &FmPalette, cx: &mut Context<ArcPiShell>) -> AnyElement {
    let row = |id: &'static str,
               glyph: LucideIcon,
               label: &'static str,
               hint: Option<&'static str>,
               disabled: bool,
               on_pick: Box<dyn Fn(&mut ArcPiShell) + 'static>| {
        div()
            .id(id)
            .h(px(32.0))
            .px(px(S_8))
            .rounded(px(R_8))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(S_12))
            .text_size(px(FS_13))
            .text_color(if disabled {
                palette.text_disabled()
            } else {
                palette.text()
            })
            .when(!disabled, |el| {
                el.cursor_pointer()
                    .hover(|s| s.bg(palette.wash()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        on_pick(this);
                        close_overlay(this);
                        cx.notify();
                    }))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(S_8))
                    .child(icon(
                        glyph,
                        15.0,
                        if disabled {
                            palette.text_disabled()
                        } else {
                            palette.text_muted()
                        },
                    ))
                    .child(label),
            )
            .when_some(hint, |el, h| {
                el.child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child(h),
                )
            })
    };

    menu_surface(356.0, palette)
        .child(row(
            "nc-att-file",
            LucideIcon::FileText,
            "添加文件或照片...",
            Some("Ctrl+U"),
            false,
            Box::new(|this| {
                this.fm.toast = Some(ToastNotice {
                    message: "文件/照片选择暂未接入".to_owned(),
                    can_undo: false,
                });
            }),
        ))
        .child(row(
            "nc-att-folder",
            LucideIcon::FolderPlus,
            "添加文件夹...",
            None,
            false,
            Box::new(|this| {
                this.fm.toast = Some(ToastNotice {
                    message: "目录上下文暂未接入".to_owned(),
                    can_undo: false,
                });
            }),
        ))
        .child(row(
            "nc-att-artifact",
            LucideIcon::Star,
            "添加产物...",
            None,
            false,
            Box::new(|this| {
                this.fm.toast = Some(ToastNotice {
                    message: "产物引用暂未接入".to_owned(),
                    can_undo: false,
                });
            }),
        ))
        .child(
            div()
                .h(px(32.0))
                .px(px(S_8))
                .rounded(px(R_8))
                .flex()
                .items_center()
                .gap(px(S_8))
                .text_size(px(FS_13))
                .text_color(palette.text_disabled())
                .child(icon(LucideIcon::Globe, 15.0, palette.text_disabled()))
                .child("截取浏览器画面")
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_disabled())
                        .child("未打开网页"),
                ),
        )
        .child(div().h(px(1.0)).mx(px(S_6)).my(px(S_4)).bg(palette.line()))
        .child(row(
            "nc-att-mention",
            LucideIcon::Info,
            "提及文件",
            Some("@"),
            false,
            Box::new(|this| {
                if this.fm.active_tab().agent.is_some() {
                    this.fm.chat_reply_input.append_text("@");
                    this.fm.chat_reply_focused = true;
                } else {
                    this.fm.new_chat.input.append_text("@");
                    this.fm.new_chat.focused = true;
                }
            }),
        ))
        .child(row(
            "nc-att-command",
            LucideIcon::Terminal,
            "命令",
            Some("/"),
            false,
            Box::new(|this| {
                if this.fm.active_tab().agent.is_some() {
                    this.fm.chat_reply_input.append_text("/");
                    this.fm.chat_reply_focused = true;
                } else {
                    this.fm.new_chat.input.append_text("/");
                    this.fm.new_chat.focused = true;
                }
            }),
        ))
        .into_any_element()
}

/// 图 2：权限模式选择弹窗（默认「编辑前询问」符合 P8；「完全访问」仅作非默认危险项展示）。
pub(crate) fn render_approval_menu(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let current = fm.new_chat.approval;
    let agent_name = fm.new_chat.agent.clone();

    let render_item = |mode: ApprovalMode, cx: &mut Context<ArcPiShell>| {
        let selected = current == mode;
        let danger = mode.is_dangerous();
        let glyph = match mode {
            ApprovalMode::AskBeforeEdit => LucideIcon::Shield,
            ApprovalMode::AcceptEdits => LucideIcon::Pencil,
            ApprovalMode::PlanOnly => LucideIcon::FileText,
            ApprovalMode::Auto => LucideIcon::SquareCheck,
            ApprovalMode::FullAccess => LucideIcon::Shield,
        };
        let title_color = if danger {
            palette.danger
        } else {
            palette.text()
        };
        let icon_color = if danger {
            palette.danger
        } else {
            palette.text_muted()
        };
        div()
            .id(SharedString::from(format!("nc-appr-opt-{}", mode.label())))
            .w_full()
            .px(px(S_8))
            .py(px(S_8))
            .rounded(px(R_8))
            .bg(if selected {
                palette.wash_strong()
            } else {
                palette.clear().into()
            })
            .flex()
            .items_start()
            .justify_between()
            .gap(px(S_12))
            .cursor_pointer()
            .when(!selected, |el| el.hover(|s| s.bg(palette.wash())))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.fm.new_chat.approval = mode;
                close_overlay(this);
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_start()
                    .gap(px(S_8))
                    .child(div().pt(px(2.0)).child(icon(glyph, 15.0, icon_color)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(S_2))
                            .child(
                                div()
                                    .text_size(px(FS_13))
                                    .font_weight(FW_STRONG)
                                    .text_color(title_color)
                                    .child(mode.label()),
                            )
                            .child(
                                div()
                                    .text_size(px(FS_12))
                                    .text_color(palette.text_subtle())
                                    .child(mode.description(&agent_name)),
                            ),
                    ),
            )
            .child(
                div()
                    .pt(px(2.0))
                    .text_size(px(FS_12))
                    .text_color(if selected {
                        palette.text()
                    } else {
                        palette.text_subtle()
                    })
                    .child(if selected {
                        "✓".to_owned()
                    } else {
                        mode.shortcut_num().unwrap_or("").to_owned()
                    }),
            )
    };

    menu_surface(356.0, palette)
        .child(
            div()
                .px(px(S_8))
                .pt(px(S_4))
                .pb(px(S_6))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(FS_12))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text_subtle())
                        .child("权限模式"),
                )
                .child(
                    div()
                        .text_size(px(FS_11))
                        .text_color(palette.text_subtle())
                        .child("Shift Tab 切换模式"),
                ),
        )
        .children(
            [
                ApprovalMode::AskBeforeEdit,
                ApprovalMode::AcceptEdits,
                ApprovalMode::PlanOnly,
                ApprovalMode::Auto,
            ]
            .into_iter()
            .map(|m| render_item(m, cx)),
        )
        .child(div().h(px(1.0)).mx(px(S_6)).my(px(S_4)).bg(palette.line()))
        .child(render_item(ApprovalMode::FullAccess, cx))
        .into_any_element()
}

/// Agent 模板选择弹窗：列出当前 Agent 类型已配置的 Profile 与“自动”选项。
pub(crate) fn render_profile_menu(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    use arcpi_contract::AgentKind;
    let active_agent = fm.new_chat.agent.clone();
    let lower = active_agent.to_ascii_lowercase();
    let kind = if lower.contains("codex") {
        AgentKind::Codex
    } else if lower.contains("pi") {
        AgentKind::Pi
    } else {
        AgentKind::Claude
    };
    let profiles: Vec<_> = fm
        .profiles
        .iter()
        .filter(|profile| profile.kind == kind)
        .cloned()
        .collect();
    let selected_id = fm.new_chat.profile_id.clone();

    let mut menu = menu_surface(316.0, palette)
        .child(
            div()
                .px(px(S_8))
                .py(px(S_4))
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child("Agent 模板"),
        )
        .child(
            menu_row(
                "nc-profile-auto",
                "自动（按 Agent 类型选择）",
                Some(LucideIcon::Cpu),
                selected_id.is_none(),
                None,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.fm.new_chat.profile_id = None;
                this.fm.overlay = None;
                this.fm.menu_anchor = None;
                cx.notify();
            })),
        );
    for profile in profiles {
        let id = profile.id.clone();
        let is_selected = selected_id.as_ref() == Some(&id);
        let default_model = profile.default_model.clone();
        let hint = profile
            .default_model
            .clone()
            .unwrap_or_else(|| profile.executable.clone());
        let row = menu_row(
            format!("nc-profile-{}", profile.name),
            format!("{} · {}", profile.name, profile.permission_mode.as_str()),
            Some(LucideIcon::Bot),
            is_selected,
            None,
            palette,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            this.fm.new_chat.profile_id = Some(id.clone());
            if !this.fm.new_chat.model_explicit {
                if let Some(model) = default_model.clone() {
                    this.fm.new_chat.model_name = model;
                } else if let Some(first) = MODEL_PRESETS
                    .iter()
                    .find(|preset| preset.agent == this.fm.new_chat.agent)
                {
                    this.fm.new_chat.model_name = first.model_name.to_owned();
                }
            }
            this.fm.overlay = None;
            this.fm.menu_anchor = None;
            cx.notify();
        }));
        menu = menu.child(row).child(
            div()
                .px(px(S_8))
                .pb(px(S_4))
                .text_size(px(FS_11))
                .text_color(palette.text_subtle())
                .truncate()
                .child(hint),
        );
    }
    menu.into_any_element()
}

/// 图 3：右下角双栏 Agent 与模型切换弹窗（左侧 Agent 图标轨 + 右侧模型评分 / Effort / Fast / Ultracode）。
pub(crate) fn render_model_menu(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let in_active_chat = fm.active_tab().kind == crate::fm_state::TabKind::Workspace
        && fm.active_tab().agent.is_some();
    let active_tab_key = fm.active_tab().chat_key().to_owned();
    let (active_agent, active_model) = if in_active_chat {
        let thread = fm.ensure_chat_thread(&active_tab_key);
        let agent_key = match thread.agent_label.to_ascii_lowercase().as_str() {
            s if s.contains("codex") => "Codex".to_owned(),
            s if s.contains("pi") => "Pi".to_owned(),
            _ => "Claude".to_owned(),
        };
        let model = thread
            .telemetry
            .live_model
            .clone()
            .or(thread.launch_model)
            .unwrap_or_else(|| fm.new_chat.model_name.clone());
        (agent_key, model)
    } else {
        (fm.new_chat.agent.clone(), fm.new_chat.model_name.clone())
    };
    let active_effort = fm.new_chat.effort;
    let active_agent_title = AGENT_TABS
        .iter()
        .find(|(k, _)| *k == active_agent)
        .map(|(_, t)| *t)
        .unwrap_or("Claude Code");
    let active_accent = agent_brand_color(&active_agent, palette);

    let models: Vec<_> = MODEL_PRESETS
        .iter()
        .copied()
        .filter(|m| m.agent == active_agent)
        .collect();

    div()
        .w(px(452.0))
        .rounded(px(R_12))
        .bg(palette.overlay())
        .border_1()
        .border_color(palette.line())
        .shadow(palette.elev_menu())
        .flex()
        // 左侧 Agent 图标轨
        .child(
            div()
                .w(px(50.0))
                .flex_none()
                .py(px(S_8))
                .border_r_1()
                .border_color(palette.line())
                .flex()
                .flex_col()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(S_6))
                        .children(AGENT_TABS.into_iter().map(|(agent_key, _)| {
                            let is_active = active_agent == agent_key;
                            let color = agent_brand_color(agent_key, palette);
                            div()
                                .relative()
                                .w_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(is_active, |el| {
                                    el.child(
                                        div()
                                            .absolute()
                                            .left_0()
                                            .w(px(2.5))
                                            .h(px(18.0))
                                            .rounded_r(px(R_FULL))
                                            .bg(color),
                                    )
                                })
                                .child(
                                    div()
                                        .id(SharedString::from(format!("nc-agent-tab-{agent_key}")))
                                        .size(px(34.0))
                                        .rounded(px(R_8))
                                        .bg(if is_active {
                                            palette.wash_strong()
                                        } else {
                                            palette.clear().into()
                                        })
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .when(!is_active, |el| el.hover(|s| s.bg(palette.wash())))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.fm.new_chat.agent = agent_key.to_owned();
                                            this.fm.new_chat.model_explicit = false;
                                            this.fm.new_chat.profile_id = None;
                                            if let Some(first) =
                                                MODEL_PRESETS.iter().find(|p| p.agent == agent_key)
                                            {
                                                this.fm.new_chat.model_name =
                                                    first.model_name.to_owned();
                                            }
                                            cx.notify();
                                        }))
                                        .child(
                                            svg()
                                                .path(agent_icon_path(agent_key))
                                                .size(px(16.0))
                                                .text_color(color),
                                        ),
                                )
                        })),
                )
                .child(
                    div()
                        .id("nc-agent-settings")
                        .size(px(32.0))
                        .rounded(px(R_8))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(palette.wash()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            close_overlay(this);
                            this.fm.settings.active = SettingsCategory::Agents;
                            this.fm.open_settings_page();
                            cx.notify();
                        }))
                        .child(icon(LucideIcon::Settings, 15.0, palette.text_subtle())),
                ),
        )
        // 右侧主面板
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                // 表头：Agent 名 + 速度 / 质量 / 成本（与下方评分条严格 14px 右边距对齐）
                .child(
                    div()
                        .px(px(14.0))
                        .pt(px(10.0))
                        .pb(px(S_6))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(FS_13))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child(active_agent_title),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(S_8))
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .child(div().w(px(42.0)).flex().justify_center().child("速度"))
                                .child(div().w(px(42.0)).flex().justify_center().child("质量"))
                                .child(div().w(px(42.0)).flex().justify_center().child("成本")),
                        ),
                )
                // 模型列表（固定最小高度防止切换 Agent 时弹窗垂直跳动）
                .child(
                    div()
                        .px(px(S_6))
                        .pb(px(S_8))
                        .min_h(px(164.0))
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .children(models.into_iter().map(|preset| {
                            let selected = preset.model_name == active_model;
                            div()
                                .id(SharedString::from(format!(
                                    "nc-model-opt-{}",
                                    preset.model_name
                                )))
                                .px(px(S_8))
                                .py(px(8.0))
                                .rounded(px(R_8))
                                .bg(if selected {
                                    palette.wash_strong()
                                } else {
                                    palette.clear().into()
                                })
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(S_8))
                                .cursor_pointer()
                                .when(!selected, |el| el.hover(|s| s.bg(palette.wash())))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let is_chat = this.fm.active_tab().kind
                                        == crate::fm_state::TabKind::Workspace
                                        && this.fm.active_tab().agent.is_some();
                                    if is_chat {
                                        let key = this.fm.active_tab().chat_key().to_owned();
                                        let mut snap = this
                                            .fm
                                            .launch_snapshots
                                            .get(&key)
                                            .cloned()
                                            .unwrap_or_default();
                                        snap.model = Some(preset.model_name.to_owned());
                                        this.fm.set_session_launch_snapshot(&key, snap);
                                        this.fm.toast = Some(ToastNotice {
                                            message: format!(
                                                "已将本会话模型设为 {}（下次启动/新会话生效）",
                                                preset.model_name
                                            ),
                                            can_undo: false,
                                        });
                                    } else {
                                        if this.fm.new_chat.agent != preset.agent {
                                            this.fm.new_chat.profile_id = None;
                                        }
                                        this.fm.new_chat.agent = preset.agent.to_owned();
                                        this.fm.new_chat.model_name = preset.model_name.to_owned();
                                        this.fm.new_chat.model_explicit = true;
                                    }
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_8))
                                        .child(
                                            svg()
                                                .path(agent_icon_path(preset.agent))
                                                .size(px(16.0))
                                                .flex_none()
                                                .text_color(active_accent),
                                        )
                                        .child(
                                            div()
                                                .min_w_0()
                                                .flex()
                                                .flex_col()
                                                .gap(px(1.0))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(S_4))
                                                        .text_size(px(FS_13))
                                                        .font_weight(FW_STRONG)
                                                        .text_color(palette.text())
                                                        .child(
                                                            div()
                                                                .truncate()
                                                                .child(preset.model_name),
                                                        )
                                                        .when(selected, |el| {
                                                            el.child(check_mark(
                                                                12.0,
                                                                active_accent,
                                                            ))
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(FS_12))
                                                        .text_color(palette.text_subtle())
                                                        .truncate()
                                                        .child(preset.desc),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_none()
                                        .items_center()
                                        .gap(px(S_8))
                                        .child(rating_meter(
                                            preset.speed,
                                            selected,
                                            active_accent,
                                            palette,
                                        ))
                                        .child(rating_meter(
                                            preset.quality,
                                            selected,
                                            active_accent,
                                            palette,
                                        ))
                                        .child(rating_meter(
                                            preset.cost,
                                            selected,
                                            active_accent,
                                            palette,
                                        )),
                                )
                        })),
                )
                // 分割线
                .child(div().h(px(1.0)).w_full().bg(palette.line()))
                // Effort 分段选择（对齐 Arke segmented 浮起阴影）
                .child(
                    div()
                        .px(px(14.0))
                        .pt(px(10.0))
                        .pb(px(S_8))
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
                                        .text_size(px(FS_12))
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text_muted())
                                        .child("Effort"),
                                )
                                .child(
                                    div()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .child(active_effort.label()),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .p(px(S_2))
                                .rounded(px(R_8))
                                .bg(palette.segment_track())
                                .flex()
                                .items_center()
                                .gap(px(S_2))
                                .children(EffortLevel::ALL.into_iter().map(|lvl| {
                                    let on = lvl == active_effort;
                                    let mut item = div()
                                        .id(SharedString::from(format!(
                                            "nc-effort-{}",
                                            lvl.label()
                                        )))
                                        .flex_1()
                                        .h(px(26.0))
                                        .rounded(px(SEGMENT_RADIUS))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(FS_12))
                                        .font_weight(if on {
                                            FW_STRONG
                                        } else {
                                            gpui::FontWeight::NORMAL
                                        })
                                        .text_color(if on {
                                            palette.text()
                                        } else {
                                            palette.text_muted()
                                        })
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.fm.new_chat.effort = lvl;
                                            cx.notify();
                                        }))
                                        .child(lvl.label());
                                    if on {
                                        item = item
                                            .bg(palette.segment_thumb())
                                            .shadow(palette.elev_thumb());
                                    } else {
                                        item = item.hover(|s| {
                                            s.bg(palette.wash()).text_color(palette.text())
                                        });
                                    }
                                    item
                                })),
                        ),
                )
                // Fast mode / Ultracode 开关行
                .child(
                    div()
                        .px(px(14.0))
                        .pb(px(10.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_12))
                        .child(
                            div()
                                .flex_1()
                                .px(px(S_6))
                                .py(px(4.0))
                                .rounded(px(R_8))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(S_6))
                                .hover(|s| s.bg(palette.wash()))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_6))
                                        .text_size(px(FS_12))
                                        .text_color(palette.text())
                                        .child(icon(LucideIcon::Cpu, 13.0, palette.text_subtle()))
                                        .child("Fast mode"),
                                )
                                .child(
                                    switch("nc-fast-mode", fm.new_chat.fast_mode, palette)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.fm.new_chat.fast_mode =
                                                !this.fm.new_chat.fast_mode;
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .px(px(S_6))
                                .py(px(4.0))
                                .rounded(px(R_8))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(S_6))
                                .hover(|s| s.bg(palette.wash()))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_6))
                                        .text_size(px(FS_12))
                                        .text_color(palette.text())
                                        .child(icon(LucideIcon::Radio, 13.0, palette.text_subtle()))
                                        .child("Ultracode"),
                                )
                                .child(
                                    switch("nc-ultracode", fm.new_chat.ultracode, palette)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.fm.new_chat.ultracode =
                                                !this.fm.new_chat.ultracode;
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
                // 底部提示行
                .child(
                    div()
                        .border_t_1()
                        .border_color(palette.line())
                        .px(px(14.0))
                        .py(px(8.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_8))
                        .child(
                            div()
                                .ui_font()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .truncate()
                                .child(fm.new_chat.active_model_desc()),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(S_4))
                                .child(keycap("↑↓", palette))
                                .child(keycap("↵", palette)),
                        ),
                ),
        )
        .into_any_element()
}

/// 图 4：左下角「本机 / WSL」按钮弹窗（含 CPU / 内存 Mock 占位列）。
pub(crate) fn render_host_menu(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let hosts = [
        (HostKind::ThisPc, "本机", LucideIcon::Laptop, "—", "—"),
        (HostKind::Wsl, "WSL", LucideIcon::Terminal, "<1%", "28%"),
    ];

    menu_surface(272.0, palette)
        .child(
            div()
                .px(px(S_8))
                .pt(px(S_4))
                .pb(px(S_6))
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child("电脑")
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .child(div().w(px(44.0)).flex().justify_end().child("CPU"))
                        .child(div().w(px(44.0)).flex().justify_end().child("内存")),
                ),
        )
        .children(hosts.into_iter().map(|(host, label, glyph, cpu, mem)| {
            let selected = fm.new_chat.host == host;
            div()
                .id(SharedString::from(format!("nc-host-opt-{label}")))
                .h(px(34.0))
                .px(px(S_8))
                .rounded(px(R_8))
                .bg(if selected {
                    palette.wash_strong()
                } else {
                    palette.clear().into()
                })
                .flex()
                .items_center()
                .justify_between()
                .cursor_pointer()
                .when(!selected, |el| el.hover(|s| s.bg(palette.wash())))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.fm.new_chat.host = host;
                    if let Some(pid) = this.fm.new_chat.project_id {
                        if this
                            .fm
                            .host_project_by_id(pid)
                            .is_some_and(|p| p.host != host)
                        {
                            this.fm.new_chat.project_id = this
                                .fm
                                .host_projects
                                .iter()
                                .find(|p| p.host == host && !p.archived)
                                .map(|p| p.id);
                        }
                    }
                    close_overlay(this);
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .text_size(px(FS_13))
                        .text_color(palette.text())
                        .child(icon(glyph, 15.0, palette.text_muted()))
                        .child(label),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child(div().w(px(44.0)).flex().justify_end().child(cpu))
                        .child(div().w(px(44.0)).flex().justify_end().child(mem)),
                )
        }))
        .into_any_element()
}

/// 图 5：项目文件夹按钮弹窗（按要求去掉「无项目」行，保留搜索框、「最近」分组与「打开项目... Ctrl+O」）。
pub(crate) fn render_project_menu(
    fm: &FmState,
    window: &Window,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let q = fm.new_chat.project_search.value.trim().to_lowercase();
    let projects: Vec<(u64, String, HostKind)> = fm
        .host_projects
        .iter()
        .filter(|p| !p.archived)
        .filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q))
        .map(|p| (p.id, p.name.clone(), p.host))
        .collect();
    fm.new_chat.project_search.prepare_layout(13.0);
    let project_layout_paint = fm.new_chat.project_search.layout_cell();
    let project_search_focused = fm.new_chat.project_search_focused;

    div()
        .w(px(296.0))
        .rounded(px(12.0))
        .bg(palette.overlay())
        .border_1()
        .border_color(palette.line_strong())
        .shadow(palette.elev_menu())
        .flex()
        .flex_col()
        // 搜索栏
        .child(
            div()
                .id("nc-proj-search")
                .role(gpui::Role::TextInput)
                .aria_label("搜索项目")
                .relative()
                .px(px(S_12))
                .py(px(9.0))
                .border_b_1()
                .border_color(palette.line())
                .flex()
                .items_center()
                .gap(px(S_8))
                .cursor_text()
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|this, ev: &gpui::MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.fm.new_chat.project_search_focused = true;
                        this.fm.new_chat.focused = false;
                        this.text_menu = None;
                        let byte = this
                            .fm
                            .new_chat
                            .project_search
                            .byte_at_point(
                                window,
                                f32::from(ev.position.x),
                                f32::from(ev.position.y),
                            )
                            .unwrap_or(this.fm.new_chat.project_search.value.len());
                        if ev.click_count >= 3 {
                            this.fm.new_chat.project_search.select_all();
                        } else if ev.click_count == 2 {
                            this.fm.new_chat.project_search.select_word_at_byte(byte);
                        } else {
                            this.fm
                                .new_chat
                                .project_search
                                .set_caret_byte(byte, ev.modifiers.shift);
                        }
                        this.fm.new_chat.project_search.dragging = true;
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.fm.new_chat.project_search_focused = true;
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
                            let mut info = project_layout_paint.get().unwrap_or_default();
                            info.left = l;
                            info.top = t;
                            info.width = w;
                            info.height = h;
                            project_layout_paint.set(Some(info));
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
                        .when(fm.new_chat.project_search.value.is_empty(), |d| {
                            d.flex()
                                .items_center()
                                .gap(px(1.0))
                                .when(project_search_focused, |d| {
                                    d.child(blinking_caret(
                                        "proj-caret-empty",
                                        15.0,
                                        palette.signal(),
                                    ))
                                })
                                .child(
                                    div()
                                        .text_size(px(FS_13))
                                        .text_color(palette.text_subtle())
                                        .child("搜索项目..."),
                                )
                        })
                        .when(!fm.new_chat.project_search.value.is_empty(), |d| {
                            d.child(render_field_text_content(
                                &fm.new_chat.project_search,
                                palette,
                                project_search_focused,
                                "proj-caret",
                                15.0,
                                13.0,
                                window,
                            ))
                        }),
                ),
        )
        // 最近分组（无「无项目」行）
        .child(
            div()
                .p(px(S_6))
                .flex()
                .flex_col()
                .gap(px(S_2))
                .child(
                    div()
                        .px(px(S_8))
                        .pt(px(S_2))
                        .pb(px(S_4))
                        .text_size(px(FS_11))
                        .text_color(palette.text_subtle())
                        .child("最近"),
                )
                .when(projects.is_empty(), |el| {
                    el.child(
                        div()
                            .px(px(S_8))
                            .py(px(S_6))
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child("未找到匹配项目"),
                    )
                })
                .children(projects.into_iter().map(|(pid, name, host)| {
                    let selected = fm.new_chat.project_id == Some(pid);
                    div()
                        .id(SharedString::from(format!("nc-proj-opt-{pid}")))
                        .h(px(32.0))
                        .px(px(S_8))
                        .rounded(px(R_8))
                        .bg(if selected {
                            palette.wash_strong()
                        } else {
                            palette.clear().into()
                        })
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_8))
                        .cursor_pointer()
                        .when(!selected, |el| el.hover(|s| s.bg(palette.wash())))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.new_chat.project_id = Some(pid);
                            this.fm.new_chat.host = host;
                            this.fm.new_chat.project_search_focused = false;
                            this.fm.new_chat.focused = true;
                            close_overlay(this);
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(S_8))
                                .child(render_folder_icon(palette, 14.0, false))
                                .child(
                                    div()
                                        .text_size(px(FS_13))
                                        .font_weight(if selected {
                                            FW_STRONG
                                        } else {
                                            gpui::FontWeight::NORMAL
                                        })
                                        .text_color(palette.text())
                                        .truncate()
                                        .child(name),
                                ),
                        )
                        .when(selected, |el| {
                            el.child(
                                div()
                                    .text_size(px(FS_12))
                                    .text_color(palette.text())
                                    .child("✓"),
                            )
                        })
                })),
        )
        // 底部：打开项目... Ctrl+O
        .child(
            div()
                .border_t_1()
                .border_color(palette.line())
                .p(px(S_6))
                .child(
                    div()
                        .id("nc-proj-open")
                        .h(px(32.0))
                        .px(px(S_8))
                        .rounded(px(R_8))
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(FS_13))
                        .text_color(palette.text())
                        .cursor_pointer()
                        .hover(|s| s.bg(palette.wash()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let host = this.fm.new_chat.host;
                            this.fm.new_chat.project_search_focused = false;
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            this.open_project_picker(host, cx);
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S_8))
                                .child(icon(LucideIcon::FolderPlus, 15.0, palette.text_muted()))
                                .child("打开项目..."),
                        )
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .child("Ctrl+O"),
                        ),
                ),
        )
        .into_any_element()
}
