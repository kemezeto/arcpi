//! 通用模型切换弹窗组件（零业务依赖，支持左侧 Agent 轨道、评级条、实时状态徽章与底部参数区）。

use gpui::{div, prelude::*, px, AnyElement, Div, Rgba, SharedString, Stateful};

use crate::components::{check_mark, icon};
use crate::icons::LucideIcon;
use crate::theme::{
    FmPalette, UiFont as _, FS_11, FS_12, FS_13, FW_STRONG, R_12, R_4, R_8, R_FULL, S_2, S_4, S_6,
    S_8,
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

/// 弹窗右上角紧凑状态胶囊（如「运行中」「下次启动生效」「新会话默认」）。
pub fn popover_badge(
    label: impl Into<SharedString>,
    color: Rgba,
    palette: &FmPalette,
) -> AnyElement {
    div()
        .px(px(S_6))
        .py(px(1.5))
        .rounded(px(R_4))
        .bg(palette.wash())
        .border_1()
        .border_color(palette.line())
        .text_size(px(FS_11))
        .text_color(color)
        .flex_none()
        .child(label.into())
        .into_any_element()
}

/// 带淡色语义底的高亮胶囊（仅用于不透明色如品牌色 `accent` / 警告色）。
pub fn tinted_badge(label: impl Into<SharedString>, color: Rgba) -> AnyElement {
    div()
        .px(px(S_6))
        .py(px(1.5))
        .rounded(px(R_4))
        .bg(color.alpha(0.12))
        .text_size(px(FS_11))
        .text_color(color)
        .flex_none()
        .child(label.into())
        .into_any_element()
}

/// 单条模型选项行（调用方通过返回的 `Stateful<Div>` 挂载 `.on_click(...)`）。
#[derive(Debug, Clone)]
pub struct ModelRowSpec {
    pub id: SharedString,
    pub name: SharedString,
    pub desc: SharedString,
    pub icon_path: &'static str,
    pub accent: Rgba,
    pub selected: bool,
    pub running_badge: bool,
    pub speed: u8,
    pub quality: u8,
    pub cost: u8,
}

pub fn model_option_row(spec: ModelRowSpec, palette: &FmPalette) -> Stateful<Div> {
    let selected = spec.selected;
    let accent = spec.accent;
    div()
        .id(spec.id)
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(R_8))
        .bg(if selected {
            palette.wash()
        } else {
            palette.clear().into()
        })
        .border_1()
        .border_color(if selected {
            palette.line()
        } else {
            palette.clear().into()
        })
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_8))
        .cursor_pointer()
        .when(!selected, |el| el.hover(|s| s.bg(palette.wash())))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(S_8))
                .child(
                    gpui::svg()
                        .path(spec.icon_path)
                        .size(px(15.0))
                        .flex_none()
                        .text_color(accent),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(1.5))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S_4))
                                .text_size(px(FS_13))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child(div().min_w_0().truncate().child(spec.name))
                                .when(selected, |el| el.child(check_mark(11.0, accent)))
                                .when(spec.running_badge, |el| {
                                    el.child(tinted_badge("运行中", accent))
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .truncate()
                                .child(spec.desc),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S_8))
                .child(model_rating_meter(spec.speed, selected, accent, palette))
                .child(model_rating_meter(spec.quality, selected, accent, palette))
                .child(model_rating_meter(spec.cost, selected, accent, palette)),
        )
}

/// 双栏模型切换器外框（左侧 Agent 轨道 + 右侧表头/模型列表/参数或说明尾栏）。
pub struct ModelPickerLayout {
    pub width: f32,
    pub agent_title: SharedString,
    pub mode_badge: Option<(SharedString, Rgba)>,
    pub rail_tabs: Vec<AnyElement>,
    pub settings_btn: AnyElement,
    pub rows: Vec<AnyElement>,
    pub footer: AnyElement,
}

pub fn model_picker_card(layout: ModelPickerLayout, palette: &FmPalette) -> AnyElement {
    div()
        .w(px(layout.width))
        .rounded(px(R_12))
        .bg(palette.overlay())
        .border_1()
        .border_color(palette.line())
        .shadow(palette.elev_menu())
        .flex()
        .overflow_hidden()
        // 左侧 Agent 图标轨道
        .child(
            div()
                .w(px(50.0))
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
                // 表头：Agent 标题 + 状态胶囊 + 评级列名
                .child(
                    div()
                        .px(px(14.0))
                        .pt(px(10.0))
                        .pb(px(S_6))
                        .border_b_1()
                        .border_color(palette.line())
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_8))
                        .child(
                            div()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(S_6))
                                .child(
                                    div()
                                        .text_size(px(FS_13))
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text())
                                        .truncate()
                                        .child(layout.agent_title),
                                )
                                .when_some(layout.mode_badge, |el, (txt, col)| {
                                    el.child(popover_badge(txt, col, palette))
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(S_8))
                                .text_size(px(FS_11))
                                .text_color(palette.text_subtle())
                                .child(div().w(px(40.0)).flex().justify_center().child("速度"))
                                .child(div().w(px(40.0)).flex().justify_center().child("质量"))
                                .child(div().w(px(40.0)).flex().justify_center().child("成本")),
                        ),
                )
                // 模型列表
                .child(
                    div()
                        .px(px(S_6))
                        .py(px(S_6))
                        .min_h(px(164.0))
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .children(layout.rows),
                )
                // 底部参数或生效说明区
                .child(div().h(px(1.0)).w_full().bg(palette.line()))
                .child(layout.footer),
        )
        .into_any_element()
}

/// 活跃会话内切换模型的简洁说明底栏（如实告知当前生效时机）。
pub fn model_picker_notice_footer(
    live_model: Option<&str>,
    notice: impl Into<SharedString>,
    palette: &FmPalette,
) -> AnyElement {
    div()
        .px(px(14.0))
        .py(px(S_8))
        .bg(palette.surface())
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_8))
        .text_size(px(FS_11))
        .text_color(palette.text_subtle())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S_4))
                .min_w_0()
                .child(icon(LucideIcon::Info, 12.0, palette.text_subtle()))
                .child(div().truncate().child(notice.into())),
        )
        .when_some(live_model, |el, m| {
            el.child(
                div()
                    .mono_font()
                    .text_size(px(FS_11))
                    .text_color(palette.text_muted())
                    .flex_none()
                    .child(m.to_owned()),
            )
        })
        .into_any_element()
}
