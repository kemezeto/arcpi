//! 独立「拓展」工作区页面（MCP 服务与 Skills 可视化管理，卡片式布局）。

use arcpi_contract::{
    redact_secret_value, DiscoveredMcpServer, DiscoveredSkill, ManagedMcpServer, ManagedSkill,
    McpOAuthState, McpProbeResult, McpTransport, ProjectMcpDecision, ProjectMcpItem,
    ProjectMcpReport,
};
use gpui::{div, prelude::*, px, AnyElement, Context, SharedString, Window};
use gpui_component::alert::Alert;
use gpui_component::tag::Tag;
use gpui_component::Sizable as _;

use crate::components::{
    agent_icon, button, empty_state, icon, segment_item, segmented_track, ButtonSize, ButtonVariant,
};
use crate::extensions_state::{cycle_target_scope, ExtensionsSubTab};
use crate::fm_state::{FmState, SettingsCategory, SettingsHostScope};
use crate::icons::LucideIcon;
use crate::settings_host_scope::{
    render_host_scope_bar, render_scoped_category, resolve_host_scope,
};
use crate::settings_page::switch;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, FS_11, FS_12, FS_13, FS_14, FS_24, FW_STRONG, R_8, S_12, S_16, S_2, S_20, S_4, S_6,
    S_8,
};

const CARD_RADIUS: f32 = 12.0;

pub(crate) fn render_extensions_page(
    fm: &FmState,
    palette: &FmPalette,
    window: &Window,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let ext = &fm.settings.extensions;
    let active_tab = ext.active_tab;
    let resolved_scope = resolve_host_scope(fm);

    let mcp_total = ext.mcp.servers.len();
    let mcp_enabled = ext.mcp.servers.iter().filter(|s| s.enabled).count();
    let skill_total = ext.skills.skills.len();
    let skill_enabled = ext.skills.skills.iter().filter(|s| s.enabled).count();

    let header = div()
        .w_full()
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
                        .size(px(38.0))
                        .flex_none()
                        .rounded(px(10.0))
                        .bg(palette.signal_wash())
                        .border_1()
                        .border_color(palette.signal_line())
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(LucideIcon::ListPlus, 18.0, palette.signal())),
                )
                .child(
                    div().flex().flex_col().gap(px(S_2)).child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(S_8))
                            .child(
                                div()
                                    .text_size(px(FS_24))
                                    .font_weight(FW_STRONG)
                                    .text_color(palette.text())
                                    .child("拓展"),
                            )
                            .child(
                                Tag::secondary()
                                    .xsmall()
                                    .child(format!("{mcp_enabled}/{mcp_total} MCP")),
                            )
                            .child(
                                Tag::secondary()
                                    .xsmall()
                                    .child(format!("{skill_enabled}/{skill_total} Skills")),
                            ),
                    ),
                ),
        )
        .child(
            button(
                "ext-refresh",
                "重新扫描",
                Some(LucideIcon::RefreshCw),
                ButtonVariant::Standard,
                ButtonSize::Small,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.refresh_extensions_overview(cx);
            })),
        );

    let scope_bar = render_host_scope_bar(fm, &resolved_scope, palette, cx);

    let body = if resolved_scope != SettingsHostScope::Local {
        render_scoped_category(
            fm,
            SettingsCategory::Extensions,
            &resolved_scope,
            palette,
            cx,
        )
    } else {
        let sub_bar = render_sub_tab_and_actions(active_tab, palette, cx);
        let tab_body = match active_tab {
            ExtensionsSubTab::Mcp => render_mcp_body(fm, palette, cx),
            ExtensionsSubTab::Connectors => crate::extensions_connectors::render_connectors_body(
                fm,
                f32::from(window.viewport_size().width),
                palette,
                window,
                cx,
            ),
            ExtensionsSubTab::Skills => render_skills_body(fm, palette, cx),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(S_20))
            .child(sub_bar)
            .child(tab_body)
            .into_any_element()
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(S_16))
        .child(header)
        .child(scope_bar)
        .when_some(ext.last_error.clone(), |el, err| {
            el.child(Alert::error("ext-last-error", err))
        })
        .child(body)
        .into_any_element()
}

