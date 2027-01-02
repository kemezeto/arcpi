mod model_menu;

pub(crate) use model_menu::render_model_menu;

use gpui::{canvas, div, prelude::*, px, AnyElement, Context, SharedString, Window};

use crate::components::blinking_caret;
use crate::components::{icon, menu_row, menu_surface, ModelChip};
use crate::fm_state::{ApprovalMode, EffortLevel, FmState, HostKind, ToastNotice};
use crate::fm_views::render_folder_icon;
use crate::icons::LucideIcon;
use crate::input::render_field_text_content;
use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, FS_11, FS_12, FS_13, FW_STRONG, R_8, S_12, S_2, S_4, S_6, S_8};

pub(super) fn close_overlay(this: &mut ArcPiShell) {
    this.fm.overlay = None;
    this.fm.menu_anchor = None;
    this.fm.model_menu_highlight = None;
    this.fm.model_menu_query.clear();
    this.fm.new_chat.project_search_focused = false;
}

type AttachMenuPick = Box<dyn Fn(&mut ArcPiShell, &mut Context<ArcPiShell>) + 'static>;

/// 图 1：左下角「+」按钮附加菜单弹窗。
pub(crate) fn render_attach_menu(palette: &FmPalette, cx: &mut Context<ArcPiShell>) -> AnyElement {
    let row = |id: &'static str,
               glyph: LucideIcon,
               label: &'static str,
               hint: Option<&'static str>,
               disabled: bool,
               on_pick: AttachMenuPick| {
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
                        on_pick(this, cx);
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

    menu_surface(268.0, palette)
        .child(row(
            "nc-att-file",
            LucideIcon::FileText,
            "添加文件或照片...",
            Some("Ctrl+U"),
            false,
            Box::new(|this, cx| {
                this.open_composer_attachment_picker(false, cx);
            }),
        ))
        .child(row(
            "nc-att-folder",
            LucideIcon::FolderPlus,
            "添加文件夹...",
            None,
            false,
            Box::new(|this, cx| {
                this.open_composer_attachment_picker(true, cx);
            }),
        ))
        .child(div().h(px(1.0)).mx(px(S_6)).my(px(S_4)).bg(palette.line()))
        .child(row(
            "nc-att-mention",
            LucideIcon::Info,
            "提及文件",
            Some("@"),
            false,
            Box::new(|this, _cx| {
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
            Box::new(|this, _cx| {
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
    let in_active_chat = fm.active_tab().kind == crate::fm_state::TabKind::Workspace
        && fm.active_tab().agent.is_some();
    let active_tab_key = fm.active_tab().chat_key().to_owned();
    let active_thread = fm.chat_threads.get(&active_tab_key);
    let current = if in_active_chat {
        active_thread
            .and_then(|thread| thread.config_permission.or(thread.launch_permission))
            .map(ApprovalMode::from_permission)
            .unwrap_or(fm.new_chat.approval)
    } else {
        fm.new_chat.approval
    };
    let agent_name = if in_active_chat {
        active_thread
            .map(|thread| thread.agent_label.clone())
            .unwrap_or_else(|| fm.new_chat.agent.clone())
    } else {
        fm.new_chat.agent.clone()
    };
    let key_for_click = active_tab_key.clone();
    let can_switch_permission = arcpi_contract::AgentKind::from_label(&agent_name)
        .capabilities()
        .supports_permission_switch;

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
        let key_for_click = key_for_click.clone();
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
                let active_chat = this.fm.active_tab().kind == crate::fm_state::TabKind::Workspace
                    && this.fm.active_tab().agent.is_some();
                if active_chat {
                    if can_switch_permission {
                        this.switch_active_permission_mode(
                            &key_for_click,
                            mode.to_permission(),
                            cx,
                        );
                    } else {
                        this.fm.toast = Some(ToastNotice {
                            message: "当前 Agent 不支持运行时切换权限模式".to_owned(),
                            can_undo: false,
                        });
                    }
                } else {
                    this.fm.new_chat.approval = mode;
                }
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
            .when(selected, |el| {
                el.child(
                    div()
                        .pt(px(2.0))
                        .text_size(px(FS_12))
                        .text_color(palette.text())
                        .child("✓"),
                )
            })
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
    let kind = AgentKind::from_label(&fm.new_chat.agent);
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
                } else {
                    let kind = AgentKind::from_label(&this.fm.new_chat.agent);
                    let cached = this.fm.models_for_agent(kind);
                    this.fm.new_chat.model_name = cached
                        .first()
                        .map(|model| model.value.clone())
                        .unwrap_or_else(|| "default".to_owned());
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

/// 双栏 Agent 与模型切换弹窗（基于 `arcpi-kit` 的 `model_picker_card` 封装）。
fn fallback_default_model(agent: &str) -> Vec<arcpi_contract::AgentModelInfo> {
    let kind = arcpi_contract::AgentKind::from_label(agent);
    let description = match kind {
        arcpi_contract::AgentKind::Codex => {
            "使用 Codex CLI 默认模型（会话启动后加载实时模型列表）".to_owned()
        }
        arcpi_contract::AgentKind::Pi => {
            "使用 Pi 当前配置的默认模型（会话启动后加载实时模型列表）".to_owned()
        }
        other if other.is_acp() => {
            format!(
                "使用 {} 默认模型（ACP 会话启动后自动加载可用模型）",
                other.display_label()
            )
        }
        _ => "使用 CLI 默认模型".to_owned(),
    };
    vec![arcpi_contract::AgentModelInfo {
        value: "default".to_owned(),
        resolved_model: None,
        display_name: "Default".to_owned(),
        description,
        supports_effort: false,
        supported_effort_levels: Vec::new(),
        supports_fast_mode: false,
        supports_auto_mode: false,
    }]
}

fn fallback_claude_models() -> Vec<arcpi_contract::AgentModelInfo> {
    let levels = vec![
        "low".to_owned(),
        "medium".to_owned(),
        "high".to_owned(),
        "xhigh".to_owned(),
        "max".to_owned(),
    ];
    let entry = |value: &str, display: &str, desc: &str| arcpi_contract::AgentModelInfo {
        value: value.to_owned(),
        resolved_model: None,
        display_name: display.to_owned(),
        description: desc.to_owned(),
        supports_effort: true,
        supported_effort_levels: levels.clone(),
        supports_fast_mode: false,
        supports_auto_mode: true,
    };
    vec![
        entry(
            "default",
            "Default (recommended)",
            "使用 Claude Code 默认模型",
        ),
        entry("opus", "Opus", "能力最强的常规模型"),
        entry("sonnet", "Sonnet", "能力与速度均衡"),
        entry("haiku", "Haiku", "最小最快的模型"),
        entry("fable", "Fable", "超长任务与高难任务"),
    ]
}

pub(super) fn find_model_info<'a>(
    catalog: &'a [arcpi_contract::AgentModelInfo],
    model: &str,
) -> Option<&'a arcpi_contract::AgentModelInfo> {
    catalog
        .iter()
        .find(|info| info.value.eq_ignore_ascii_case(model))
        .or_else(|| {
            catalog
                .iter()
                .find(|info| info.display_name.eq_ignore_ascii_case(model))
        })
        .or_else(|| {
            let matches: Vec<&arcpi_contract::AgentModelInfo> = catalog
                .iter()
                .filter(|info| {
                    info.resolved_model
                        .as_deref()
                        .is_some_and(|resolved| resolved.eq_ignore_ascii_case(model))
                })
                .collect();
            // 多个别名（如 default/opus/sonnet）可能解析到同一实际模型：优先具体模型条目，
            // 其次默认条目，避免一行选择被多个别名同时命中。
            matches
                .iter()
                .copied()
                .find(|info| {
                    info.resolved_model
                        .as_deref()
                        .is_some_and(|resolved| resolved.eq_ignore_ascii_case(&info.value))
                })
                .or_else(|| {
                    matches
                        .iter()
                        .copied()
                        .find(|info| info.value.eq_ignore_ascii_case("default"))
                })
                .or_else(|| matches.first().copied())
        })
}

pub(super) fn model_matches_live(info: &arcpi_contract::AgentModelInfo, live: &str) -> bool {
    info.value.eq_ignore_ascii_case(live)
        || info.display_name.eq_ignore_ascii_case(live)
        || info
            .resolved_model
            .as_deref()
            .is_some_and(|resolved| resolved.eq_ignore_ascii_case(live))
}

pub(super) fn model_capability_chips(info: &arcpi_contract::AgentModelInfo) -> Vec<ModelChip> {
    let mut chips = Vec::new();
    if info.supports_fast_mode {
        chips.push(ModelChip::accent("Fast"));
    }
    chips
}

pub(super) fn should_show_model_filter(catalog_len: usize, query: &str) -> bool {
    catalog_len > 6 || !query.trim().is_empty()
}

fn contains_ignore_case(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let nb = needle_lower.as_bytes();
        return haystack
            .as_bytes()
            .windows(nb.len())
            .any(|w| w.eq_ignore_ascii_case(nb));
    }
    haystack.to_lowercase().contains(needle_lower)
}

pub(super) fn row_display_name(info: &arcpi_contract::AgentModelInfo) -> String {
    let name = info.display_name.trim();
    let name = if name.is_empty() { &info.value } else { name };
    // Claude 的 opus/sonnet/haiku 别名可能都解析到同一个自定义模型：在行首补上别名区分。
    let starts_with_alias_space = name.len() > info.value.len()
        && name.is_char_boundary(info.value.len())
        && name[..info.value.len()].eq_ignore_ascii_case(&info.value)
        && name.as_bytes()[info.value.len()] == b' ';
    let is_alias = !info.value.contains('/')
        && !info.value.eq_ignore_ascii_case("default")
        && !name.eq_ignore_ascii_case(&info.value)
        && !starts_with_alias_space;
    if is_alias {
        let mut alias_chars = info.value.chars();
        let alias = match alias_chars.next() {
            Some(first) => format!("{}{}", first.to_uppercase(), alias_chars.as_str()),
            None => info.value.clone(),
        };
        format!("{alias} · {name}")
    } else {
        name.to_owned()
    }
}

pub(super) fn effort_levels_for_info(
    info: Option<&arcpi_contract::AgentModelInfo>,
) -> Vec<EffortLevel> {
    let Some(info) = info else {
        return EffortLevel::ALL.to_vec();
    };
    if info.supported_effort_levels.is_empty() {
        return if info.supports_effort {
            EffortLevel::ALL.to_vec()
        } else {
            Vec::new()
        };
    }
    let mut levels: Vec<EffortLevel> = info
        .supported_effort_levels
        .iter()
        .filter_map(|level| EffortLevel::from_cli(level))
        .collect();
    levels.sort_by_key(|level| match level {
        EffortLevel::Low => 0,
        EffortLevel::Medium => 1,
        EffortLevel::High => 2,
        EffortLevel::Xhigh => 3,
        EffortLevel::Max => 4,
    });
    levels
}

pub(crate) fn clamp_effort_to_info(
    info: &arcpi_contract::AgentModelInfo,
    current: EffortLevel,
) -> EffortLevel {
    let levels = effort_levels_for_info(Some(info));
    if levels.contains(&current) {
        return current;
    }
    let rank = |level: EffortLevel| match level {
        EffortLevel::Low => 0,
        EffortLevel::Medium => 1,
        EffortLevel::High => 2,
        EffortLevel::Xhigh => 3,
        EffortLevel::Max => 4,
    };
    levels
        .iter()
        .copied()
        .rev()
        .find(|level| rank(*level) <= rank(current))
        .or_else(|| levels.first().copied())
        .unwrap_or(current)
}

/// 模型弹窗随可用窗口尺寸自适应并整体缩小 20%：固定部分约 172px（头部/参数/底栏），其余高度留给模型列表弹性滚动。
#[derive(Debug, Clone, Copy)]
pub(crate) struct ModelMenuMetrics {
    pub width: f32,
    #[cfg(test)]
    pub max_list_height: f32,
    pub height: f32,
}

pub(crate) fn model_menu_metrics(viewport_width: f32, available_height: f32) -> ModelMenuMetrics {
    const FIXED_CHROME: f32 = 172.0;
    let width = 368.0_f32.min((viewport_width - 20.0).max(296.0));
    let usable_height = available_height.max(180.0);
    let max_list_height = (usable_height - FIXED_CHROME).clamp(64.0, 208.0);
    ModelMenuMetrics {
        width,
        #[cfg(test)]
        max_list_height,
        height: FIXED_CHROME + max_list_height,
    }
}

pub(super) fn thread_agent_key(thread: Option<&crate::fm_state::ChatThread>) -> String {
    thread
        .map(|thread| {
            arcpi_contract::AgentKind::from_label(&thread.agent_label)
                .ui_key()
                .to_owned()
        })
        .unwrap_or_else(|| "Claude".to_owned())
}

pub(super) fn resolve_menu_catalog(
    fm: &FmState,
    agent: &str,
    in_active_chat: bool,
    active_thread: Option<&crate::fm_state::ChatThread>,
) -> Vec<arcpi_contract::AgentModelInfo> {
    let kind = arcpi_contract::AgentKind::from_label(agent);
    let mut catalog: Vec<arcpi_contract::AgentModelInfo> = if in_active_chat {
        active_thread
            .map(|thread| thread.model_catalog.clone())
            .filter(|models| !models.is_empty())
            .unwrap_or_else(|| fm.models_for_agent(kind).to_vec())
    } else {
        fm.models_for_agent(kind).to_vec()
    };
    if catalog.is_empty() {
        catalog = if kind == arcpi_contract::AgentKind::Claude {
            fallback_claude_models()
        } else {
            fallback_default_model(agent)
        };
    }
    catalog
}

pub(super) fn filter_menu_catalog(
    query: &str,
    catalog: &[arcpi_contract::AgentModelInfo],
) -> Vec<arcpi_contract::AgentModelInfo> {
    let keyword = query.trim().to_lowercase();
    if keyword.is_empty() {
        return catalog.to_vec();
    }
    let has_whitespace = keyword.contains(char::is_whitespace);
    catalog
        .iter()
        .filter(|info| {
            if !has_whitespace {
                contains_ignore_case(&info.value, &keyword)
                    || contains_ignore_case(&info.display_name, &keyword)
                    || contains_ignore_case(&info.description, &keyword)
                    || info
                        .resolved_model
                        .as_deref()
                        .is_some_and(|m| contains_ignore_case(m, &keyword))
            } else {
                let haystack = format!(
                    "{} {} {} {}",
                    info.value,
                    info.display_name,
                    info.description,
                    info.resolved_model.as_deref().unwrap_or("")
                )
                .to_lowercase();
                haystack.contains(&keyword)
            }
        })
        .cloned()
        .collect()
}

/// 当前模型弹窗展示并参与键盘导航的模型列表（已应用搜索筛选）。
pub(crate) fn model_menu_catalog(fm: &FmState) -> Vec<arcpi_contract::AgentModelInfo> {
    let in_active_chat = fm.active_tab().kind == crate::fm_state::TabKind::Workspace
        && fm.active_tab().agent.is_some();
    let active_tab_key = fm.active_tab().chat_key();
    let active_thread = fm.chat_threads.get(active_tab_key);
    let agent = if in_active_chat {
        thread_agent_key(active_thread)
    } else {
        fm.new_chat.agent.clone()
    };
    let full = resolve_menu_catalog(fm, &agent, in_active_chat, active_thread);
    filter_menu_catalog(&fm.model_menu_query, &full)
}

/// 当前选中模型在弹窗列表中的索引（未找到时返回 None）。
pub(crate) fn model_menu_selected_index(
    fm: &FmState,
    catalog: &[arcpi_contract::AgentModelInfo],
) -> Option<usize> {
    let in_active_chat = fm.active_tab().kind == crate::fm_state::TabKind::Workspace
        && fm.active_tab().agent.is_some();
    let active_tab_key = fm.active_tab().chat_key();
    let active_thread = fm.chat_threads.get(active_tab_key);
    let active_model = if in_active_chat {
        let live = active_thread.and_then(|thread| {
            thread
                .config_model
                .clone()
                .or_else(|| thread.telemetry.live_model.clone())
        });
        active_thread
            .and_then(|thread| thread.launch_model.clone())
            .filter(|model| !model.trim().is_empty())
            .or(live)
            .unwrap_or_else(|| fm.new_chat.model_name.clone())
    } else {
        fm.new_chat.model_name.clone()
    };
    let selected = find_model_info(catalog, &active_model)?;
    catalog
        .iter()
        .position(|info| info.value.eq_ignore_ascii_case(&selected.value))
}

/// 图 4：左下角「本机 / WSL」运行环境切换弹窗（展示真实环境信息）。
pub(crate) fn render_host_menu(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let wsl_meta = if !fm.wsl_distros.is_empty() {
        format!("{} 个发行版", fm.wsl_distros.len())
    } else {
        "Linux".to_owned()
    };
    let hosts = [
        (
            HostKind::ThisPc,
            "本机",
            arcpi_kit::OsBrandIcon::Windows,
            "Windows".to_owned(),
        ),
        (
            HostKind::Wsl,
            "WSL",
            arcpi_kit::OsBrandIcon::Linux,
            wsl_meta,
        ),
    ];

    menu_surface(240.0, palette)
        .child(
            div()
                .px(px(S_8))
                .pt(px(S_4))
                .pb(px(S_6))
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child("运行环境"),
        )
        .children(hosts.into_iter().map(|(host, label, brand, meta)| {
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
                .gap(px(S_8))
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
                        .child(arcpi_kit::components::os_icon(brand, 14.0))
                        .child(label),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_6))
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child(meta)
                        .when(selected, |el| el.child("✓")),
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
        .filter(|p| contains_ignore_case(&p.name, &q))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_filter_shows_only_for_large_catalogs_or_active_query() {
        assert!(!should_show_model_filter(0, ""));
        assert!(!should_show_model_filter(6, "   "));
        assert!(should_show_model_filter(7, ""));
        assert!(should_show_model_filter(3, "opus"));
    }

    #[test]
    fn model_menu_metrics_stay_compact_and_clamped() {
        let normal = model_menu_metrics(1280.0, 640.0);
        assert_eq!(normal.width, 368.0);
        assert_eq!(normal.max_list_height, 208.0);
        assert_eq!(normal.height, 380.0);

        let narrow = model_menu_metrics(340.0, 220.0);
        assert_eq!(narrow.width, 320.0);
        assert_eq!(narrow.max_list_height, 64.0);
    }

    #[test]
    fn model_capability_chips_keep_only_fast_marker() {
        let info = arcpi_contract::AgentModelInfo {
            value: "sonnet".to_owned(),
            resolved_model: None,
            display_name: "Sonnet".to_owned(),
            description: String::new(),
            supports_effort: true,
            supported_effort_levels: vec!["low".to_owned(), "max".to_owned()],
            supports_fast_mode: true,
            supports_auto_mode: true,
        };
        let chips = model_capability_chips(&info);
        assert_eq!(chips.len(), 1);
        assert_eq!(chips[0].label.as_ref(), "Fast");
        assert!(chips[0].accent);
    }
}
