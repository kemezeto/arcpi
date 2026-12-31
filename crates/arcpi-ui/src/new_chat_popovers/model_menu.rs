//! 模型切换弹窗（从 `new_chat_popovers.rs` 拆出）。

use gpui::{div, prelude::*, px, AnyElement, Context, Hsla, SharedString};
use gpui_component::kbd::Kbd;
use gpui_component::separator::Separator;
use gpui_component::switch::Switch;
use gpui_component::tab::{Tab, TabBar};
use gpui_component::tag::Tag;
use gpui_component::Sizable as _;

use crate::components::{
    agent_brand_color, agent_icon, icon, model_switcher_row, ModelSwitcherModel,
};
use crate::fm_state::{EffortLevel, FmState, SettingsCategory};
use crate::icons::LucideIcon;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, FS_11, FS_12, FS_13, FW_STRONG, R_12, R_8, R_FULL, S_2, S_4, S_6, S_8,
};

use super::{
    clamp_effort_to_info, close_overlay, effort_levels_for_info, filter_menu_catalog,
    find_model_info, model_capability_chips, model_matches_live, resolve_menu_catalog,
    row_display_name, should_show_model_filter, thread_agent_key, ModelMenuMetrics,
};

pub(crate) fn render_model_menu(
    fm: &FmState,
    palette: &FmPalette,
    metrics: ModelMenuMetrics,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let in_active_chat = fm.active_tab().kind == crate::fm_state::TabKind::Workspace
        && fm.active_tab().agent.is_some();
    let active_tab_key = fm.active_tab().chat_key().to_owned();
    let active_thread = fm.chat_threads.get(&active_tab_key);
    let (active_agent, active_model, live_model) = if in_active_chat {
        let thread = active_thread;
        let agent_key = thread_agent_key(thread);
        let live = thread.and_then(|thread| {
            thread
                .config_model
                .clone()
                .or_else(|| thread.telemetry.live_model.clone())
        });
        // 以用户选择的模型别名（launch_model）为准；Claude set_model 返回的是解析后的实际模型，
        // 不能覆盖用户的别名选择。
        let selected = thread
            .and_then(|thread| thread.launch_model.clone())
            .filter(|model| !model.trim().is_empty())
            .or_else(|| live.clone())
            .unwrap_or_else(|| fm.new_chat.model_name.clone());
        (agent_key, selected, live)
    } else {
        (
            fm.new_chat.agent.clone(),
            fm.new_chat.model_name.clone(),
            None,
        )
    };
    let catalog = resolve_menu_catalog(fm, &active_agent, in_active_chat, active_thread);
    let visible_catalog = filter_menu_catalog(&fm.model_menu_query, &catalog);
    let selected_info = find_model_info(&catalog, &active_model);
    let live_info = live_model
        .as_deref()
        .and_then(|m| find_model_info(&catalog, m));
    let current_info = selected_info.or(live_info);
    let running_info = selected_info
        .filter(|info| {
            live_model
                .as_deref()
                .is_some_and(|live| model_matches_live(info, live))
        })
        .or(live_info);
    let active_effort = if in_active_chat {
        active_thread
            .and_then(|thread| thread.launch_effort.as_deref())
            .and_then(EffortLevel::from_cli)
            .map(|level| match current_info {
                Some(info) => clamp_effort_to_info(info, level),
                None => level,
            })
            .unwrap_or_else(|| match current_info {
                Some(info) => clamp_effort_to_info(info, EffortLevel::default()),
                None => EffortLevel::default(),
            })
    } else {
        let base = fm.new_chat.effort;
        match current_info {
            Some(info) => clamp_effort_to_info(info, base),
            None => base,
        }
    };
    let has_catalog = !catalog.is_empty();
    let effort_levels = if has_catalog {
        effort_levels_for_info(current_info)
    } else if in_active_chat {
        Vec::new()
    } else {
        EffortLevel::ALL.to_vec()
    };
    let fast_mode_state = active_thread.and_then(|thread| thread.fast_mode_state.as_deref());
    let capabilities = arcpi_contract::AgentKind::from_label(&active_agent).capabilities();
    let show_fast = capabilities.supports_fast_mode
        && if has_catalog {
            current_info.is_some_and(|info| info.supports_fast_mode)
                || fast_mode_state.is_some_and(|state| !state.eq_ignore_ascii_case("off"))
        } else {
            !in_active_chat
        };
    let show_ultracode = capabilities.supports_ultracode;
    let fast_value = if in_active_chat {
        active_thread
            .and_then(|thread| thread.launch_fast_mode)
            .unwrap_or(false)
    } else {
        fm.new_chat.fast_mode
    };
    let ultracode_value = if in_active_chat {
        active_thread
            .and_then(|thread| thread.launch_ultracode)
            .unwrap_or(false)
    } else {
        fm.new_chat.ultracode
    };

    let active_kind = arcpi_contract::AgentKind::from_label(&active_agent);
    let active_agent_title = active_kind.display_label();
    let active_accent = agent_brand_color(&active_agent, palette);

    let selected_label = selected_info
        .map(row_display_name)
        .unwrap_or_else(|| active_model.clone());
    let header_meta = if fm.model_menu_query.trim().is_empty() {
        format!("{} 个模型", catalog.len())
    } else {
        format!("{} / {} 个模型", visible_catalog.len(), catalog.len())
    };
    let show_filter = should_show_model_filter(catalog.len(), &fm.model_menu_query);

    let visible_kinds = fm.visible_agent_kinds(active_kind);
    let rail_scrollable = visible_kinds.len() > 6;
    let rail_tabs: Vec<AnyElement> = visible_kinds
        .into_iter()
        .map(|kind| {
            let agent_key = kind.ui_key();
            let agent_title = kind.display_label();
            let is_active = active_kind == kind;
            let color = agent_brand_color(agent_key, palette);
            let catalog_values: Vec<String> = fm
                .models_for_agent(kind)
                .iter()
                .map(|m| m.value.clone())
                .collect();
            let default_model = catalog_values
                .iter()
                .find(|value| value.eq_ignore_ascii_case("default"))
                .cloned()
                .or_else(|| catalog_values.first().cloned())
                .unwrap_or_else(|| "default".to_owned());
            let tip_palette = *palette;
            let tip_label = if in_active_chat && !is_active {
                format!("切换到 {agent_title}（保留上下文）")
            } else {
                agent_title.to_owned()
            };
            let tab = div()
                .id(SharedString::from(format!("nc-agent-tab-{agent_key}")))
                .relative()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(is_active, |el| {
                    el.child(
                        div()
                            .absolute()
                            .left_0()
                            .top(px(5.0))
                            .w(px(2.5))
                            .h(px(20.0))
                            .rounded(px(R_FULL))
                            .bg(color),
                    )
                })
                .child(
                    div()
                        .size(px(30.0))
                        .rounded(px(R_8))
                        .bg(if is_active {
                            palette.wash_strong()
                        } else {
                            palette.clear().into()
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(!is_active, |el| el.hover(|s| s.bg(palette.wash())))
                        .child(agent_icon(agent_key, 14.0, palette)),
                )
                .tooltip(move |_window, cx| {
                    crate::components::tooltip_view(cx, tip_label.clone(), tip_palette)
                });
            let tab = if in_active_chat && is_active {
                tab
            } else {
                let model_for_agent = default_model.clone();
                tab.on_click(cx.listener(move |this, _, _, cx| {
                    this.fm.model_menu_highlight = None;
                    this.fm.model_menu_query.clear();
                    if in_active_chat {
                        // 在当前会话内切换 Agent，保留历史消息并继承对话上下文。
                        this.switch_agent_from_picker(agent_key, cx);
                        return;
                    }
                    this.fm.new_chat.agent = agent_key.to_owned();
                    this.fm.new_chat.model_explicit = false;
                    this.fm.new_chat.profile_id = None;
                    this.fm.new_chat.model_name = model_for_agent.clone();
                    this.persist_ui_state_if_dirty();
                    cx.notify();
                }))
            };
            tab.into_any_element()
        })
        .collect();

    let settings_palette = *palette;
    let settings_btn = div()
        .id("nc-agent-settings")
        .size(px(28.0))
        .rounded(px(R_8))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.bg(palette.wash()))
        .child(icon(LucideIcon::Settings, 14.0, palette.text_subtle()))
        .tooltip(move |_window, cx| {
            crate::components::tooltip_view(cx, "Agent 设置", settings_palette)
        })
        .on_click(cx.listener(|this, _, _, cx| {
            close_overlay(this);
            this.fm.settings.active = SettingsCategory::Agents;
            this.fm.open_settings_page();
            cx.notify();
        }))
        .into_any_element();

    let active_key_for_rows = active_tab_key.clone();
    let active_agent_for_rows = active_agent.clone();
    let rows: Vec<AnyElement> = visible_catalog
        .iter()
        .map(|info| {
            let model_value = info.value.clone();
            let display_name = row_display_name(info);
            let desc = if info.description.trim().is_empty() {
                info.resolved_model
                    .clone()
                    .unwrap_or_else(|| display_name.clone())
            } else {
                info.description.clone()
            };
            let selected =
                selected_info.is_some_and(|sel| sel.value.eq_ignore_ascii_case(&info.value));
            let is_running = in_active_chat
                && running_info.is_some_and(|run| run.value.eq_ignore_ascii_case(&info.value));
            let highlighted = fm
                .model_menu_highlight
                .and_then(|index| visible_catalog.get(index))
                .is_some_and(|target| target.value.eq_ignore_ascii_case(&info.value));
            let key_click = active_key_for_rows.clone();
            let agent_click = active_agent_for_rows.clone();
            let info_click = info.clone();
            model_switcher_row(
                ModelSwitcherModel {
                    id: SharedString::from(format!("nc-model-opt-{model_value}")),
                    name: SharedString::from(display_name),
                    description: SharedString::from(desc),
                    icon_path: None,
                    accent: active_accent,
                    selected,
                    highlighted,
                    running: is_running,
                    chips: model_capability_chips(info),
                    rating: None,
                },
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.fm.model_menu_highlight = None;
                this.fm.model_menu_query.clear();
                let is_chat = this.fm.active_tab().kind == crate::fm_state::TabKind::Workspace
                    && this.fm.active_tab().agent.is_some();
                if is_chat {
                    this.switch_active_chat_model(&key_click, &info_click.value, cx);
                } else {
                    if this.fm.new_chat.agent != agent_click {
                        this.fm.new_chat.profile_id = None;
                    }
                    this.fm.new_chat.agent = agent_click.clone();
                    this.fm.new_chat.model_name = info_click.value.clone();
                    this.fm.new_chat.model_explicit = true;
                    this.fm.new_chat.effort =
                        clamp_effort_to_info(&info_click, this.fm.new_chat.effort);
                    this.persist_ui_state_if_dirty();
                    cx.notify();
                }
            }))
            .into_any_element()
        })
        .collect();

    let effort_switch_key = active_tab_key.clone();
    let mut controls: Vec<AnyElement> = Vec::new();
    if !effort_levels.is_empty() {
        let selected_effort_idx = effort_levels
            .iter()
            .position(|lvl| *lvl == active_effort)
            .unwrap_or(0);
        let levels_for_click = effort_levels.clone();
        controls.push(
            div()
                .flex()
                .flex_col()
                .gap(px(S_4))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_4))
                        .child(icon(LucideIcon::Brain, 12.0, palette.text_subtle()))
                        .child(
                            div()
                                .text_size(px(FS_11))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text_muted())
                                .child("推理强度"),
                        ),
                )
                .child(
                    TabBar::new("nc-effort-tabs")
                        .segmented()
                        .w_full()
                        .selected_index(selected_effort_idx)
                        .children(effort_levels.into_iter().map(|lvl| {
                            Tab::new().aria_label(lvl.label()).flex_1().child(
                                div()
                                    .text_size(px(FS_11))
                                    .line_height(px(13.0))
                                    .child(lvl.label()),
                            )
                        }))
                        .on_click(cx.listener(move |this, ix: &usize, _, cx| {
                            let Some(lvl) = levels_for_click.get(*ix).copied() else {
                                return;
                            };
                            let is_chat = this.fm.active_tab().kind
                                == crate::fm_state::TabKind::Workspace
                                && this.fm.active_tab().agent.is_some();
                            if is_chat {
                                this.switch_active_effort(
                                    &effort_switch_key,
                                    Some(lvl.cli_value().to_owned()),
                                    cx,
                                );
                            } else {
                                this.fm.new_chat.effort = lvl;
                                this.persist_ui_state_if_dirty();
                                cx.notify();
                            }
                        })),
                )
                .into_any_element(),
        );
    }

    let fast_key = active_tab_key.clone();
    let ultra_key = active_tab_key.clone();
    let mut toggles: Vec<AnyElement> = Vec::new();
    if show_fast {
        toggles.push(
            div()
                .flex_1()
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(R_8))
                .bg(palette.wash())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_6))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(S_4))
                        .text_size(px(FS_11))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child(icon(LucideIcon::Cpu, 12.0, palette.text_subtle()))
                        .child(div().truncate().child("极速模式")),
                )
                .child(
                    Switch::new("nc-fast-mode")
                        .small()
                        .checked(fast_value)
                        .accessibility_label("极速模式")
                        .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                            let is_chat = this.fm.active_tab().kind
                                == crate::fm_state::TabKind::Workspace
                                && this.fm.active_tab().agent.is_some();
                            if is_chat {
                                this.switch_active_fast_mode(&fast_key, *checked, cx);
                            } else {
                                this.fm.new_chat.fast_mode = *checked;
                                this.persist_ui_state_if_dirty();
                                cx.notify();
                            }
                        })),
                )
                .into_any_element(),
        );
    }
    if show_ultracode {
        toggles.push(
            div()
                .flex_1()
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(R_8))
                .bg(palette.wash())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_6))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(S_4))
                        .text_size(px(FS_11))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child(icon(LucideIcon::Radio, 12.0, palette.text_subtle()))
                        .child(div().truncate().child("超强推理")),
                )
                .child(
                    Switch::new("nc-ultracode")
                        .small()
                        .checked(ultracode_value)
                        .accessibility_label("超强推理")
                        .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                            let is_chat = this.fm.active_tab().kind
                                == crate::fm_state::TabKind::Workspace
                                && this.fm.active_tab().agent.is_some();
                            if is_chat {
                                this.switch_active_ultracode(&ultra_key, *checked, cx);
                            } else {
                                this.fm.new_chat.ultracode = *checked;
                                this.persist_ui_state_if_dirty();
                                cx.notify();
                            }
                        })),
                )
                .into_any_element(),
        );
    }
    if !toggles.is_empty() {
        controls.push(
            div()
                .flex()
                .items_center()
                .gap(px(S_8))
                .children(toggles)
                .into_any_element(),
        );
    }

    let notice = if in_active_chat {
        "切换模型将实时下发到当前会话"
    } else {
        "新会话将使用所选模型与参数"
    };
    let detail = if in_active_chat {
        live_model
            .filter(|live| {
                !live.eq_ignore_ascii_case(&selected_label)
                    && !live.eq_ignore_ascii_case(&active_model)
            })
            .map(SharedString::from)
    } else {
        None
    };

    let mode_label = if in_active_chat {
        "实时配置"
    } else {
        "新会话默认"
    };
    let accent_hsla: Hsla = active_accent.into();
    let line_hsla: Hsla = palette.line().into();
    let has_rows = !rows.is_empty();
    let filter = show_filter.then(|| SharedString::from(fm.model_menu_query.clone()));

    let filter_clear_btn = (!fm.model_menu_query.trim().is_empty()).then(|| {
        div()
            .id("nc-model-filter-clear")
            .size(px(18.0))
            .rounded(px(R_FULL))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(palette.wash_strong()))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.fm.model_menu_query.clear();
                this.fm.model_menu_highlight = None;
                cx.notify();
            }))
            .child(icon(LucideIcon::X, 11.0, palette.text_muted()))
            .into_any_element()
    });

    div()
        .w(px(metrics.width))
        .h(px(metrics.height))
        .rounded(px(R_12))
        .bg(palette.overlay())
        .border_1()
        .border_color(palette.line())
        .shadow(palette.elev_menu())
        .flex()
        .overflow_hidden()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        // 左侧 Agent 图标轨道
        .child(
            div()
                .w(px(40.0))
                .h_full()
                .flex_none()
                .py(px(S_6))
                .bg(palette.surface())
                .flex()
                .flex_col()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .id("nc-agent-rail-scroll")
                        .w_full()
                        .flex_1()
                        .min_h_0()
                        .when(rail_scrollable, |el| el.overflow_y_scroll())
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(S_4))
                        .children(rail_tabs),
                )
                .child(settings_btn),
        )
        .child(Separator::vertical().color(line_hsla))
        // 右侧主区域
        .child(
            div()
                .flex_1()
                .h_full()
                .min_w_0()
                .flex()
                .flex_col()
                // 头部
                .child(
                    div()
                        .px(px(10.0))
                        .py(px(7.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_8))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .items_center()
                                .gap(px(S_6))
                                .child(
                                    div()
                                        .size(px(5.0))
                                        .rounded(px(R_FULL))
                                        .bg(active_accent)
                                        .flex_none(),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(FS_13))
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text())
                                        .child(active_agent_title),
                                )
                                .child(
                                    Tag::custom(
                                        accent_hsla.opacity(0.14),
                                        accent_hsla,
                                        accent_hsla.opacity(0.28),
                                    )
                                    .xsmall()
                                    .rounded_full()
                                    .flex_none()
                                    .child(mode_label),
                                ),
                        )
                        .child(
                            Tag::secondary()
                                .xsmall()
                                .rounded_full()
                                .flex_none()
                                .child(header_meta),
                        ),
                )
                .child(Separator::horizontal().color(line_hsla))
                .when_some(filter, |el, query| {
                    let is_empty = query.trim().is_empty();
                    el.child(
                        div()
                            .px(px(10.0))
                            .py(px(S_4))
                            .flex()
                            .items_center()
                            .gap(px(S_6))
                            .child(icon(LucideIcon::Search, 12.0, palette.text_subtle()))
                            .when(is_empty, |el| {
                                el.child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .child("输入名称筛选模型…"),
                                )
                            })
                            .when(!is_empty, |el| {
                                el.child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .truncate()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text())
                                        .child(query.clone()),
                                )
                                .child(
                                    filter_clear_btn.unwrap_or_else(|| {
                                        Kbd::label("Backspace").into_any_element()
                                    }),
                                )
                            }),
                    )
                    .child(Separator::horizontal().color(line_hsla))
                })
                // 模型列表（弹性撑满剩余高度，切换不同 Agent 弹窗总高度不变）
                .child(
                    div()
                        .px(px(S_4))
                        .py(px(S_4))
                        .flex_1()
                        .min_h_0()
                        .id("nc-model-list")
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .when(!has_rows, |el| {
                            el.child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(FS_12))
                                    .text_color(palette.text_subtle())
                                    .child("没有匹配的模型"),
                            )
                        })
                        .when(has_rows, |el| el.children(rows)),
                )
                // 参数区
                .when(!controls.is_empty(), |el| {
                    el.child(Separator::horizontal().color(line_hsla)).child(
                        div()
                            .px(px(10.0))
                            .py(px(S_6))
                            .flex()
                            .flex_col()
                            .gap(px(S_6))
                            .children(controls),
                    )
                })
                .child(Separator::horizontal().color(line_hsla))
                // 底部状态栏
                .child(
                    div()
                        .px(px(10.0))
                        .py(px(S_4))
                        .bg(palette.surface())
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_6))
                        .text_size(px(FS_11))
                        .text_color(palette.text_subtle())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S_4))
                                .min_w_0()
                                .child(icon(LucideIcon::Info, 11.0, palette.text_subtle()))
                                .child(div().truncate().child(notice)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(S_4))
                                .when_some(detail, |el, d| {
                                    el.child(
                                        div()
                                            .max_w(px(110.0))
                                            .truncate()
                                            .text_color(palette.text_muted())
                                            .child(d),
                                    )
                                })
                                .child(Kbd::label("↑↓"))
                                .child(Kbd::label("↵")),
                        ),
                ),
        )
        .into_any_element()
}
