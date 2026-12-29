//! 设置页「拓展 · MCP 服务」子标签视图（参考 Kettu）。

use arcpi_contract::{
    redact_secret_value, DiscoveredMcpServer, ManagedMcpServer, McpProbeResult, McpTransport,
    ProjectMcpDecision, ProjectMcpItem, ProjectMcpReport,
};
use gpui::{div, prelude::*, px, AnyElement, Context, SharedString};
use gpui_component::tag::Tag;
use gpui_component::Sizable as _;

use crate::components::{button, ButtonSize, ButtonVariant};
use crate::extensions_state::cycle_target_scope;
use crate::fm_state::FmState;
use crate::icons::LucideIcon;
use crate::settings_page::{setting_row_dyn, settings_group_card, switch};
use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, FS_12, FS_13, FS_14, S_12, S_16, S_2, S_20, S_6, S_8};

pub(crate) fn render_mcp_tab(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let overview = &fm.settings.extensions.mcp;
    let confirm_delete = &fm.settings.extensions.confirm_delete;

    // 1. 受管同步到 Agent CLI 卡片
    let sync_rows: Vec<AnyElement> = overview
        .sync_statuses
        .iter()
        .map(|st| {
            let agent = st.agent;
            let enabled = st.enabled;
            let mut desc = st.config_path.clone();
            if enabled {
                desc.push_str(&format!(" · 已同步 {} 项", st.synced_names.len()));
            }
            if !st.skipped_conflicts.is_empty() {
                desc.push_str(&format!(
                    " · 已跳过冲突：{}",
                    st.skipped_conflicts.join("、")
                ));
            }
            if let Some(err) = &st.last_error {
                desc.push_str(&format!(" · 失败：{err}"));
            }
            setting_row_dyn(
                LucideIcon::Terminal,
                agent.label().into(),
                Some(desc.into()),
                enabled,
                palette,
                switch(
                    format!("ext-mcp-sync-{}", agent.as_key()),
                    format!("同步 MCP 到 {}", agent.label()),
                    enabled,
                    palette,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_agent_mcp_sync(agent, !enabled, cx);
                })),
            )
        })
        .collect();

    // 2. 托管库操作栏与列表
    let toolbar = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_8))
        .child(
            div()
                .text_size(px(FS_13))
                .text_color(palette.text_muted())
                .child(format!("已托管 {} 个服务", overview.servers.len())),
        )
        .child(
            div()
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
        );

    let managed_rows: Vec<AnyElement> = if overview.servers.is_empty() {
        vec![div()
            .w_full()
            .px(px(S_16))
            .py(px(S_16))
            .text_size(px(FS_13))
            .text_color(palette.text_subtle())
            .child("尚未添加托管 MCP 服务，可点击「新增 MCP」、「粘贴 JSON 导入」或从下方「本机其他位置发现」一键导入。")
            .into_any_element()]
    } else {
        let ext_ui = &fm.settings.extensions;
        overview
            .servers
            .iter()
            .map(|srv| {
                let armed = confirm_delete.as_ref() == Some(&(true, srv.id.clone()));
                let is_probing = ext_ui.probing_mcp_ids.contains(&srv.id);
                let probe_res = ext_ui.mcp_probe_results.get(&srv.id);
                render_managed_mcp_row(srv, armed, is_probing, probe_res, palette, cx)
            })
            .collect()
    };

    // 3. 本机其他位置发现卡片（Found elsewhere）
    let discovered_rows: Vec<AnyElement> = if overview.discovered.is_empty() {
        vec![div()
            .w_full()
            .px(px(S_16))
            .py(px(S_16))
            .text_size(px(FS_13))
            .text_color(palette.text_subtle())
            .child("未在 Claude / Codex / Pi / Cursor / VS Code / Windsurf 检测到外部 MCP 配置。")
            .into_any_element()]
    } else {
        overview
            .discovered
            .iter()
            .enumerate()
            .map(|(idx, item)| render_discovered_mcp_row(idx, item, palette, cx))
            .collect()
    };

    div()
        .flex()
        .flex_col()
        .gap(px(S_20))
        .when_some(fm.settings.extensions.project_mcp.as_ref(), |el, report| {
            el.child(render_project_mcp_card(report, palette, cx))
        })
        .child(settings_group_card(
            Some("受管同步到 Agent CLI（写前自动备份，绝不覆盖用户自有条目）"),
            sync_rows,
            palette,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(toolbar)
                .child(settings_group_card(None, managed_rows, palette)),
        )
        .child(settings_group_card(
            Some("本机其他位置发现（只读扫描，点击一键导入托管库）"),
            discovered_rows,
            palette,
        ))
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
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_8))
        .child(
            div()
                .text_size(px(FS_13))
                .text_color(palette.text_muted())
                .truncate()
                .child(format!("当前项目 .mcp.json 审批（{}）", report.config_path)),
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

    div()
        .flex()
        .flex_col()
        .gap(px(S_8))
        .child(header)
        .child(settings_group_card(None, rows, palette))
        .into_any_element()
}

