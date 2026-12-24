//! 通用模型切换弹窗组件（零业务依赖）：左侧 Agent 轨道、模型列表卡片、参数区与底部状态栏。

use gpui::{div, prelude::*, px, AnyElement, Div, Rgba, SharedString, Stateful};

use crate::components::{check_mark, icon, keycap};
use crate::icons::LucideIcon;
use crate::theme::{
    FmPalette, UiFont as _, FS_11, FS_12, FS_13, FS_14, FW_STRONG, R_12, R_4, R_8, R_FULL, S_12,
    S_2, S_4, S_6, S_8,
};

/// 5 段紧凑评级条（速度 / 质量 / 成本）。
pub fn model_rating_meter(
    level: u8,
    active: bool,
    accent: Rgba,
    palette: &FmPalette,
) -> impl IntoElement {
    let fill = if active { accent } else { palette.text_muted() };
    let track = palette.line_strong();
    div()
        .w(px(40.0))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(2.5))
        .children((0..5u8).map(|i| {
            div()
                .w(px(5.5))
                .h(px(3.5))
                .rounded(px(R_FULL))
                .bg(if i < level { fill } else { track })
        }))
}

/// 弹窗右上角紧凑状态胶囊（如「实时配置」「新会话默认」）。
pub fn popover_badge(
    label: impl Into<SharedString>,
    color: Rgba,
    _palette: &FmPalette,
) -> AnyElement {
    div()
        .px(px(S_6))
        .py(px(1.5))
        .rounded(px(R_FULL))
        .bg(color.alpha(0.12))
        .text_size(px(FS_11))
        .font_weight(FW_STRONG)
        .text_color(color)
        .flex_none()
        .child(label.into())
        .into_any_element()
}

/// 可选的能力标签（如 `Fast`、`Effort`）；`accent` 为高亮语义标签。
#[derive(Debug, Clone)]
pub struct ModelChip {
    pub label: SharedString,
    pub accent: bool,
}

impl ModelChip {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            accent: false,
        }
    }

    pub fn accent(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            accent: true,
        }
    }
}

/// 可选的预设评级（无预设时隐藏评级条）。
#[derive(Debug, Clone, Copy)]
pub struct ModelRating {
    pub speed: u8,
    pub quality: u8,
    pub cost: u8,
}

/// 单条模型卡片的数据描述（由调用方构造并通过 `on_click` 挂载交互）。
#[derive(Debug, Clone)]
pub struct ModelSwitcherModel {
    pub id: SharedString,
    pub name: SharedString,
    pub description: SharedString,
    pub icon_path: &'static str,
    pub accent: Rgba,
    pub selected: bool,
    pub highlighted: bool,
    pub running: bool,
    pub chips: Vec<ModelChip>,
    pub rating: Option<ModelRating>,
}

fn running_badge(accent: Rgba) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S_4))
        .px(px(S_6))
        .py(px(1.5))
        .rounded(px(R_FULL))
        .bg(accent.alpha(0.14))
        .text_size(px(FS_11))
        .font_weight(FW_STRONG)
        .text_color(accent)
        .child(div().size(px(5.0)).rounded(px(R_FULL)).bg(accent))
        .child("运行中")
        .into_any_element()
}

fn model_chip(chip: ModelChip, accent: Rgba, palette: &FmPalette) -> AnyElement {
    div()
        .px(px(S_6))
        .py(px(1.0))
        .rounded(px(R_4))
        .bg(if chip.accent {
            accent.alpha(0.14)
        } else {
            palette.wash()
        })
        .text_size(px(10.5))
        .font_weight(if chip.accent {
            FW_STRONG
        } else {
            gpui::FontWeight::NORMAL
        })
        .text_color(if chip.accent {
            accent
        } else {
            palette.text_subtle()
        })
        .flex_none()
        .child(chip.label)
        .into_any_element()
}

