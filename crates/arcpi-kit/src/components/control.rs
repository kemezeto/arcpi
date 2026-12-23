//! 分段控制器、拨动开关与快捷键徽章。

use super::*;

/// Arke 分段控制器凹陷轨道（对齐 `arke-ui-src/components/segmented.rs`）。
pub fn segmented_track(palette: &FmPalette) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S_2))
        .p(px(S_2))
        .rounded(px(R_8))
        .bg(palette.segment_track())
}

/// Arke 分段控制器单个选项（激活项抬起并附带 `elev_thumb` 阴影，圆角 `R_8 - S_2 = 6px`）。
pub fn segment_item(
    id: impl Into<SharedString>,
    glyph: Option<LucideIcon>,
    label: Option<&'static str>,
    active: bool,
    palette: &FmPalette,
) -> Stateful<Div> {
    let fg = if active {
        palette.text()
    } else {
        palette.text_subtle()
    };
    let hover_bg = palette.wash();
    let text_hi = palette.text();
    let pad_x = if label.is_some() { S_8 } else { S_6 };

    let mut el = div()
        .id(id.into())
        .role(gpui::Role::RadioButton)
        .aria_selected(active)
        .aria_label(label.unwrap_or("选项"))
        .h(px(H_CTL_SM))
        .px(px(pad_x))
        .rounded(px(SEGMENT_RADIUS))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(S_4))
        .text_size(px(FS_12))
        .text_color(fg)
        .cursor_pointer();

    if active {
        el = el.bg(palette.segment_thumb()).shadow(palette.elev_thumb());
    } else {
        el = el
            .hover(move |s| s.bg(hover_bg).text_color(text_hi))
            .active({
                let strong = palette.wash_strong();
                move |s| s.bg(strong)
            });
    }

    el.when_some(glyph, |el, g| {
        el.child(icon(g, 14.0, g.semantic_tint(palette).unwrap_or(fg)))
    })
    .when_some(label, |el, t| el.child(t))
}

/// Arke 拨动开关（严格对齐 `docs/design.md`：`40×20`，`14px` 滑块）。
pub fn switch(id: impl Into<SharedString>, on: bool, palette: &FmPalette) -> Stateful<Div> {
    div()
        .id(id.into())
        .role(gpui::Role::Switch)
        .aria_label("开关")
        .aria_value(if on { "开" } else { "关" })
        .w(px(SWITCH_W))
        .h(px(SWITCH_H))
        .px(px(3.0))
        .rounded(px(R_FULL))
        .flex()
        .flex_none()
        .items_center()
        .when(on, |el| el.justify_end().bg(palette.signal()))
        .when(!on, |el| {
            el.justify_start()
                .bg(palette.wash_strong())
                .border_1()
                .border_color(palette.line_strong())
        })
        .cursor_pointer()
        .child(div().size(px(SWITCH_THUMB)).rounded(px(R_FULL)).bg(if on {
            palette.on_accent
        } else {
            palette.text_muted()
        }))
}

/// 未接入真实行为的设置开关：保留视觉状态但明确禁用，避免出现“可点但无效”的死开关。
pub fn switch_disabled(
    id: impl Into<SharedString>,
    on: bool,
    palette: &FmPalette,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .role(gpui::Role::Switch)
        .aria_label("未接入的开关")
        .aria_value(if on { "开" } else { "关" })
        .w(px(SWITCH_W))
        .h(px(SWITCH_H))
        .px(px(3.0))
        .rounded(px(R_FULL))
        .flex()
        .flex_none()
        .items_center()
        .opacity(0.45)
        .when(on, |el| el.justify_end().bg(palette.wash_strong()))
        .when(!on, |el| {
            el.justify_start()
                .bg(palette.wash())
                .border_1()
                .border_color(palette.line())
        })
        .cursor_not_allowed()
        .child(div().size(px(SWITCH_THUMB)).rounded(px(R_FULL)).bg(if on {
            palette.text_subtle()
        } else {
            palette.text_disabled()
        }))
}

/// Arke 快捷键键帽（严格对齐 `docs/design.md`：`12px` 字号，`wash_strong` 底块，`text_muted` 文字）。
pub fn keycap(label: impl Into<SharedString>, palette: &FmPalette) -> impl IntoElement {
    div()
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(R_4))
        .bg(palette.wash_strong())
        .text_size(px(FS_12))
        .text_color(palette.text_muted())
        .child(label.into())
}
