//! 新用户引导教程（方案 1：首次启动 3 步轻量向导 + 主页实时进度清单）。

use arcpi_contract::AgentKind;
use gpui::{div, img, prelude::*, px, AnyElement, Context, SharedString};
use gpui_component::tag::Tag;
use gpui_component::Sizable as _;
use serde::{Deserialize, Serialize};

use crate::components::{agent_icon, button, dialog_surface, icon, ButtonSize, ButtonVariant};
use crate::extensions_state::ExtensionsSubTab;
use crate::fm_state::{FmOverlay, FmState, HostKind, SettingsCategory};
use crate::icons::LucideIcon;
use crate::shell::ArcPiShell;
use crate::theme::{
    ArkeTheme, FmPalette, FS_11, FS_12, FS_13, FS_14, FS_15, FW_STRONG, R_4, R_8, R_FULL, S_12,
    S_16, S_2, S_20, S_4, S_6, S_8,
};

const WELCOME_W: f32 = 560.0;
const CARD_RADIUS: f32 = 12.0;

/// 持久化在 `PersistedUiState` 中的新用户引导状态。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OnboardingState {
    pub welcome_completed: bool,
    pub checklist_dismissed: bool,
    pub explored_model_or_panel: bool,
    pub explored_extensions_or_remote: bool,
}

/// 由真实工作台状态计算出的 5 步快速上手进度。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OnboardingProgress {
    pub agent_ready: bool,
    pub project_added: bool,
    pub first_chat_sent: bool,
    pub explored_model_or_panel: bool,
    pub explored_extensions_or_remote: bool,
    pub done_count: usize,
    pub total: usize,
    pub all_done: bool,
}

pub fn compute_onboarding_progress(fm: &FmState) -> OnboardingProgress {
    let wsl_agent_ready = fm.wsl_agent_versions.values().any(|map| {
        map.values().any(|v| {
            let trimmed = v.trim();
            !trimmed.is_empty() && trimmed != "未安装" && trimmed != "检测失败"
        })
    });
    let agent_ready = fm.has_any_verified_local_agent() || wsl_agent_ready;
    let project_added = fm.host_projects.iter().any(|p| !p.archived);
    let first_chat_sent = fm
        .host_projects
        .iter()
        .any(|p| p.sessions.iter().any(|s| !s.archived));
    let explored_model_or_panel = fm.onboarding.explored_model_or_panel;
    let explored_extensions_or_remote = fm.onboarding.explored_extensions_or_remote;

    let done_count = [
        agent_ready,
        project_added,
        first_chat_sent,
        explored_model_or_panel,
        explored_extensions_or_remote,
    ]
    .into_iter()
    .filter(|ok| *ok)
    .count();
    let total = 5;
    OnboardingProgress {
        agent_ready,
        project_added,
        first_chat_sent,
        explored_model_or_panel,
        explored_extensions_or_remote,
        done_count,
        total,
        all_done: done_count == total,
    }
}

pub fn should_show_home_checklist(fm: &FmState) -> bool {
    !fm.onboarding.checklist_dismissed && !compute_onboarding_progress(fm).all_done
}

pub fn should_auto_open_welcome(fm: &FmState) -> bool {
    !fm.onboarding.welcome_completed
        && !fm.host_projects.iter().any(|p| !p.archived)
        && !fm.host_projects.iter().any(|p| !p.sessions.is_empty())
}

/// 老用户（已有项目或历史会话）自动标记跳过首启向导，避免打扰。
pub fn apply_veteran_skip_if_needed(fm: &mut FmState) {
    if !fm.onboarding.welcome_completed
        && (fm.host_projects.iter().any(|p| !p.archived)
            || fm.host_projects.iter().any(|p| !p.sessions.is_empty()))
    {
        fm.onboarding.welcome_completed = true;
    }
}