fn render_sub_tab_and_actions(
    active_tab: ExtensionsSubTab,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let actions = match active_tab {
        ExtensionsSubTab::Mcp => div()
            .flex()
            .items_center()
            .gap(px(S_8))
            .child(
                button(
                    "ext-mcp-import-json",
                    "粘贴 JSON 导入",
                    Some(LucideIcon::ClipboardPaste),
                    ButtonVariant::Standard,
                    ButtonSize::Small,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.open_mcp_import_json_modal(cx);
                })),
            )
            .child(
                button(
                    "ext-mcp-add",
                    "新增 MCP",
                    Some(LucideIcon::Plus),
                    ButtonVariant::Primary,
                    ButtonSize::Small,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.open_mcp_editor_modal(None, cx);
                })),
            ),
        ExtensionsSubTab::Connectors => div().flex().items_center().gap(px(S_8)).child(
            button(
                "ext-conn-manual-add",
                "手动新增 MCP",
                Some(LucideIcon::Plus),
                ButtonVariant::Primary,
                ButtonSize::Small,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.open_mcp_editor_modal(None, cx);
            })),
        ),
        ExtensionsSubTab::Skills => div()
            .flex()
            .items_center()
            .gap(px(S_8))
            .child(
                button(
                    "ext-skill-import-dir",
                    "从文件夹导入",
                    Some(LucideIcon::FolderInput),
                    ButtonVariant::Standard,
                    ButtonSize::Small,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.pick_and_import_skill_dir(cx);
                })),
            )
            .child(
                button(
                    "ext-skill-new",
                    "新建 Skill",
                    Some(LucideIcon::Plus),
                    ButtonVariant::Primary,
                    ButtonSize::Small,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.open_new_skill_modal(cx);
                })),
            ),
    };

    div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(S_12))
        .child(
            segmented_track(palette)
                .child(
                    segment_item(
                        "ext-tab-mcp",
                        Some(LucideIcon::WorkflowGraph),
                        Some(ExtensionsSubTab::Mcp.label()),
                        active_tab == ExtensionsSubTab::Mcp,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.settings.extensions.active_tab = ExtensionsSubTab::Mcp;
                        this.fm.settings.extensions.connector_search_focused = false;
                        this.fm.settings.extensions.confirm_delete = None;
                        cx.notify();
                    })),
                )
                .child(
                    segment_item(
                        "ext-tab-connectors",
                        Some(LucideIcon::Globe),
                        Some(ExtensionsSubTab::Connectors.label()),
                        active_tab == ExtensionsSubTab::Connectors,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.settings.extensions.active_tab = ExtensionsSubTab::Connectors;
                        this.fm.settings.extensions.confirm_delete = None;
                        cx.notify();
                    })),
                )
                .child(
                    segment_item(
                        "ext-tab-skills",
                        Some(LucideIcon::FolderCode),
                        Some(ExtensionsSubTab::Skills.label()),
                        active_tab == ExtensionsSubTab::Skills,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.settings.extensions.active_tab = ExtensionsSubTab::Skills;
                        this.fm.settings.extensions.connector_search_focused = false;
                        this.fm.settings.extensions.confirm_delete = None;
                        cx.notify();
                    })),
                ),
        )
        .child(actions)
        .into_any_element()
}

fn render_two_col_grid(items: Vec<AnyElement>) -> AnyElement {
    let mut rows = Vec::new();
    let mut iter = items.into_iter();
    while let Some(left) = iter.next() {
        let right = iter.next();
        rows.push(
            div()
                .w_full()
                .flex()
                .items_stretch()
                .gap(px(S_12))
                .child(div().flex_1().min_w_0().flex().child(left))
                .child(match right {
                    Some(el) => div().flex_1().min_w_0().flex().child(el),
                    None => div().flex_1().min_w_0(),
                })
                .into_any_element(),
        );
    }
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(S_12))
        .children(rows)
        .into_any_element()
}

fn section_heading(title: &'static str, count: Option<usize>, palette: &FmPalette) -> AnyElement {
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(S_8))
        .child(
            div()
                .text_size(px(FS_13))
                .font_weight(FW_STRONG)
                .text_color(palette.text_muted())
                .child(title),
        )
        .when_some(count, |el, n| {
            el.child(Tag::secondary().xsmall().child(n.to_string()))
        })
        .into_any_element()
}

fn elevated_card(palette: &FmPalette) -> gpui::Div {
    div()
        .w_full()
        .rounded(px(CARD_RADIUS))
        .bg(palette.card())
        .border_1()
        .border_color(palette.line())
}

