//! 新用户 Agent 检测与引导安装界面（新建对话页空态引导卡、透明确认弹窗与缺失 CLI 提示条）。

use arcpi_contract::{agent_install_guide, AgentInstallEnv, AgentKind, InstallDepKind, ProfileId};
use gpui::{div, prelude::*, px, AnyElement, ClipboardItem, Context, SharedString};

use crate::components::{button, card, dialog_surface, icon, ButtonSize, ButtonVariant};
use crate::fm_state::{
    AgentInstallModalState, FmOverlay, FmState, InstallDepStatus, MissingCliContext, ToastNotice,
};
use crate::icons::LucideIcon;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, FS_12, FS_13, FS_14, FS_15, FW_STRONG, R_8, S_12, S_16, S_2, S_20, S_4, S_6, S_8,
};

fn dep_state_key(dep: InstallDepKind, wsl_distro: Option<&str>) -> String {
    match wsl_distro {
        Some(distro) => format!("wsl:{distro}:{}", dep.key()),
        None => format!("local:{}", dep.key()),
    }
}

fn find_profile_for_kind(
    fm: &FmState,
    kind: AgentKind,
    preferred: Option<&ProfileId>,
) -> Option<arcpi_core::AgentProfileRecord> {
    if let Some(id) = preferred {
        if let Some(found) = fm.profiles.iter().find(|p| &p.id == id) {
            return Some(found.clone());
        }
    }
    fm.profiles.iter().find(|p| p.kind == kind).cloned()
}

fn agent_short_desc(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Claude => "Anthropic 官方 · 流式思考 / 工具审批 / 子 Agent",
        AgentKind::Codex => "OpenAI 官方 · app-server 协议 / 实时模型切换",
        AgentKind::Pi => "轻量可扩展 · RPC 协议直连 / 多模型配置",
        AgentKind::Gemini => "Google Gemini CLI · ACP 协议（gemini --acp）",
        AgentKind::OpenCode => "OpenCode CLI · ACP 协议（opencode acp）",
        AgentKind::Copilot => "GitHub Copilot CLI · ACP 协议（copilot --acp）",
        AgentKind::Qwen => "Qwen Code CLI · ACP 协议（qwen --acp）",
        AgentKind::Kimi => "Kimi Code CLI · ACP 协议（kimi acp）",
        AgentKind::Cursor => "Cursor CLI · ACP 协议（cursor-agent acp）",
        AgentKind::Codebuddy => "Codebuddy Code CLI · ACP 协议（codebuddy --acp）",
        AgentKind::Trae => "TRAE CLI · ACP 协议（traecli acp serve）",
        AgentKind::Acp => "自定义 ACP CLI · stdio JSON-RPC 2.0 协议",
    }
}

/// 新建对话页居中输入托盘下方的空态引导卡。
pub fn render_new_chat_install_guide_card(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let rows: Vec<AnyElement> = [AgentKind::Claude, AgentKind::Codex, AgentKind::Pi]
        .into_iter()
        .map(|kind| {
            let profile = find_profile_for_kind(fm, kind, None);
            let profile_id = profile.as_ref().map(|p| p.id.clone());
            let edit_profile = profile.clone();
            let status_text = match profile.as_ref().and_then(|p| p.detected_version.as_deref()) {
                Some(ver) => format!("已检测到 {ver}"),
                None => "未检测到".to_owned(),
            };
            let key = kind.as_str();
            div()
                .w_full()
                .px(px(S_12))
                .py(px(S_8))
                .rounded(px(R_8))
                .bg(palette.wash())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_12))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(S_12))
                        .child(crate::components::agent_icon(
                            kind.display_label(),
                            18.0,
                            palette,
                        ))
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
                                        .gap(px(S_8))
                                        .child(
                                            div()
                                                .text_size(px(FS_13))
                                                .font_weight(FW_STRONG)
                                                .text_color(palette.text())
                                                .child(kind.display_label()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(FS_12))
                                                .text_color(palette.text_subtle())
                                                .child(status_text),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .truncate()
                                        .child(agent_short_desc(kind)),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(S_6))
                        .child(
                            button(
                                format!("nc-guide-path-{key}"),
                                "指定路径",
                                None,
                                ButtonVariant::Quiet,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.fm.open_profile_editor(edit_profile.as_ref());
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            button(
                                format!("nc-guide-install-{key}"),
                                "安装",
                                None,
                                ButtonVariant::Standard,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.open_agent_install_guide(
                                        kind,
                                        profile_id.clone(),
                                        None,
                                        cx,
                                    );
                                },
                            )),
                        ),
                )
                .into_any_element()
        })
        .collect();

    let probing_all = fm.probing_all_profiles;
    card(palette)
        .w_full()
        .p(px(S_16))
        .flex()
        .flex_col()
        .gap(px(S_12))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_2))
                .child(
                    div()
                        .text_size(px(FS_14))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child("开始前：安装至少一个编码 Agent"),
                )
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child("ArcPi 复用本机 CLI 登录态，不保存 API Key；安装后点击重新检测即可开始。"),
                ),
        )
        .child(div().flex().flex_col().gap(px(S_6)).children(rows))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_8))
                .child(
                    button(
                        "nc-guide-redetect",
                        if probing_all {
                            "检测中…"
                        } else {
                            "全部重新检测"
                        },
                        Some(LucideIcon::RefreshCw),
                        ButtonVariant::Standard,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        if !this.fm.probing_all_profiles {
                            this.probe_all_profiles(cx);
                        }
                    })),
                )
                .child(
                    button(
                        "nc-guide-dismiss",
                        "稍后再说",
                        None,
                        ButtonVariant::Quiet,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.install_guide_dismissed = true;
                        cx.notify();
                    })),
                ),
        )
        .into_any_element()
}