/// 第一层：首次启动 3 步轻量欢迎向导弹窗。
pub(crate) fn render_welcome_modal(
    fm: &FmState,
    step: u8,
    theme: ArkeTheme,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let step = step.min(2);
    let (step_title, step_sub) = match step {
        0 => (
            "欢迎使用 ArcPi · 检查编码 Agent",
            "至少就绪一个本地 CLI 后即可发起对话",
        ),
        1 => (
            "添加第一个项目目录",
            "支持 Windows 本机文件夹与 WSL Linux 项目",
        ),
        _ => (
            "挑选一套顺眼的界面主题",
            "点击色卡可实时预览，随时可在设置切换",
        ),
    };

    let dots = div()
        .flex()
        .items_center()
        .gap(px(S_4))
        .children((0u8..3).map(|i| {
            let active = i == step;
            div()
                .h(px(6.0))
                .w(px(if active { 18.0 } else { 6.0 }))
                .rounded(px(R_FULL))
                .bg(if active {
                    palette.signal()
                } else {
                    palette.line_strong()
                })
        }));

    let header = div()
        .w_full()
        .flex()
        .items_start()
        .justify_between()
        .gap(px(S_12))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S_12))
                .child(img("brand/arcpi-mark.svg").w(px(32.0)).h(px(32.0)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .child(
                            div()
                                .text_size(px(FS_15))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child(step_title),
                        )
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .child(step_sub),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S_8))
                .child(dots)
                .child(
                    button(
                        "onb-close-x",
                        "",
                        Some(LucideIcon::X),
                        ButtonVariant::Subtle,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.onboarding.welcome_completed = true;
                        this.fm.overlay = None;
                        this.fm.menu_anchor = None;
                        this.persist_ui_state_if_dirty();
                        cx.notify();
                    })),
                ),
        );

    let body: AnyElement = match step {
        0 => render_step_agents(fm, palette, cx),
        1 => render_step_project(fm, palette, cx),
        _ => render_step_theme(theme, palette, cx),
    };

    let footer = div()
        .w_full()
        .pt(px(S_12))
        .border_t_1()
        .border_color(palette.line())
        .flex()
        .items_center()
        .justify_between()
        .child(
            button(
                "onb-skip",
                "跳过引导",
                None,
                ButtonVariant::Subtle,
                ButtonSize::Small,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.fm.onboarding.welcome_completed = true;
                this.fm.overlay = None;
                this.fm.menu_anchor = None;
                this.persist_ui_state_if_dirty();
                cx.notify();
            })),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S_8))
                .when(step > 0, |el| {
                    let prev = step - 1;
                    el.child(
                        button(
                            "onb-prev",
                            "上一步",
                            None,
                            ButtonVariant::Standard,
                            ButtonSize::Small,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.overlay = Some(FmOverlay::OnboardingWelcome { step: prev });
                            cx.notify();
                        })),
                    )
                })
                .child(if step < 2 {
                    let next = step + 1;
                    button(
                        "onb-next",
                        "下一步",
                        Some(LucideIcon::ChevronRight),
                        ButtonVariant::Primary,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.fm.overlay = Some(FmOverlay::OnboardingWelcome { step: next });
                        cx.notify();
                    }))
                    .into_any_element()
                } else {
                    button(
                        "onb-finish",
                        "开始使用",
                        Some(LucideIcon::SquareCheck),
                        ButtonVariant::Primary,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.onboarding.welcome_completed = true;
                        this.fm.overlay = None;
                        this.fm.menu_anchor = None;
                        if this.fm.active_tab().agent.is_none() {
                            this.fm.navigate_current("主页");
                        }
                        this.persist_ui_state_if_dirty();
                        cx.notify();
                    }))
                    .into_any_element()
                }),
        );

    dialog_surface(WELCOME_W, palette)
        .p(px(S_20))
        .gap(px(S_16))
        .child(header)
        .child(body)
        .child(footer)
        .into_any_element()
}

