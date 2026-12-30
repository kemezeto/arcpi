//! 设置页「主机作用域切换条」与非本机（WSL / 远程主机）作用域视图（Plan A）。

use arcpi_contract::AgentKind;
use arcpi_host::RemotePeerStatus;
use gpui::{div, prelude::*, px, AnyElement, Context, SharedString};
use gpui_component::tag::Tag;
use gpui_component::Sizable as _;

use crate::components::{agent_icon, button, icon, keycap, ButtonSize, ButtonVariant};
use crate::fm_state::{FmState, SettingsCategory, SettingsHostScope};
use crate::host_registry::{build_host_nodes, HostConnectionStatus, HostFilter};
use crate::icons::LucideIcon;
use crate::settings_page::{setting_row, setting_row_dyn, settings_group_card};
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, UiFont as _, FS_12, FS_14, FW_STRONG, R_8, S_12, S_16, S_2, S_6, S_8,
};

/// 校验并归一化当前设置页的主机作用域；目标 WSL / 远程节点不再存在时回退本机。
pub(crate) fn resolve_host_scope(fm: &FmState) -> SettingsHostScope {
    let nodes = build_host_nodes(fm);
    match &fm.settings.host_scope {
        SettingsHostScope::Local => SettingsHostScope::Local,
        SettingsHostScope::Wsl(distro) => {
            if nodes
                .iter()
                .any(|n| matches!(&n.filter, HostFilter::WslDistro(d) if d == distro))
            {
                SettingsHostScope::Wsl(distro.clone())
            } else {
                SettingsHostScope::Local
            }
        }
        SettingsHostScope::Remote(host_id) => {
            if nodes
                .iter()
                .any(|n| matches!(&n.filter, HostFilter::Remote(id) if id == host_id))
            {
                SettingsHostScope::Remote(host_id.clone())
            } else {
                SettingsHostScope::Local
            }
        }
    }
}

/// 渲染主机环境类设置顶部的横向主机切换胶囊条。
pub(crate) fn render_host_scope_bar(
    fm: &FmState,
    active_scope: &SettingsHostScope,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let nodes = build_host_nodes(fm);
    let wash = palette.wash();
    let text_hi = palette.text();

    let pills = nodes.into_iter().filter_map(|node| {
        let (target_scope, is_remote) = match &node.filter {
            HostFilter::Local => (SettingsHostScope::Local, false),
            HostFilter::WslDistro(d) => (SettingsHostScope::Wsl(d.clone()), false),
            HostFilter::Remote(id) => (SettingsHostScope::Remote(id.clone()), true),
            HostFilter::All | HostFilter::WslAll => return None,
        };
        let active = active_scope == &target_scope;
        let is_online = node.status == HostConnectionStatus::Online;
        let label = node.label;
        let brand = node.brand;
        let pill_id = SharedString::from(format!("st-scope-{}", node.id));
        let click_scope = target_scope;

        Some(
            div()
                .id(pill_id)
                .h(px(28.0))
                .px(px(S_12))
                .rounded(px(R_8 - 2.0))
                .border_1()
                .when(active, |el| {
                    el.border_color(palette.line()).bg(palette.card())
                })
                .flex()
                .items_center()
                .gap(px(S_6))
                .ui_font()
                .text_size(px(FS_12))
                .when(active, |el| el.font_weight(FW_STRONG))
                .text_color(if active {
                    palette.text()
                } else {
                    palette.text_muted()
                })
                .cursor_pointer()
                .when(!active, |el| {
                    el.hover(move |s| s.bg(wash).text_color(text_hi))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.fm.settings.host_scope = click_scope.clone();
                    if let SettingsHostScope::Wsl(distro) = &click_scope {
                        if !this.fm.wsl_agent_versions.contains_key(distro)
                            && !this.fm.wsl_probing_distros.contains(distro)
                        {
                            this.probe_wsl_distro_agents(distro, cx);
                        }
                    }
                    cx.notify();
                }))
                .child(match brand {
                    Some(b) => arcpi_kit::components::os_icon(b, 13.0).into_any_element(),
                    None => icon(
                        LucideIcon::Globe,
                        13.0,
                        if active {
                            palette.text()
                        } else {
                            palette.text_muted()
                        },
                    )
                    .into_any_element(),
                })
                .child(label)
                .when(is_remote, |el| {
                    el.child(
                        div()
                            .size(px(6.0))
                            .flex_none()
                            .rounded_full()
                            .bg(if is_online {
                                palette.success
                            } else {
                                palette.text_disabled()
                            }),
                    )
                })
                .into_any_element(),
        )
    });

    div()
        .w_full()
        .flex()
        .items_center()
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(S_2))
                .p(px(2.0))
                .rounded(px(R_8))
                .bg(palette.wash())
                .border_1()
                .border_color(palette.line())
                .children(pills),
        )
        .into_any_element()
}