/// 透明可控的 Agent 安装确认弹窗（先看清白名单命令与依赖检查结果，再交由内置终端执行）。
pub fn render_agent_install_modal(
    fm: &FmState,
    state: &AgentInstallModalState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let env = if state.wsl_distro.is_some() {
        AgentInstallEnv::Wsl
    } else {
        AgentInstallEnv::Windows
    };
    let guide = agent_install_guide(state.kind, env);
    let selected_route = guide
        .routes
        .iter()
        .find(|r| r.id == state.selected_route_id)
        .or_else(|| guide.routes.iter().find(|r| r.recommended))
        .or_else(|| guide.routes.first())
        .copied();

    let title = match state.wsl_distro.as_deref() {
        Some(distro) => format!("在 WSL ({distro}) 中安装 {}", state.kind.display_label()),
        None => format!("安装 {}", state.kind.display_label()),
    };
    let env_label = match state.wsl_distro.as_deref() {
        Some(distro) => format!("WSL · {distro}"),
        None => "本机 Windows".to_owned(),
    };

    let route_cards: Vec<AnyElement> = guide
        .routes
        .iter()
        .map(|route| {
            let is_selected = selected_route.is_some_and(|r| r.id == route.id);
            let route_id = route.id.to_owned();
            div()
                .id(SharedString::from(format!("aig-route-{}", route.id)))
                .w_full()
                .px(px(S_12))
                .py(px(S_8))
                .rounded(px(R_8))
                .bg(if is_selected {
                    palette.signal_wash()
                } else {
                    palette.wash()
                })
                .border_1()
                .border_color(if is_selected {
                    palette.signal_line()
                } else {
                    palette.line()
                })
                .flex()
                .flex_col()
                .gap(px(S_2))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(FmOverlay::AgentInstallModal(modal)) = &mut this.fm.overlay {
                        modal.selected_route_id = route_id.clone();
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .child(
                            div()
                                .text_size(px(FS_13))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child(route.label),
                        )
                        .when(route.recommended, |el| {
                            el.child(
                                div()
                                    .px(px(S_6))
                                    .py(px(1.0))
                                    .rounded(px(R_8))
                                    .bg(palette.signal_wash())
                                    .text_size(px(FS_12))
                                    .text_color(palette.signal())
                                    .child("推荐"),
                            )
                        }),
                )
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child(format!("目标位置：{}", route.target_hint)),
                )
                .into_any_element()
        })
        .collect();

    let mut missing_deps = false;
    let mut checking_deps = false;
    let dep_rows: Vec<AnyElement> = selected_route
        .map(|route| {
            route
                .deps
                .iter()
                .map(|dep| {
                    let key = dep_state_key(*dep, state.wsl_distro.as_deref());
                    let (status_label, status_color) = match fm.install_dep_probes.get(&key) {
                        Some(InstallDepStatus::Available(ver)) => {
                            (format!("已就绪（{ver}）"), palette.success)
                        }
                        Some(InstallDepStatus::Missing) => {
                            missing_deps = true;
                            ("未检测到".to_owned(), palette.danger)
                        }
                        Some(InstallDepStatus::Checking) | None => {
                            checking_deps = true;
                            ("检测中…".to_owned(), palette.text_subtle())
                        }
                    };
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(FS_12))
                        .child(
                            div()
                                .text_color(palette.text_muted())
                                .child(dep.display_label()),
                        )
                        .child(div().text_color(status_color).child(status_label))
                        .into_any_element()
                })
                .collect()
        })
        .unwrap_or_default();

    let command_text = selected_route.map(|r| r.command).unwrap_or("");
    let copy_cmd = command_text.to_owned();
    let docs_url = guide.docs_url;
    let edit_profile = find_profile_for_kind(fm, state.kind, state.profile_id.as_ref());
    let recheck_kind = state.kind;
    let recheck_profile_id = edit_profile.as_ref().map(|p| p.id.clone());
    let recheck_wsl = state.wsl_distro.clone();
    let run_kind = state.kind;
    let run_route_id = selected_route.map(|r| r.id.to_owned()).unwrap_or_default();
    let run_wsl = state.wsl_distro.clone();
    let can_run_in_terminal = selected_route.is_some() && !missing_deps;

    dialog_surface(540.0, palette)
        .p(px(S_20))
        .gap(px(S_12))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_8))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .child(crate::components::agent_icon(
                            state.kind.display_label(),
                            20.0,
                            palette,
                        ))
                        .child(
                            div()
                                .text_size(px(FS_15))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child(title),
                        ),
                )
                .child(
                    div()
                        .px(px(S_8))
                        .py(px(S_2))
                        .rounded(px(R_8))
                        .bg(palette.wash())
                        .text_size(px(FS_12))
                        .text_color(palette.text_muted())
                        .child(env_label),
                ),
        )
        .child(
            div()
                .text_size(px(FS_13))
                .text_color(palette.text_muted())
                .child(guide.summary),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_6))
                .child(
                    div()
                        .text_size(px(FS_12))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text_subtle())
                        .child("安装方式（白名单）"),
                )
                .children(route_cards),
        )
        .when(!dep_rows.is_empty(), |el| {
            el.child(
                div()
                    .w_full()
                    .px(px(S_12))
                    .py(px(S_8))
                    .rounded(px(R_8))
                    .bg(palette.wash())
                    .flex()
                    .flex_col()
                    .gap(px(S_4))
                    .child(
                        div()
                            .text_size(px(FS_12))
                            .font_weight(FW_STRONG)
                            .text_color(palette.text_subtle())
                            .child("前置依赖检查"),
                    )
                    .children(dep_rows),
            )
        })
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
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text_subtle())
                                .child("将执行的完整命令（只读预览）"),
                        )
                        .child(
                            button(
                                "aig-copy-cmd",
                                "复制命令",
                                Some(LucideIcon::Copy),
                                ButtonVariant::Quiet,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy_cmd.clone()));
                                this.fm.toast = Some(ToastNotice {
                                    message: "已复制安装命令到剪贴板".to_owned(),
                                    can_undo: false,
                                });
                                cx.notify();
                            })),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .px(px(S_12))
                        .py(px(S_8))
                        .rounded(px(R_8))
                        .bg(palette.card())
                        .border_1()
                        .border_color(palette.line())
                        .text_size(px(FS_12))
                        .text_color(palette.text())
                        .child(command_text),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_4))
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child(format!(
                            "完成后请在终端运行 `{}` 完成登录，再点击“重新检测”。ArcPi 不读取或保存任何 API Key。",
                            guide.login_command
                        )),
                )
                .when_some(guide.note, |el, note| {
                    el.child(
                        div()
                            .text_size(px(FS_12))
                            .text_color(palette.warning)
                            .child(note),
                    )
                })
                .when(missing_deps, |el| {
                    el.child(
                        div()
                            .text_size(px(FS_12))
                            .text_color(palette.danger)
                            .child("检测到前置依赖缺失，请先安装对应工具或复制命令手动执行。"),
                    )
                })
                .when(!missing_deps && checking_deps, |el| {
                    el.child(
                        div()
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child("正在检查前置依赖…"),
                    )
                }),
        )
        .child(
            div()
                .w_full()
                .pt(px(S_4))
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(S_8))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_6))
                        .child(
                            button(
                                "aig-docs",
                                "官方文档",
                                Some(LucideIcon::Globe),
                                ButtonVariant::Quiet,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_external_url(docs_url, cx);
                            })),
                        )
                        .child(
                            button(
                                "aig-pick-path",
                                "指定已有路径",
                                None,
                                ButtonVariant::Quiet,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.fm.open_profile_editor(edit_profile.as_ref());
                                cx.notify();
                            })),
                        )
                        .child(
                            button(
                                "aig-redetect",
                                "重新检测",
                                Some(LucideIcon::RefreshCw),
                                ButtonVariant::Quiet,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.probe_install_deps_for(
                                    recheck_kind,
                                    recheck_wsl.as_deref(),
                                    cx,
                                );
                                if let Some(distro) = recheck_wsl.as_deref() {
                                    this.probe_wsl_distro_agents(distro, cx);
                                } else if let Some(pid) = recheck_profile_id.clone() {
                                    this.probe_profile(pid, cx);
                                } else {
                                    this.probe_all_profiles(cx);
                                }
                            })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .child(
                            button(
                                "aig-close",
                                "关闭",
                                None,
                                ButtonVariant::Standard,
                                ButtonSize::Regular,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.overlay = None;
                                cx.notify();
                            })),
                        )
                        .child(
                            button(
                                "aig-run-terminal",
                                "在内置终端中安装",
                                Some(LucideIcon::Terminal),
                                ButtonVariant::Primary,
                                ButtonSize::Regular,
                                palette,
                            )
                            .opacity(if can_run_in_terminal { 1.0 } else { 0.45 })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !can_run_in_terminal {
                                    this.fm.toast = Some(ToastNotice {
                                        message: "前置依赖缺失，无法自动运行安装命令".to_owned(),
                                        can_undo: false,
                                    });
                                    cx.notify();
                                    return;
                                }
                                this.run_agent_install_in_terminal(
                                    run_kind,
                                    &run_route_id,
                                    run_wsl.clone(),
                                    cx,
                                );
                            })),
                        ),
                ),
        )
        .into_any_element()
}