fn render_project_mcp_row(
    idx: usize,
    item: &ProjectMcpItem,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let status_label = match item.decision {
        ProjectMcpDecision::Pending => "待审批",
        ProjectMcpDecision::Allowed => "已允许",
        ProjectMcpDecision::Skipped => "已跳过",
    };
    let allow_name = item.name.clone();
    let allow_digest = item.digest.clone();
    let skip_name = item.name.clone();
    let skip_digest = item.digest.clone();

    div()
        .w_full()
        .min_h(px(58.0))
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

fn render_managed_mcp_row(
    srv: &ManagedMcpServer,
    armed_delete: bool,
    is_probing: bool,
    probe_res: Option<&McpProbeResult>,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let id_toggle = srv.id.clone();
    let id_scope = srv.id.clone();
    let id_del = srv.id.clone();
    let srv_edit = srv.clone();
    let srv_probe = srv.clone();
    let next_scope = cycle_target_scope(&srv.scope);
    let enabled = srv.enabled;
    let secret_summary = summarize_secret_keys(&srv.transport);
    let mut detail = srv.transport.target_summary();
    if let Some(sec) = secret_summary {
        detail.push_str(&format!(" · {sec}"));
    }

    let probe_banner = probe_res.map(|res| {
        let (color, text) = if res.ok {
            let ver = res
                .server_version
                .as_deref()
                .map(|v| format!(" v{v}"))
                .unwrap_or_default();
            let srv_label = res.server_name.as_deref().unwrap_or("已连接");
            let tool_preview = if res.tools.is_empty() {
                "无工具返回".to_owned()
            } else {
                let shown: Vec<&str> = res.tools.iter().take(8).map(|t| t.name.as_str()).collect();
                let extra = res.tools.len().saturating_sub(shown.len());
                if extra > 0 {
                    format!(
                        "{} 个工具：{} 等 +{}",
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
                format!(
                    "探活成功 · {srv_label}{ver} · {} ms · {tool_preview}",
                    res.latency_ms
                ),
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
            .text_size(px(FS_12))
            .text_color(color)
            .truncate()
            .child(text)
    });

    div()
        .w_full()
        .min_h(px(64.0))
        .px(px(S_16))
        .py(px(S_12))
        .flex()
        .flex_col()
        .gap(px(S_6))
        .child(
            div()
                .w_full()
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
                                        .child(srv.name.clone()),
                                )
                                .child(Tag::secondary().xsmall().child(srv.transport.kind_label()))
                                .when_some(srv.source_label.clone(), |el, src| {
                                    el.child(Tag::secondary().xsmall().child(src))
                                }),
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
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(S_6))
                        .child(
                            button(
                                SharedString::from(format!("ext-mcp-probe-{}", srv.id)),
                                if is_probing {
                                    "探测中…"
                                } else {
                                    "探测工具"
                                },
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
                                SharedString::from(format!("ext-mcp-scope-{}", srv.id)),
                                srv.scope.summary_label(),
                                None,
                                ButtonVariant::Subtle,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.update_managed_mcp_scope(
                                        &id_scope,
                                        next_scope.clone(),
                                        cx,
                                    );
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
                                if armed_delete {
                                    "确认删除"
                                } else {
                                    "删除"
                                },
                                Some(LucideIcon::Trash),
                                if armed_delete {
                                    ButtonVariant::Primary
                                } else {
                                    ButtonVariant::Subtle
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
                ),
        )
        .when_some(probe_banner, |el, banner| el.child(banner))
        .into_any_element()
}

fn render_discovered_mcp_row(
    idx: usize,
    item: &DiscoveredMcpServer,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let clone_item = item.clone();
    div()
        .w_full()
        .min_h(px(58.0))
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