fn render_step_agents(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let probing_all = fm.probing_all_profiles;
    let rows = [
        (AgentKind::Claude, "Claude Code"),
        (AgentKind::Codex, "Codex"),
        (AgentKind::Pi, "Pi"),
    ]
    .into_iter()
    .map(|(kind, label)| {
        let profile = fm.profiles.iter().find(|p| p.kind == kind);
        let version = profile
            .and_then(|p| p.detected_version.as_deref())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(ToOwned::to_owned);
        let profile_id = profile.map(|p| p.id.clone());
        let ready = version.is_some();

        div()
            .w_full()
            .px(px(S_12))
            .py(px(S_12))
            .rounded(px(R_8))
            .bg(palette.card())
            .border_1()
            .border_color(palette.line())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(S_12))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(S_12))
                    .child(agent_icon(label, 20.0, palette))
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
                                    .child(label),
                            )
                            .child(
                                div()
                                    .text_size(px(FS_12))
                                    .text_color(if ready {
                                        palette.success
                                    } else {
                                        palette.text_subtle()
                                    })
                                    .child(version.unwrap_or_else(|| "未检测到".to_owned())),
                            ),
                    ),
            )
            .child(if ready {
                Tag::success().small().child("已就绪").into_any_element()
            } else {
                button(
                    SharedString::from(format!("onb-install-{label}")),
                    "安装引导",
                    Some(LucideIcon::Terminal),
                    ButtonVariant::Standard,
                    ButtonSize::Small,
                    palette,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_agent_install_guide(kind, profile_id.clone(), None, cx);
                }))
                .into_any_element()
            })
            .into_any_element()
    });

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(S_8))
        .child(
            div().flex().justify_end().child(
                button(
                    "onb-probe-all",
                    if probing_all {
                        "检测中…"
                    } else {
                        "重新检测"
                    },
                    Some(LucideIcon::RefreshCw),
                    ButtonVariant::Subtle,
                    ButtonSize::Small,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.probe_all_profiles(cx);
                })),
            ),
        )
        .children(rows)
        .into_any_element()
}

fn render_step_project(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let added: Vec<String> = fm
        .host_projects
        .iter()
        .filter(|p| !p.archived)
        .take(4)
        .map(|p| p.name.clone())
        .collect();

    let pick_card = |id: &'static str,
                     os: arcpi_kit::OsBrandIcon,
                     title: &'static str,
                     subtitle: &'static str,
                     host: HostKind| {
        let wash = palette.wash();
        div()
            .id(id)
            .flex_1()
            .min_w_0()
            .p(px(S_16))
            .rounded(px(CARD_RADIUS))
            .bg(palette.card())
            .border_1()
            .border_color(palette.line())
            .flex()
            .flex_col()
            .gap(px(S_8))
            .cursor_pointer()
            .hover(move |s| s.bg(wash))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_project_picker(host, cx);
            }))
            .child(arcpi_kit::components::os_icon(os, 22.0))
            .child(
                div()
                    .text_size(px(FS_14))
                    .font_weight(FW_STRONG)
                    .text_color(palette.text())
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(FS_12))
                    .text_color(palette.text_subtle())
                    .child(subtitle),
            )
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(S_12))
        .child(
            div()
                .w_full()
                .flex()
                .gap(px(S_12))
                .child(pick_card(
                    "onb-pick-pc",
                    arcpi_kit::OsBrandIcon::Windows,
                    "Windows 本机项目",
                    "选择本地工作区文件夹",
                    HostKind::ThisPc,
                ))
                .child(pick_card(
                    "onb-pick-wsl",
                    arcpi_kit::OsBrandIcon::Linux,
                    "WSL 项目",
                    "选择 Linux 发行版内目录",
                    HostKind::Wsl,
                )),
        )
        .when(!added.is_empty(), |el| {
            el.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(S_6))
                    .child(
                        div()
                            .text_size(px(FS_12))
                            .text_color(palette.text_muted())
                            .child("已添加："),
                    )
                    .children(
                        added
                            .into_iter()
                            .map(|name| Tag::success().small().child(name)),
                    ),
            )
        })
        .into_any_element()
}

fn render_step_theme(
    theme: ArkeTheme,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let swatch = |color: gpui::Rgba, width: f32| {
        div()
            .h(px(12.0))
            .w(px(width))
            .rounded(px(R_4))
            .bg(color)
            .border_1()
            .border_color(palette.line())
    };
    let cards = ArkeTheme::ALL.into_iter().map(|t| {
        let preview = FmPalette::for_arke_theme(t);
        let selected = theme == t;
        div()
            .id(SharedString::from(format!("onb-theme-{}", t.label())))
            .w(px(164.0))
            .p(px(S_8))
            .rounded(px(R_8))
            .border_1()
            .border_color(if selected {
                palette.signal_line()
            } else {
                palette.line()
            })
            .bg(if selected {
                palette.signal_wash()
            } else {
                palette.card()
            })
            .flex()
            .flex_col()
            .gap(px(S_6))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_arke_theme_pub(t, cx);
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(S_2))
                    .child(swatch(preview.frame(), 32.0))
                    .child(swatch(preview.surface(), 32.0))
                    .child(swatch(preview.overlay(), 26.0))
                    .child(swatch(preview.signal(), 18.0)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(FS_12))
                            .font_weight(FW_STRONG)
                            .text_color(palette.text())
                            .child(t.label()),
                    )
                    .when(selected, |el| {
                        el.child(icon(LucideIcon::SquareCheck, 13.0, palette.signal()))
                    }),
            )
    });

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(S_12))
        .child(div().flex().flex_wrap().gap(px(S_8)).children(cards))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(S_6))
                .child(Tag::secondary().small().child("@ 提及文件"))
                .child(Tag::secondary().small().child("/ 快捷命令"))
                .child(Tag::secondary().small().child("Ctrl+Shift+P 命令面板")),
        )
        .into_any_element()
}