fn render_mcp_body(fm: &FmState, palette: &FmPalette, cx: &mut Context<ArcPiShell>) -> AnyElement {
    let ext_ui = &fm.settings.extensions;
    let overview = &ext_ui.mcp;
    let confirm_delete = &ext_ui.confirm_delete;

    let sync_cards: Vec<AnyElement> = overview
        .sync_statuses
        .iter()
        .map(|st| {
            let agent = st.agent;
            let enabled = st.enabled;
            let status_color = if st.last_error.is_some() {
                palette.danger
            } else if !st.skipped_conflicts.is_empty() {
                palette.warning
            } else if enabled {
                palette.success
            } else {
                palette.text_subtle()
            };
            let status_text = if let Some(err) = &st.last_error {
                format!("同步失败：{err}")
            } else if !st.skipped_conflicts.is_empty() {
                format!(
                    "已同步 {} · 冲突跳过 {}",
                    st.synced_names.len(),
                    st.skipped_conflicts.len()
                )
            } else if enabled {
                format!("已同步 {} 项", st.synced_names.len())
            } else {
                "未开启同步".to_owned()
            };

            elevated_card(palette)
                .flex_1()
                .min_w_0()
                .p(px(S_12))
                .flex()
                .flex_col()
                .gap(px(S_8))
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
                                .gap(px(S_8))
                                .min_w_0()
                                .child(agent_icon(agent.label(), 18.0, palette))
                                .child(
                                    div()
                                        .text_size(px(FS_13))
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text())
                                        .truncate()
                                        .child(agent.label()),
                                ),
                        )
                        .child(
                            switch(
                                format!("ext-mcp-sync-{}", agent.as_key()),
                                format!("同步 MCP 到 {}", agent.label()),
                                enabled,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.toggle_agent_mcp_sync(agent, !enabled, cx);
                                },
                            )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(status_color)
                                .truncate()
                                .child(status_text),
                        )
                        .child(
                            div()
                                .text_size(px(FS_11))
                                .text_color(palette.text_subtle())
                                .truncate()
                                .child(st.config_path.clone()),
                        ),
                )
                .into_any_element()
        })
        .collect();

    let managed_section = if overview.servers.is_empty() {
        elevated_card(palette)
            .py(px(S_20))
            .px(px(S_16))
            .child(empty_state(
                Some(LucideIcon::WorkflowGraph),
                "尚未托管 MCP 服务",
                Some("点击「新增 MCP」、「粘贴 JSON 导入」或从下方外部配置一键导入".into()),
                palette,
            ))
            .into_any_element()
    } else {
        let cards: Vec<AnyElement> = overview
            .servers
            .iter()
            .map(|srv| {
                let armed = confirm_delete.as_ref() == Some(&(true, srv.id.clone()));
                let is_probing = ext_ui.probing_mcp_ids.contains(&srv.id);
                let probe_res = ext_ui.mcp_probe_results.get(&srv.id);
                let oauth_state = ext_ui
                    .mcp_oauth_states
                    .get(&srv.id)
                    .unwrap_or(&McpOAuthState::Disconnected);
                render_managed_mcp_card(
                    srv,
                    (armed, is_probing),
                    probe_res,
                    oauth_state,
                    palette,
                    cx,
                )
            })
            .collect();
        render_two_col_grid(cards)
    };

    let discovered_section = if overview.discovered.is_empty() {
        elevated_card(palette)
            .px(px(S_16))
            .py(px(S_16))
            .text_size(px(FS_13))
            .text_color(palette.text_subtle())
            .child("未在 Claude / Codex / Pi / Cursor / VS Code / Windsurf 检测到外部 MCP 配置")
            .into_any_element()
    } else {
        let cards: Vec<AnyElement> = overview
            .discovered
            .iter()
            .enumerate()
            .map(|(idx, item)| render_discovered_mcp_card(idx, item, palette, cx))
            .collect();
        render_two_col_grid(cards)
    };

    div()
        .flex()
        .flex_col()
        .gap(px(S_20))
        .when_some(ext_ui.project_mcp.as_ref(), |el, report| {
            el.child(render_project_mcp_card(report, palette, cx))
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(section_heading("同步到 Agent CLI", None, palette))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_stretch()
                        .gap(px(S_12))
                        .children(sync_cards),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(section_heading(
                    "已托管 MCP 服务",
                    Some(overview.servers.len()),
                    palette,
                ))
                .child(managed_section),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(section_heading(
                    "本机其他位置发现",
                    Some(overview.discovered.len()),
                    palette,
                ))
                .child(discovered_section),
        )
        .when(!overview.discovery_warnings.is_empty(), |el| {
            let warn_text = overview.discovery_warnings.join(" · ");
            el.child(
                div()
                    .text_size(px(FS_12))
                    .text_color(palette.warning)
                    .child(format!("扫描提示：{warn_text}")),
            )
        })
        .into_any_element()
}