/// 对话页遇到 `ProfileExecNotFound` 时展示的缺失 CLI 引导条。
pub fn render_missing_cli_banner(
    fm: &FmState,
    tab_key: &str,
    missing: &MissingCliContext,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let kind = missing.kind;
    let profile_id = missing.profile_id.clone();
    let wsl_distro = missing.wsl_distro.clone();
    let edit_profile = find_profile_for_kind(fm, kind, missing.profile_id.as_ref());
    let env_hint = match missing.wsl_distro.as_deref() {
        Some(distro) => format!("WSL ({distro}) 内未检测到 {}", kind.display_label()),
        None => format!("本机未检测到 {}", kind.display_label()),
    };
    let banner_id = format!("missing-cli-banner-{tab_key}");
    div()
        .id(SharedString::from(banner_id))
        .w_full()
        .flex_none()
        .px(px(S_16))
        .py(px(S_8))
        .bg(palette.wash())
        .border_t_1()
        .border_color(palette.line())
        .flex()
        .flex_wrap()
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
                .child(icon(LucideIcon::Info, 15.0, palette.danger))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(FS_12))
                        .text_color(palette.text())
                        .truncate()
                        .child(format!("{env_hint}：{}", missing.error)),
                ),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(S_6))
                .child(
                    button(
                        "missing-cli-edit-path",
                        "修改路径",
                        None,
                        ButtonVariant::Standard,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.fm.open_profile_editor(edit_profile.as_ref());
                        cx.notify();
                    })),
                )
                .child(
                    button(
                        "missing-cli-install",
                        format!("安装 {}", kind.display_label()),
                        Some(LucideIcon::Terminal),
                        ButtonVariant::Primary,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_agent_install_guide(
                            kind,
                            profile_id.clone(),
                            wsl_distro.clone(),
                            cx,
                        );
                    })),
                ),
        )
        .into_any_element()
}