/// 单条模型卡片（调用方通过返回的 `Stateful<Div>` 挂载 `.on_click(...)`）。
pub fn model_switcher_row(spec: ModelSwitcherModel, palette: &FmPalette) -> Stateful<Div> {
    let ModelSwitcherModel {
        id,
        name,
        description,
        icon_path,
        accent,
        selected,
        highlighted,
        running,
        chips,
        rating,
    } = spec;
    let selected_bg = if palette.is_dark {
        accent.alpha(0.13)
    } else {
        accent.alpha(0.08)
    };
    div()
        .id(id)
        .relative()
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(R_12))
        .bg(if selected {
            selected_bg
        } else if highlighted {
            palette.wash()
        } else {
            palette.clear().into()
        })
        .border_1()
        .border_color(if selected {
            accent.alpha(0.42)
        } else if highlighted {
            palette.line_strong()
        } else {
            palette.clear().into()
        })
        .flex()
        .items_center()
        .gap(px(S_8))
        .cursor_pointer()
        .when(!selected, |el| {
            el.hover(|s| s.bg(palette.wash()).border_color(palette.line()))
        })
        .when(selected, |el| {
            el.child(
                div()
                    .absolute()
                    .left(px(3.0))
                    .top(px(12.0))
                    .w(px(3.0))
                    .h(px(28.0))
                    .rounded(px(R_FULL))
                    .bg(accent),
            )
        })
        .child(
            div()
                .size(px(30.0))
                .rounded(px(R_8))
                .bg(accent.alpha(0.13))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .child(
                    gpui::svg()
                        .path(icon_path)
                        .size(px(16.0))
                        .text_color(accent),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(S_6))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(FS_13))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child(name),
                        )
                        .when(selected, |el| el.child(check_mark(11.0, accent)))
                        .when(running, |el| el.child(running_badge(accent))),
                )
                .child(
                    div()
                        .text_size(px(FS_11))
                        .text_color(palette.text_subtle())
                        .truncate()
                        .child(description),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S_8))
                .when(!chips.is_empty(), |el| {
                    el.child(
                        div().flex().items_center().gap(px(S_4)).children(
                            chips
                                .into_iter()
                                .map(|chip| model_chip(chip, accent, palette)),
                        ),
                    )
                })
                .when_some(rating, |el, r| {
                    el.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(S_4))
                            .child(model_rating_meter(r.speed, selected, accent, palette))
                            .child(model_rating_meter(r.quality, selected, accent, palette))
                            .child(model_rating_meter(r.cost, selected, accent, palette)),
                    )
                }),
        )
}

/// 弹窗头部：Agent 标题 + 状态胶囊 + 当前选择摘要 + 模型数量。
#[derive(Debug, Clone)]
pub struct ModelSwitcherHeader {
    pub title: SharedString,
    pub accent: Rgba,
    pub badge: Option<(SharedString, Rgba)>,
    pub subtitle: Option<SharedString>,
    pub meta: Option<SharedString>,
}

/// 左侧 Agent 轨道图标按钮（调用方挂载 `.on_click(...)`）。
pub fn model_switcher_rail_tab(
    id: impl Into<SharedString>,
    icon_path: &'static str,
    accent: Rgba,
    active: bool,
    palette: &FmPalette,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .relative()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .when(active, |el| {
            el.child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(4.0))
                    .w(px(2.5))
                    .h(px(26.0))
                    .rounded(px(R_FULL))
                    .bg(accent),
            )
        })
        .child(
            div()
                .size(px(34.0))
                .rounded(px(R_8))
                .bg(if active {
                    palette.wash_strong()
                } else {
                    palette.clear().into()
                })
                .flex()
                .items_center()
                .justify_center()
                .when(!active, |el| el.hover(|s| s.bg(palette.wash())))
                .child(
                    gpui::svg()
                        .path(icon_path)
                        .size(px(16.0))
                        .text_color(if active {
                            accent
                        } else {
                            palette.text_subtle()
                        }),
                ),
        )
}

/// 左下角设置按钮（调用方挂载 `.on_click(...)`）。
pub fn model_switcher_settings_button(palette: &FmPalette) -> Stateful<Div> {
    div()
        .id("nc-agent-settings")
        .size(px(32.0))
        .rounded(px(R_8))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.bg(palette.wash()))
        .child(icon(LucideIcon::Settings, 15.0, palette.text_subtle()))
}

/// 模型切换弹窗整体布局：左侧 Agent 轨道 + 头部 + 可滚动模型列表 + 参数区 + 底部状态栏。
pub struct ModelSwitcherLayout {
    pub width: f32,
    pub header: ModelSwitcherHeader,
    /// 模型搜索/筛选框内容；`None` 时不显示筛选行。
    pub filter: Option<SharedString>,
    pub rail_tabs: Vec<AnyElement>,
    pub settings_btn: AnyElement,
    pub rows: Vec<AnyElement>,
    /// 筛选无结果时的空态内容。
    pub empty: Option<AnyElement>,
    pub controls: Vec<AnyElement>,
    pub footer: AnyElement,
    pub max_list_height: f32,
}