fn render_project_mcp_card(
    report: &ProjectMcpReport,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let header = div()
        .w_full()
        .px(px(S_16))
        .py(px(S_12))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_8))
        .border_b_1()
        .border_color(palette.line())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S_8))
                .min_w_0()
                .child(icon(LucideIcon::Shield, 14.0, palette.warning))
                .child(
                    div()
                        .text_size(px(FS_13))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .truncate()
                        .child(format!("项目 .mcp.json 审批（{}）", report.config_path)),
                ),
        )
        .child(
            button(
                "ext-proj-mcp-reset",
                "重置本项目审批",
                Some(LucideIcon::Undo2),
                ButtonVariant::Subtle,
                ButtonSize::Small,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.reset_project_mcp(cx);
            })),
        );

    let rows: Vec<AnyElement> = report
        .items
        .iter()
        .enumerate()
        .map(|(idx, item)| render_project_mcp_row(idx, item, palette, cx))
        .collect();

    elevated_card(palette)
        .overflow_hidden()
        .child(header)
        .children(rows.into_iter().enumerate().map(|(i, row)| {
            div()
                .flex()
                .flex_col()
                .when(i > 0, |el| {
                    el.child(div().h(px(1.0)).w_full().bg(palette.line()))
                })
                .child(row)
        }))
        .into_any_element()
}

fn render_project_mcp_row(
    idx: usize,
    item: &ProjectMcpItem,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let allow_name = item.name.clone();
    let allow_digest = item.digest.clone();
    let skip_name = item.name.clone();
    let skip_digest = item.digest.clone();
    let status_label = match item.decision {
        ProjectMcpDecision::Pending => "待审批",
        ProjectMcpDecision::Allowed => "已允许",
        ProjectMcpDecision::Skipped => "已跳过",
    };

    div()
        .w_full()
        .px(px(S_16))
        .py(px(S_12))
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
                        .child(
                            div()
                                .text_size(px(FS_14))
                                .text_color(palette.text())
                                .child(item.name.clone()),
                        )
                        .child(Tag::secondary().xsmall().child(status_label))
                        .child(Tag::secondary().xsmall().child(item.transport.kind_label())),
                )
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .truncate()
                        .child(item.transport.target_summary()),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S_6))
                .child(
                    button(
                        SharedString::from(format!("ext-proj-mcp-skip-{idx}")),
                        "跳过",
                        None,
                        ButtonVariant::Subtle,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.decide_project_mcp(&skip_name, &skip_digest, false, cx);
                    })),
                )
                .child(
                    button(
                        SharedString::from(format!("ext-proj-mcp-allow-{idx}")),
                        "允许",
                        None,
                        if item.decision == ProjectMcpDecision::Allowed {
                            ButtonVariant::Standard
                        } else {
                            ButtonVariant::Primary
                        },
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.decide_project_mcp(&allow_name, &allow_digest, true, cx);
                    })),
                ),
        )
        .into_any_element()
}