/// 第二层：主页「快速上手」实时进度清单卡片（全完成或收起后隐藏）。
pub(crate) fn render_home_checklist_card(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> Option<AnyElement> {
    let progress = compute_onboarding_progress(fm);
    if fm.onboarding.checklist_dismissed || progress.all_done {
        return None;
    }

    let pct = (progress.done_count as f32 / progress.total as f32).clamp(0.0, 1.0);
    let rows: Vec<AnyElement> = vec![
        checklist_row(
            1,
            progress.agent_ready,
            "就绪一个编码 Agent",
            "检测本机或 WSL 中的 Claude / Codex / Pi",
            "去检测",
            "onb-chk-agent",
            palette,
            cx.listener(|this, _, _, cx| {
                this.fm.open_settings_page();
                this.fm.settings.active = SettingsCategory::Agents;
                this.probe_all_profiles(cx);
                cx.notify();
            }),
        ),
        checklist_row(
            2,
            progress.project_added,
            "添加首个项目目录",
            "支持此电脑与 WSL 发行版路径",
            "添加项目",
            "onb-chk-project",
            palette,
            cx.listener(|this, _, _, cx| {
                this.open_project_picker(HostKind::ThisPc, cx);
            }),
        ),
        checklist_row(
            3,
            progress.first_chat_sent,
            "发出第一条对话",
            "@ 提及文件 · / 快捷命令 · Tab 填入建议",
            "新建对话",
            "onb-chk-chat",
            palette,
            cx.listener(|this, _, _, cx| {
                this.fm.open_new_chat_tab(None);
                this.fm.new_chat.focused = true;
                cx.notify();
            }),
        ),
        checklist_row(
            4,
            progress.explored_model_or_panel,
            "切换模型或打开右侧工作栏",
            "实时切换模型/推理强度，或开启文件·终端·Git",
            "去试试",
            "onb-chk-model",
            palette,
            cx.listener(|this, _, _, cx| {
                this.fm.onboarding.explored_model_or_panel = true;
                this.fm.open_new_chat_tab(None);
                this.fm.overlay = Some(FmOverlay::NewChatModelMenu);
                this.persist_ui_state_if_dirty();
                cx.notify();
            }),
        ),
        checklist_row(
            5,
            progress.explored_extensions_or_remote,
            "探索「拓展」或「多端连接」",
            "管理 MCP / Skills，或接入 WSL 与远程主机",
            "打开拓展",
            "onb-chk-ext",
            palette,
            cx.listener(|this, _, _, cx| {
                this.fm.onboarding.explored_extensions_or_remote = true;
                this.open_extensions_settings(ExtensionsSubTab::Mcp, cx);
                this.persist_ui_state_if_dirty();
            }),
        ),
    ];

    Some(
        div()
            .w_full()
            .max_w(px(880.0))
            .p(px(S_16))
            .rounded(px(CARD_RADIUS))
            .bg(palette.card())
            .border_1()
            .border_color(palette.line())
            .flex()
            .flex_col()
            .gap(px(S_12))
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
                            .child(icon(LucideIcon::Star, 15.0, palette.signal()))
                            .child(
                                div()
                                    .text_size(px(FS_14))
                                    .font_weight(FW_STRONG)
                                    .text_color(palette.text())
                                    .child("快速上手"),
                            )
                            .child(Tag::secondary().xsmall().child(format!(
                                "已完成 {} / {}",
                                progress.done_count, progress.total
                            ))),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(S_6))
                            .child(
                                button(
                                    "onb-reopen-wizard",
                                    "向导",
                                    None,
                                    ButtonVariant::Subtle,
                                    ButtonSize::Small,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.reopen_onboarding(cx);
                                    },
                                )),
                            )
                            .child(
                                button(
                                    "onb-dismiss-checklist",
                                    "收起",
                                    None,
                                    ButtonVariant::Subtle,
                                    ButtonSize::Small,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.fm.onboarding.checklist_dismissed = true;
                                        this.persist_ui_state_if_dirty();
                                        cx.notify();
                                    },
                                )),
                            ),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .h(px(4.0))
                    .rounded(px(R_FULL))
                    .bg(palette.wash())
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(gpui::relative(pct))
                            .rounded(px(R_FULL))
                            .bg(palette.signal()),
                    ),
            )
            .child(div().w_full().flex().flex_col().gap(px(S_4)).children(rows))
            .into_any_element(),
    )
}