/// 渲染非本机（WSL 发行版或远程主机）的独立设置视图。
pub(crate) fn render_scoped_category(
    fm: &FmState,
    cat: SettingsCategory,
    scope: &SettingsHostScope,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    match scope {
        SettingsHostScope::Wsl(distro) => render_wsl_scoped(fm, cat, distro, palette, cx),
        SettingsHostScope::Remote(host_id) => render_remote_scoped(fm, cat, host_id, palette, cx),
        SettingsHostScope::Local => div().into_any_element(),
    }
}

fn render_wsl_scoped(
    fm: &FmState,
    cat: SettingsCategory,
    distro: &str,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    match cat {
        SettingsCategory::Agents => {
            let probing = fm.wsl_probing_distros.contains(distro);
            let distro_for_probe = distro.to_owned();
            let versions = fm.wsl_agent_versions.get(distro);
            let agent_rows: Vec<AnyElement> = [
                (AgentKind::Claude, "claude", "Claude Code"),
                (AgentKind::Codex, "codex", "Codex"),
                (AgentKind::Pi, "pi", "Pi"),
            ]
            .into_iter()
            .map(|(kind, bin, name)| {
                let raw = versions
                    .and_then(|m| m.get(bin))
                    .map(String::as_str)
                    .map(str::trim);
                let (status_text, badge_text, needs_install) = match raw {
                    Some("未安装") => ("未安装".to_owned(), "未安装", true),
                    Some("检测失败") => ("检测失败".to_owned(), "检测失败", true),
                    Some(v) if !v.is_empty() => (v.to_owned(), "已就绪", false),
                    _ => ("未检测".to_owned(), "未检测", true),
                };
                let distro_for_install = distro.to_owned();
                div()
                    .w_full()
                    .min_h(px(64.0))
                    .px(px(S_16))
                    .py(px(S_12))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(S_16))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(S_12))
                            .child(agent_icon(name, 18.0, palette))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(S_2))
                                    .child(
                                        div()
                                            .text_size(px(FS_14))
                                            .text_color(palette.text())
                                            .child(name),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(FS_12))
                                            .text_color(palette.text_subtle())
                                            .child(status_text),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(S_6))
                            .when(needs_install, |el| {
                                el.child(
                                    button(
                                        SharedString::from(format!("wsl-install-{distro}-{bin}")),
                                        "安装",
                                        Some(LucideIcon::Terminal),
                                        ButtonVariant::Primary,
                                        ButtonSize::Small,
                                        palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.open_agent_install_guide(
                                                kind,
                                                None,
                                                Some(distro_for_install.clone()),
                                                cx,
                                            );
                                        },
                                    )),
                                )
                            })
                            .child(keycap(badge_text, palette)),
                    )
                    .into_any_element()
            })
            .collect();

            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(
                    div().flex().justify_end().child(
                        button(
                            SharedString::from(format!("wsl-probe-all-{distro}")),
                            if probing {
                                "检测中…"
                            } else {
                                "全部检测"
                            },
                            Some(LucideIcon::RefreshCw),
                            ButtonVariant::Standard,
                            ButtonSize::Small,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.probe_wsl_distro_agents(&distro_for_probe, cx);
                        })),
                    ),
                )
                .child(settings_group_card(
                    Some("WSL · 智能体"),
                    agent_rows,
                    palette,
                ))
                .into_any_element()
        }
        SettingsCategory::Extensions => settings_group_card(
            Some("WSL · 拓展"),
            vec![
                setting_row(
                    LucideIcon::WorkflowGraph,
                    "MCP 配置",
                    Some("~/.claude.json · ~/.codex/config.toml"),
                    false,
                    palette,
                    keycap("独立于本机", palette),
                ),
                setting_row(
                    LucideIcon::FolderCode,
                    "Skills 目录",
                    Some("~/.claude/skills · ~/.pi/agent/skills"),
                    false,
                    palette,
                    keycap("独立于本机", palette),
                ),
            ],
            palette,
        )
        .into_any_element(),
        SettingsCategory::ModelApi => settings_group_card(
            Some("WSL · 模型与 API"),
            vec![setting_row(
                LucideIcon::KeyRound,
                "环境变量与外部 CLI 鉴权",
                None,
                false,
                palette,
                keycap("独立登录态", palette),
            )],
            palette,
        )
        .into_any_element(),
        SettingsCategory::DevTools => settings_group_card(
            Some("WSL · 开发工具"),
            vec![
                setting_row_dyn(
                    LucideIcon::Terminal,
                    "默认 Shell".into(),
                    Some(SharedString::from(format!("wsl -d {distro}"))),
                    false,
                    palette,
                    keycap("bash / zsh", palette),
                ),
                setting_row(
                    LucideIcon::GitFork,
                    "默认工作区",
                    None,
                    false,
                    palette,
                    keycap("Linux 路径", palette),
                ),
            ],
            palette,
        )
        .into_any_element(),
        SettingsCategory::Permissions => settings_group_card(
            Some("WSL · 默认安全策略"),
            vec![
                setting_row(
                    LucideIcon::Shield,
                    "默认审批模式",
                    None,
                    false,
                    palette,
                    keycap("Manual", palette),
                ),
                setting_row(
                    LucideIcon::KeyRound,
                    "密钥与凭据脱敏",
                    None,
                    false,
                    palette,
                    keycap("已强制启用", palette),
                ),
            ],
            palette,
        )
        .into_any_element(),
        _ => div().into_any_element(),
    }
}