fn render_managed_mcp_card(
    srv: &ManagedMcpServer,
    (armed_delete, is_probing): (bool, bool),
    probe_res: Option<&McpProbeResult>,
    oauth_state: &McpOAuthState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let id_toggle = srv.id.clone();
    let id_scope = srv.id.clone();
    let id_del = srv.id.clone();
    let srv_edit = srv.clone();
    let srv_probe = srv.clone();
    let srv_oauth = srv.clone();
    let id_reopen = srv.id.clone();
    let id_cancel = srv.id.clone();
    let id_disconnect = srv.id.clone();
    let is_http = matches!(srv.transport, McpTransport::Http { .. });
    let next_scope = cycle_target_scope(&srv.scope);
    let enabled = srv.enabled;
    let secret_summary = summarize_secret_keys(&srv.transport);
    let mut detail = srv.transport.target_summary();
    if let Some(sec) = secret_summary {
        detail.push_str(&format!(" · {sec}"));
    }

    let oauth_banner = if is_http && !matches!(oauth_state, McpOAuthState::Disconnected) {
        let (color, text) = match oauth_state {
            McpOAuthState::Connected { is_open: true, .. } => {
                (palette.success, "免密可用（Agent 直连）".to_owned())
            }
            McpOAuthState::Connected { is_open: false, .. } => (
                palette.success,
                "OAuth 已连接 · 本地安全代理（令牌不写入 Agent 配置）".to_owned(),
            ),
            McpOAuthState::Authorizing { .. } => {
                (palette.warning, "等待浏览器完成 OAuth 授权…".to_owned())
            }
            McpOAuthState::NeedsReconnect { reason } => {
                (palette.warning, format!("需重新授权：{reason}"))
            }
            McpOAuthState::Error { message } => (palette.danger, format!("OAuth 失败：{message}")),
            McpOAuthState::Disconnected => (palette.text_subtle(), String::new()),
        };
        Some(
            div()
                .px(px(S_8))
                .py(px(S_4))
                .rounded(px(R_8))
                .bg(palette.wash())
                .text_size(px(FS_11))
                .text_color(color)
                .truncate()
                .child(text),
        )
    } else {
        None
    };

    let oauth_actions: Option<AnyElement> = if is_http {
        match oauth_state {
            McpOAuthState::Authorizing { .. } => Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(S_4))
                    .child(
                        button(
                            SharedString::from(format!("ext-mcp-oauth-reopen-{}", srv.id)),
                            "重开浏览器",
                            Some(LucideIcon::Globe),
                            ButtonVariant::Standard,
                            ButtonSize::Small,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.reopen_mcp_oauth_browser(&id_reopen, cx);
                        })),
                    )
                    .child(
                        button(
                            SharedString::from(format!("ext-mcp-oauth-cancel-{}", srv.id)),
                            "取消",
                            None,
                            ButtonVariant::Subtle,
                            ButtonSize::Small,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.cancel_mcp_oauth_login(&id_cancel, cx);
                        })),
                    )
                    .into_any_element(),
            ),
            McpOAuthState::Connected { .. } => Some(
                button(
                    SharedString::from(format!("ext-mcp-oauth-disc-{}", srv.id)),
                    "断开 OAuth",
                    Some(LucideIcon::X),
                    ButtonVariant::Subtle,
                    ButtonSize::Small,
                    palette,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.disconnect_mcp_oauth(&id_disconnect, cx);
                }))
                .into_any_element(),
            ),
            McpOAuthState::Disconnected
            | McpOAuthState::NeedsReconnect { .. }
            | McpOAuthState::Error { .. } => Some(
                button(
                    SharedString::from(format!("ext-mcp-oauth-login-{}", srv.id)),
                    if matches!(oauth_state, McpOAuthState::NeedsReconnect { .. }) {
                        "重新授权"
                    } else {
                        "OAuth 登录"
                    },
                    Some(LucideIcon::Shield),
                    ButtonVariant::Standard,
                    ButtonSize::Small,
                    palette,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.start_mcp_oauth_login(&srv_oauth, cx);
                }))
                .into_any_element(),
            ),
        }
    } else {
        None
    };

    let probe_banner = probe_res.map(|res| {
        let (color, text) = if res.ok {
            let ver = res
                .server_version
                .as_deref()
                .map(|v| format!(" v{v}"))
                .unwrap_or_default();
            let srv_label = res.server_name.as_deref().unwrap_or("已连接");
            let tool_preview = if res.tools.is_empty() {
                "无工具".to_owned()
            } else {
                let shown: Vec<&str> = res.tools.iter().take(5).map(|t| t.name.as_str()).collect();
                let extra = res.tools.len().saturating_sub(shown.len());
                if extra > 0 {
                    format!(
                        "{} 个工具：{} +{}",
                        res.tools.len(),
                        shown.join(", "),
                        extra
                    )
                } else {
                    format!("{} 个工具：{}", res.tools.len(), shown.join(", "))
                }
            };
            (
                palette.success,
                format!("{srv_label}{ver} · {} ms · {tool_preview}", res.latency_ms),
            )
        } else {
            (
                palette.danger,
                format!(
                    "探活失败 · {} ms · {}",
                    res.latency_ms,
                    res.error.as_deref().unwrap_or("未知错误")
                ),
            )
        };
        div()
            .px(px(S_8))
            .py(px(S_4))
            .rounded(px(R_8))
            .bg(palette.wash())
            .text_size(px(FS_11))
            .text_color(color)
            .truncate()
            .child(text)
    });

    elevated_card(palette)
        .p(px(S_16))
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(S_12))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_8))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(S_8))
                                .child(
                                    div()
                                        .size(px(28.0))
                                        .flex_none()
                                        .rounded(px(R_8))
                                        .bg(palette.wash())
                                        .border_1()
                                        .border_color(palette.line())
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(icon(
                                            match srv.transport {
                                                McpTransport::Stdio { .. } => LucideIcon::Terminal,
                                                McpTransport::Http { .. } => LucideIcon::Globe,
                                            },
                                            14.0,
                                            palette.text_muted(),
                                        )),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_6))
                                        .child(
                                            div()
                                                .text_size(px(FS_14))
                                                .font_weight(FW_STRONG)
                                                .text_color(palette.text())
                                                .truncate()
                                                .child(srv.name.clone()),
                                        )
                                        .child(
                                            Tag::secondary()
                                                .xsmall()
                                                .child(srv.transport.kind_label()),
                                        )
                                        .when_some(srv.source_label.clone(), |el, src| {
                                            el.child(Tag::secondary().xsmall().child(src))
                                        }),
                                ),
                        )
                        .child(
                            switch(
                                format!("ext-mcp-on-{}", srv.id),
                                format!("启用 MCP {}", srv.name),
                                enabled,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.toggle_managed_mcp_enabled(&id_toggle, !enabled, cx);
                                },
                            )),
                        ),
                )
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .truncate()
                        .child(detail),
                )
                .when_some(oauth_banner, |el, banner| el.child(banner))
                .when_some(probe_banner, |el, banner| el.child(banner)),
        )
        .child(
            div()
                .w_full()
                .pt(px(S_8))
                .border_t_1()
                .border_color(palette.line())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_6))
                .child(
                    button(
                        SharedString::from(format!("ext-mcp-scope-{}", srv.id)),
                        srv.scope.summary_label(),
                        None,
                        ButtonVariant::Subtle,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.update_managed_mcp_scope(&id_scope, next_scope.clone(), cx);
                    })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_4))
                        .when_some(oauth_actions, |el, act| el.child(act))
                        .child(
                            button(
                                SharedString::from(format!("ext-mcp-probe-{}", srv.id)),
                                if is_probing { "探测中…" } else { "探测" },
                                Some(LucideIcon::Radio),
                                ButtonVariant::Standard,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if !is_probing {
                                        this.probe_mcp_server_now(&srv_probe, cx);
                                    }
                                },
                            )),
                        )
                        .child(
                            button(
                                SharedString::from(format!("ext-mcp-edit-{}", srv.id)),
                                "编辑",
                                Some(LucideIcon::Pencil),
                                ButtonVariant::Standard,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.open_mcp_editor_modal(Some(srv_edit.clone()), cx);
                                },
                            )),
                        )
                        .child(
                            button(
                                SharedString::from(format!("ext-mcp-del-{}", srv.id)),
                                if armed_delete { "确认" } else { "删除" },
                                Some(LucideIcon::Trash),
                                if armed_delete {
                                    ButtonVariant::Primary
                                } else {
                                    ButtonVariant::QuietDanger
                                },
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if armed_delete {
                                        this.delete_managed_mcp_by_id(&id_del, cx);
                                    } else {
                                        this.fm.settings.extensions.confirm_delete =
                                            Some((true, id_del.clone()));
                                        cx.notify();
                                    }
                                },
                            )),
                        ),
                ),
        )
        .into_any_element()
}

