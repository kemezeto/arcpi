//! 设置 → 智能体：内置原生 + ACP Agent 目录、一键启用与自定义 ACP 入口（从 `settings_page.rs` 拆出）。

use arcpi_contract::AgentKind;
use gpui::{div, prelude::*, px, AnyElement, Context};

use crate::components::{agent_icon, button, keycap, ButtonSize, ButtonVariant};
use crate::fm_state::FmState;
use crate::icons::LucideIcon;
use crate::settings_page::settings_group_card;
use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, FS_12, FS_14, S_12, S_16, S_2, S_6, S_8};

fn catalog_desc(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Claude => "stream-json 结构化协议 · 默认 Manual 审批",
        AgentKind::Codex => "app-server --stdio JSON-RPC 2.0",
        AgentKind::Pi => "--mode rpc JSONL 协议",
        AgentKind::Gemini => "gemini --acp · Google Gemini CLI",
        AgentKind::OpenCode => "opencode acp · OpenCode CLI",
        AgentKind::Copilot => "copilot --acp · GitHub Copilot CLI",
        AgentKind::Qwen => "qwen --acp · Qwen Code CLI",
        AgentKind::Kimi => "kimi acp · Kimi Code CLI",
        AgentKind::Cursor => "cursor-agent acp · Cursor CLI",
        AgentKind::Codebuddy => "codebuddy --acp · Codebuddy Code CLI",
        AgentKind::Trae => "traecli acp serve · TRAE CLI",
        AgentKind::Acp => "用户自定义可执行文件与参数（stdio JSON-RPC 2.0）",
    }
}

/// 渲染「已支持的编码 Agent 目录」卡片（3 原生 + 8 内置 ACP）。
pub(crate) fn render_supported_agents_catalog(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let active_wsl_distro = fm
        .active_project_path()
        .and_then(|path| arcpi_contract::wsl_target_for_path(&path))
        .map(|(distro, _)| distro);

    let rows: Vec<AnyElement> = AgentKind::CORE_KINDS
        .into_iter()
        .chain(AgentKind::ACP_PRESET_KINDS)
        .map(|kind| {
            let existing = fm.profiles.iter().find(|p| p.kind == kind);
            let existing_id = existing.map(|p| p.id.clone());
            let detected = existing
                .and_then(|p| p.detected_version.as_deref())
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_owned);
            let is_enabled = existing.is_some();
            let probing = existing_id.as_ref().is_some_and(|id| {
                fm.probing_profile.as_ref() == Some(id) || fm.probing_batch_ids.contains(id)
            });
            let name = kind.display_label();
            let desc = match &detected {
                Some(ver) => format!("{} · 已检测到 {ver}", catalog_desc(kind)),
                None if is_enabled => format!("{} · 已启用（未检测版本）", catalog_desc(kind)),
                None => catalog_desc(kind).to_owned(),
            };
            let key = kind.as_str();
            let install_wsl = active_wsl_distro.clone();
            let install_id = existing_id.clone();

            div()
                .w_full()
                .min_h(px(60.0))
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
                        .items_center()
                        .gap(px(S_12))
                        .child(agent_icon(name, 18.0, palette))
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
                                                .text_size(px(FS_14))
                                                .text_color(palette.text())
                                                .child(name),
                                        )
                                        .child(keycap(kind.protocol_badge(), palette)),
                                )
                                .child(
                                    div()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .truncate()
                                        .child(desc),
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
                                format!("agent-cat-install-{key}"),
                                "安装引导",
                                None,
                                ButtonVariant::Quiet,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.open_agent_install_guide(
                                        kind,
                                        install_id.clone(),
                                        install_wsl.clone(),
                                        cx,
                                    );
                                },
                            )),
                        )
                        .when_some(existing_id, |el, probe_id| {
                            el.child(
                                button(
                                    format!("agent-cat-probe-{key}"),
                                    if probing { "检测中…" } else { "检测" },
                                    None,
                                    ButtonVariant::Standard,
                                    ButtonSize::Small,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.probe_profile(probe_id.clone(), cx);
                                    },
                                )),
                            )
                        })
                        .when(!is_enabled, |el| {
                            el.child(
                                button(
                                    format!("agent-cat-enable-{key}"),
                                    "启用",
                                    Some(LucideIcon::Plus),
                                    ButtonVariant::Primary,
                                    ButtonSize::Small,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.enable_builtin_agent(kind, cx);
                                    },
                                )),
                            )
                        }),
                )
                .into_any_element()
        })
        .collect();

    settings_group_card(Some("已支持的编码 Agent 目录（原生 + ACP）"), rows, palette)
        .into_any_element()
}