fn render_remote_scoped(
    fm: &FmState,
    cat: SettingsCategory,
    host_id: &str,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let Some(peer) = fm.remote_peers.iter().find(|p| p.record.host_id == host_id) else {
        return div().into_any_element();
    };
    let os_label = match peer.record.os.trim() {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        other if !other.is_empty() => other,
        _ => "远程主机",
    };
    let addr_label = peer
        .connected_addr
        .as_deref()
        .or_else(|| peer.record.addresses.first().map(String::as_str))
        .unwrap_or("—");
    let is_online = peer.status == RemotePeerStatus::Online;
    let status_badge = match peer.status {
        RemotePeerStatus::Online => Tag::success().small().child("在线"),
        RemotePeerStatus::Connecting => Tag::warning().small().child("连接中"),
        RemotePeerStatus::Offline => Tag::secondary().small().child("离线"),
    };
    let host_id_act = peer.record.host_id.clone();
    let conn_controls = div()
        .flex()
        .items_center()
        .gap(px(S_6))
        .child(status_badge)
        .when(peer.status != RemotePeerStatus::Connecting, |el| {
            let label = if is_online { "刷新" } else { "重连" };
            el.child(
                button(
                    SharedString::from(format!("st-scoped-peer-act-{}", peer.record.host_id)),
                    label,
                    Some(LucideIcon::RefreshCw),
                    ButtonVariant::Standard,
                    ButtonSize::Small,
                    palette,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if is_online {
                        this.refresh_remote_peer(&host_id_act, cx);
                    } else {
                        this.connect_remote_peer(&host_id_act, cx);
                    }
                })),
            )
        });
    let (row_icon, row_title, row_badge) = match cat {
        SettingsCategory::Agents => (LucideIcon::Cpu, "远程智能体", "远端宿主管理"),
        SettingsCategory::Extensions => (LucideIcon::WorkflowGraph, "远程拓展", "远端宿主管理"),
        SettingsCategory::ModelApi => (LucideIcon::KeyRound, "远程鉴权与 API", "远端独立鉴权"),
        SettingsCategory::DevTools => (LucideIcon::Terminal, "远程开发工具", "远端环境"),
        SettingsCategory::Permissions => (LucideIcon::Shield, "默认审批模式", "Manual"),
        _ => (LucideIcon::Globe, cat.label(), "远端宿主管理"),
    };
    let peer_desc = format!("{os_label} · {addr_label}");
    let mut rows = vec![
        setting_row_dyn(
            LucideIcon::HardDrive,
            peer.record.name.clone().into(),
            Some(peer_desc.into()),
            is_online,
            palette,
            conn_controls,
        ),
        setting_row(
            row_icon,
            row_title,
            None,
            false,
            palette,
            keycap(row_badge, palette),
        ),
    ];
    if cat == SettingsCategory::Permissions {
        rows.push(setting_row(
            LucideIcon::KeyRound,
            "密钥与凭据脱敏",
            None,
            false,
            palette,
            keycap("已强制启用", palette),
        ));
    }
    settings_group_card(Some(cat.label()), rows, palette).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_scoped_categories_are_separated_from_global() {
        for cat in [
            SettingsCategory::Agents,
            SettingsCategory::Extensions,
            SettingsCategory::ModelApi,
            SettingsCategory::DevTools,
            SettingsCategory::Permissions,
        ] {
            assert!(cat.is_host_scoped(), "{cat:?} should be host-scoped");
        }
        for cat in [
            SettingsCategory::General,
            SettingsCategory::Appearance,
            SettingsCategory::Chat,
            SettingsCategory::Notifications,
            SettingsCategory::Shortcuts,
            SettingsCategory::Account,
            SettingsCategory::Browser,
            SettingsCategory::Remote,
            SettingsCategory::Usage,
            SettingsCategory::Storage,
            SettingsCategory::Updates,
            SettingsCategory::About,
        ] {
            assert!(!cat.is_host_scoped(), "{cat:?} should be global");
        }
    }

    #[test]
    fn resolve_host_scope_validates_wsl_and_remote_and_falls_back_to_local() {
        let mut fm = FmState::new();
        fm.wsl_distros.clear();
        fm.remote_peers.clear();

        fm.settings.host_scope = SettingsHostScope::Local;
        assert_eq!(resolve_host_scope(&fm), SettingsHostScope::Local);

        fm.settings.host_scope = SettingsHostScope::Wsl("Ubuntu".to_owned());
        assert_eq!(resolve_host_scope(&fm), SettingsHostScope::Local);

        fm.wsl_distros.push(arcpi_contract::WslDistroInfo {
            name: "Ubuntu".to_owned(),
            state: arcpi_contract::WslDistroState::Running,
            version: 2,
            is_default: true,
        });
        assert_eq!(
            resolve_host_scope(&fm),
            SettingsHostScope::Wsl("Ubuntu".to_owned())
        );

        fm.settings.host_scope = SettingsHostScope::Remote("peer-1".to_owned());
        assert_eq!(resolve_host_scope(&fm), SettingsHostScope::Local);

        fm.remote_peers.push(arcpi_host::RemotePeerView {
            record: arcpi_host::RemotePeerRecord {
                host_id: "peer-1".to_owned(),
                name: "Lab Mac".to_owned(),
                os: "macos".to_owned(),
                arch: "aarch64".to_owned(),
                public_key: "k".to_owned(),
                addresses: vec!["10.0.0.2:4567".to_owned()],
                relay_url: None,
            },
            status: RemotePeerStatus::Online,
            connected_addr: Some("10.0.0.2:4567".to_owned()),
            last_error: None,
            spaces: Vec::new(),
            sessions: Vec::new(),
            running_sessions: 0,
        });
        assert_eq!(
            resolve_host_scope(&fm),
            SettingsHostScope::Remote("peer-1".to_owned())
        );
    }
}