fn render_discovered_mcp_card(
    idx: usize,
    item: &DiscoveredMcpServer,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let clone_item = item.clone();
    elevated_card(palette)
        .px(px(S_16))
        .py(px(S_12))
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
                        .child(
                            div()
                                .text_size(px(FS_13))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .truncate()
                                .child(item.name.clone()),
                        )
                        .child(Tag::secondary().xsmall().child(item.source_app.clone()))
                        .child(Tag::secondary().xsmall().child(item.transport.kind_label())),
                )
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .truncate()
                        .child(item.transport.target_summary()),
                ),
        )
        .child(if item.already_managed {
            Tag::secondary().xsmall().child("已托管").into_any_element()
        } else {
            button(
                SharedString::from(format!("ext-mcp-import-{idx}")),
                "导入",
                Some(LucideIcon::Plus),
                ButtonVariant::Standard,
                ButtonSize::Small,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.import_discovered_mcp_item(&clone_item, cx);
            }))
            .into_any_element()
        })
        .into_any_element()
}

fn render_skills_body(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let ext_ui = &fm.settings.extensions;
    let overview = &ext_ui.skills;
    let confirm_delete = &ext_ui.confirm_delete;

    let sync_cards: Vec<AnyElement> = overview
        .sync_statuses
        .iter()
        .map(|st| {
            let agent = st.agent;
            let enabled = st.enabled;
            let status_color = if st.last_error.is_some() {
                palette.danger
            } else if !st.skipped_conflicts.is_empty() {
                palette.warning
            } else if enabled {
                palette.success
            } else {
                palette.text_subtle()
            };
            let status_text = if let Some(err) = &st.last_error {
                format!("同步失败：{err}")
            } else if !st.skipped_conflicts.is_empty() {
                format!(
                    "已同步 {} · 冲突跳过 {}",
                    st.synced_names.len(),
                    st.skipped_conflicts.len()
                )
            } else if enabled {
                format!("已同步 {} 项", st.synced_names.len())
            } else {
                "未开启同步".to_owned()
            };

            elevated_card(palette)
                .flex_1()
                .min_w_0()
                .p(px(S_12))
                .flex()
                .flex_col()
                .gap(px(S_8))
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
                                .gap(px(S_8))
                                .min_w_0()
                                .child(agent_icon(agent.label(), 18.0, palette))
                                .child(
                                    div()
                                        .text_size(px(FS_13))
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text())
                                        .truncate()
                                        .child(agent.label()),
                                ),
                        )
                        .child(
                            switch(
                                format!("ext-skill-sync-{}", agent.as_key()),
                                format!("同步 Skills 到 {}", agent.label()),
                                enabled,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.toggle_agent_skill_sync(agent, !enabled, cx);
                                },
                            )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(status_color)
                                .truncate()
                                .child(status_text),
                        )
                        .child(
                            div()
                                .text_size(px(FS_11))
                                .text_color(palette.text_subtle())
                                .truncate()
                                .child(st.target_dir.clone()),
                        ),
                )
                .into_any_element()
        })
        .collect();

    let managed_section = if overview.skills.is_empty() {
        elevated_card(palette)
            .py(px(S_20))
            .px(px(S_16))
            .child(empty_state(
                Some(LucideIcon::FolderCode),
                "尚未托管 Skill",
                Some("点击「新建 Skill」、「从文件夹导入」或从下方外部目录一键导入".into()),
                palette,
            ))
            .into_any_element()
    } else {
        let cards: Vec<AnyElement> = overview
            .skills
            .iter()
            .map(|skill| {
                let armed = confirm_delete.as_ref() == Some(&(false, skill.id.clone()));
                render_managed_skill_card(skill, armed, palette, cx)
            })
            .collect();
        render_two_col_grid(cards)
    };

    let discovered_section = if overview.discovered.is_empty() {
        elevated_card(palette)
            .px(px(S_16))
            .py(px(S_16))
            .text_size(px(FS_13))
            .text_color(palette.text_subtle())
            .child("未在 Claude / Codex / Pi 自有目录检测到外部 Skill")
            .into_any_element()
    } else {
        let cards: Vec<AnyElement> = overview
            .discovered
            .iter()
            .enumerate()
            .map(|(idx, item)| render_discovered_skill_card(idx, item, palette, cx))
            .collect();
        render_two_col_grid(cards)
    };

    div()
        .flex()
        .flex_col()
        .gap(px(S_20))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(section_heading("同步到 Agent CLI", None, palette))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_stretch()
                        .gap(px(S_12))
                        .children(sync_cards),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(section_heading(
                    "已托管 Skills",
                    Some(overview.skills.len()),
                    palette,
                ))
                .child(managed_section),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(section_heading(
                    "本机其他位置发现",
                    Some(overview.discovered.len()),
                    palette,
                ))
                .child(discovered_section),
        )
        .when(!overview.discovery_warnings.is_empty(), |el| {
            let warn_text = overview.discovery_warnings.join(" · ");
            el.child(
                div()
                    .text_size(px(FS_12))
                    .text_color(palette.warning)
                    .child(format!("扫描提示：{warn_text}")),
            )
        })
        .into_any_element()
}