pub fn model_switcher_card(layout: ModelSwitcherLayout, palette: &FmPalette) -> AnyElement {
    let header = layout.header;
    let filter = layout.filter;
    let empty = layout.empty;
    let has_rows = !layout.rows.is_empty();
    div()
        .w(px(layout.width))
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
                .w(px(54.0))
                .flex_none()
                .py(px(S_8))
                .bg(palette.surface())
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
                        .children(layout.rail_tabs),
                )
                .child(layout.settings_btn),
        )
        // 右侧主区域
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                // 头部
                .child(
                    div()
                        .px(px(16.0))
                        .pt(px(S_12))
                        .pb(px(10.0))
                        .border_b_1()
                        .border_color(palette.line())
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_12))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_6))
                                        .child(
                                            div()
                                                .size(px(6.0))
                                                .rounded(px(R_FULL))
                                                .bg(header.accent)
                                                .flex_none(),
                                        )
                                        .child(
                                            div()
                                                .min_w_0()
                                                .truncate()
                                                .text_size(px(FS_14))
                                                .font_weight(FW_STRONG)
                                                .text_color(palette.text())
                                                .child(header.title),
                                        )
                                        .when_some(header.badge, |el, (txt, col)| {
                                            el.child(popover_badge(txt, col, palette))
                                        }),
                                )
                                .when_some(header.subtitle, |el, subtitle| {
                                    el.child(
                                        div()
                                            .text_size(px(FS_11))
                                            .text_color(palette.text_subtle())
                                            .truncate()
                                            .child(subtitle),
                                    )
                                }),
                        )
                        .when_some(header.meta, |el, meta| {
                            el.child(
                                div()
                                    .flex_none()
                                    .px(px(S_8))
                                    .py(px(2.0))
                                    .rounded(px(R_FULL))
                                    .bg(palette.wash())
                                    .text_size(px(FS_11))
                                    .text_color(palette.text_subtle())
                                    .child(meta),
                            )
                        }),
                )
                .when_some(filter, |el, query| {
                    let is_empty = query.trim().is_empty();
                    el.child(
                        div()
                            .px(px(14.0))
                            .py(px(S_6))
                            .border_b_1()
                            .border_color(palette.line())
                            .flex()
                            .items_center()
                            .gap(px(S_6))
                            .child(icon(LucideIcon::Search, 13.0, palette.text_subtle()))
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
                                    div()
                                        .flex_none()
                                        .text_size(px(FS_11))
                                        .text_color(palette.text_subtle())
                                        .child("Backspace 删除"),
                                )
                            }),
                    )
                })
                // 模型列表
                .child(
                    div()
                        .px(px(S_6))
                        .py(px(S_6))
                        .min_h(px(layout.max_list_height.min(112.0)))
                        .max_h(px(layout.max_list_height))
                        .id("nc-model-list")
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(S_4))
                        .when(!has_rows, |el| {
                            el.when_some(empty, |el, empty| {
                                el.child(
                                    div()
                                        .flex()
                                        .flex_1()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .child(empty),
                                )
                            })
                        })
                        .when(has_rows, |el| el.children(layout.rows)),
                )
                // 参数区
                .when(!layout.controls.is_empty(), |el| {
                    el.child(
                        div()
                            .border_t_1()
                            .border_color(palette.line())
                            .px(px(14.0))
                            .py(px(10.0))
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .children(layout.controls),
                    )
                })
                .child(div().h(px(1.0)).w_full().bg(palette.line()))
                // 底部状态栏
                .child(layout.footer),
        )
        .into_any_element()
}

/// 底部状态栏：左侧生效说明，右侧当前实时模型与键盘提示。
pub fn model_switcher_notice_footer(
    notice: impl Into<SharedString>,
    detail: Option<SharedString>,
    show_keys: bool,
    palette: &FmPalette,
) -> AnyElement {
    div()
        .px(px(14.0))
        .py(px(S_8))
        .bg(palette.surface())
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .text_size(px(FS_11))
        .text_color(palette.text_subtle())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S_6))
                .min_w_0()
                .child(icon(LucideIcon::Info, 12.0, palette.text_subtle()))
                .child(div().truncate().child(notice.into())),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S_6))
                .when_some(detail, |el, d| {
                    el.child(
                        div()
                            .max_w(px(190.0))
                            .truncate()
                            .mono_font()
                            .text_size(px(FS_11))
                            .text_color(palette.text_muted())
                            .child(d),
                    )
                })
                .when(show_keys, |el| {
                    el.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(S_2))
                            .child(keycap("↑↓", palette))
                            .child(keycap("↵", palette)),
                    )
                }),
        )
        .into_any_element()
}