#[allow(clippy::too_many_arguments)]
fn checklist_row(
    num: usize,
    done: bool,
    title: &'static str,
    hint: &'static str,
    cta: &'static str,
    id: &'static str,
    palette: &FmPalette,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .w_full()
        .px(px(S_8))
        .py(px(S_6))
        .rounded(px(R_8))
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
                .child(if done {
                    div()
                        .size(px(20.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(LucideIcon::SquareCheck, 16.0, palette.success))
                        .into_any_element()
                } else {
                    div()
                        .size(px(20.0))
                        .flex_none()
                        .rounded_full()
                        .bg(palette.wash())
                        .border_1()
                        .border_color(palette.line())
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(FS_11))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text_muted())
                        .child(num.to_string())
                        .into_any_element()
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .child(
                            div()
                                .text_size(px(FS_13))
                                .when(!done, |el| el.font_weight(FW_STRONG))
                                .text_color(if done {
                                    palette.text_subtle()
                                } else {
                                    palette.text()
                                })
                                .truncate()
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(FS_11))
                                .text_color(palette.text_subtle())
                                .truncate()
                                .child(hint),
                        ),
                ),
        )
        .child(if done {
            Tag::secondary().xsmall().child("已完成").into_any_element()
        } else {
            button(
                id,
                cta,
                None,
                ButtonVariant::Standard,
                ButtonSize::Small,
                palette,
            )
            .on_click(on_click)
            .into_any_element()
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn veteran_user_skips_welcome_automatically() {
        let mut fresh = FmState::new();
        fresh.host_projects.clear();
        assert!(should_auto_open_welcome(&fresh));
        apply_veteran_skip_if_needed(&mut fresh);
        assert!(!fresh.onboarding.welcome_completed);

        let mut vet = FmState::new();
        assert!(!should_auto_open_welcome(&vet));
        apply_veteran_skip_if_needed(&mut vet);
        assert!(vet.onboarding.welcome_completed);
    }

    #[test]
    fn onboarding_progress_tracks_live_state_and_hides_when_complete() {
        let mut fm = FmState::new();
        fm.host_projects.clear();
        fm.wsl_agent_versions.clear();
        fm.onboarding = OnboardingState::default();

        let p0 = compute_onboarding_progress(&fm);
        assert_eq!(p0.done_count, 0);
        assert!(!p0.all_done);
        assert!(should_show_home_checklist(&fm));

        fm.wsl_agent_versions
            .entry("Ubuntu".to_owned())
            .or_default()
            .insert("claude".to_owned(), "2.1.0".to_owned());
        fm.add_host_project(HostKind::ThisPc, r"E:\demo".to_owned());
        if let Some(proj) = fm.host_projects.first_mut() {
            proj.sessions.push(crate::fm_state::ProjectSession {
                id: 1,
                title: "first".to_owned(),
                agent: "Claude Code".to_owned(),
                created_rank: 1,
                active_rank: 1,
                pinned: false,
                archived: false,
                db_session_id: None,
            });
        }
        fm.onboarding.explored_model_or_panel = true;
        fm.onboarding.explored_extensions_or_remote = true;

        let p_all = compute_onboarding_progress(&fm);
        assert_eq!(p_all.done_count, 5);
        assert!(p_all.all_done);
        assert!(!should_show_home_checklist(&fm));
    }
}