fn render_managed_skill_card(
    skill: &ManagedSkill,
    armed_delete: bool,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let id_toggle = skill.id.clone();
    let id_scope = skill.id.clone();
    let id_del = skill.id.clone();
    let md_path = skill.skill_md_path.clone();
    let next_scope = cycle_target_scope(&skill.scope);
    let enabled = skill.enabled;

    let mut meta = Vec::new();
    if !skill.description.is_empty() {
        meta.push(skill.description.clone());
    }
    if !skill.allowed_tools.is_empty() {
        meta.push(format!("工具：{}", skill.allowed_tools.join(", ")));
    }
    let detail = if meta.is_empty() {
        format!("{} 个文件", skill.file_count)
    } else {
        meta.join(" · ")
    };

    elevated_card(palette)
        .p(px(S_16))
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(S_12))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_8))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(S_8))
                                .child(
                                    div()
                                        .size(px(28.0))
                                        .flex_none()
                                        .rounded(px(R_8))
                                        .bg(palette.signal_wash())
                                        .border_1()
                                        .border_color(palette.signal_line())
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(icon(
                                            LucideIcon::FolderCode,
                                            14.0,
                                            palette.signal(),
                                        )),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_6))
                                        .child(
                                            div()
                                                .text_size(px(FS_14))
                                                .font_weight(FW_STRONG)
                                                .text_color(palette.text())
                                                .truncate()
                                                .child(skill.name.clone()),
                                        )
                                        .child(
                                            Tag::secondary()
                                                .xsmall()
                                                .child(format!("{} 文件", skill.file_count)),
                                        )
                                        .when_some(skill.source_label.clone(), |el, src| {
                                            el.child(Tag::secondary().xsmall().child(src))
                                        }),
                                ),
                        )
                        .child(
                            switch(
                                format!("ext-skill-on-{}", skill.id),
                                format!("启用 Skill {}", skill.name),
                                enabled,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.toggle_managed_skill_enabled(&id_toggle, !enabled, cx);
                                },
                            )),
                        ),
                )
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .truncate()
                        .child(detail),
                ),
        )
        .child(
            div()
                .w_full()
                .pt(px(S_8))
                .border_t_1()
                .border_color(palette.line())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_6))
                .child(
                    button(
                        SharedString::from(format!("ext-skill-scope-{}", skill.id)),
                        skill.scope.summary_label(),
                        None,
                        ButtonVariant::Subtle,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.update_managed_skill_scope(&id_scope, next_scope.clone(), cx);
                    })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_4))
                        .child(
                            button(
                                SharedString::from(format!("ext-skill-preview-{}", skill.id)),
                                "预览/编辑",
                                Some(LucideIcon::FileText),
                                ButtonVariant::Standard,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.open_right_panel_file_preview(md_path.clone(), cx);
                                },
                            )),
                        )
                        .child(
                            button(
                                SharedString::from(format!("ext-skill-del-{}", skill.id)),
                                if armed_delete { "确认" } else { "删除" },
                                Some(LucideIcon::Trash),
                                if armed_delete {
                                    ButtonVariant::Primary
                                } else {
                                    ButtonVariant::QuietDanger
                                },
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if armed_delete {
                                        this.delete_managed_skill_by_id(&id_del, cx);
                                    } else {
                                        this.fm.settings.extensions.confirm_delete =
                                            Some((false, id_del.clone()));
                                        cx.notify();
                                    }
                                },
                            )),
                        ),
                ),
        )
        .into_any_element()
}

fn render_discovered_skill_card(
    idx: usize,
    item: &DiscoveredSkill,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let md_path = item.skill_md_path.clone();
    let dir_path = item.skill_dir.clone();
    let source_app = item.source_app.clone();
    elevated_card(palette)
        .px(px(S_16))
        .py(px(S_12))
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
                        .child(
                            div()
                                .text_size(px(FS_13))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .truncate()
                                .child(item.name.clone()),
                        )
                        .child(Tag::secondary().xsmall().child(item.source_app.clone())),
                )
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .truncate()
                        .child(if item.description.is_empty() {
                            item.skill_dir.clone()
                        } else {
                            item.description.clone()
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S_4))
                .child(
                    button(
                        SharedString::from(format!("ext-skill-disc-preview-{idx}")),
                        "预览",
                        Some(LucideIcon::FileText),
                        ButtonVariant::Subtle,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_right_panel_file_preview(md_path.clone(), cx);
                    })),
                )
                .child(if item.already_managed {
                    Tag::secondary().xsmall().child("已托管").into_any_element()
                } else {
                    button(
                        SharedString::from(format!("ext-skill-disc-import-{idx}")),
                        "导入",
                        Some(LucideIcon::Plus),
                        ButtonVariant::Standard,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.import_discovered_skill_dir(&dir_path, &source_app, cx);
                    }))
                    .into_any_element()
                }),
        )
        .into_any_element()
}

/// 脱敏展示 env / headers 键名与安全值（`${ENV_VAR}` 原样保留，其余为 `••••`）。
fn summarize_secret_keys(transport: &McpTransport) -> Option<String> {
    let pairs = match transport {
        McpTransport::Stdio { env, .. } => env,
        McpTransport::Http { headers, .. } => headers,
    };
    if pairs.is_empty() {
        return None;
    }
    let text = pairs
        .iter()
        .take(3)
        .map(|(k, v)| format!("{k}={}", redact_secret_value(k, v)))
        .collect::<Vec<_>>()
        .join(", ");
    Some(if pairs.len() > 3 {
        format!("{text} 等 {} 项", pairs.len())
    } else {
        text
    })
}

#[cfg(test)]
mod tests {
    use crate::fm_state::FmState;

    #[test]
    fn navigate_to_extensions_creates_and_reuses_workspace_tab() {
        let mut state = FmState::new();
        state.navigate_current("拓展");
        assert_eq!(state.active_tab().path, "拓展");
        assert!(state.active_tab().agent.is_none());
        let count_after_first = state.tabs.len();

        state.navigate_current("主页");
        assert_eq!(state.active_tab().path, "主页");

        state.navigate_current("拓展");
        assert_eq!(state.active_tab().path, "拓展");
        assert_eq!(state.tabs.len(), count_after_first);
    }
}
