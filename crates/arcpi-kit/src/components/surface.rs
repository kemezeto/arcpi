//! 卡片、弹窗、菜单表面、菜单行与侧栏细分割线。

use super::*;

/// Arke 圆角卡片（设置组、主页卡片、预览纸张）。
pub fn card(palette: &FmPalette) -> Div {
    div()
        .rounded(px(R_8))
        .border_1()
        .border_color(palette.line())
        .bg(palette.card())
}

/// Arke 弹窗/浮层容器（`r_12` + `overlay()` + `elev_3()` 阴影）。
pub fn dialog_surface(width_px: f32, palette: &FmPalette) -> Div {
    div()
        .w(px(width_px))
        .rounded(px(R_12))
        .bg(palette.overlay())
        .border_1()
        .border_color(palette.line())
        .shadow(palette.elev_3())
        .flex()
        .flex_col()
}

/// Arke 菜单浮层容器（`r_12` + `MENU_INSET=4` + `overlay()` + `elev_menu()`，内行 `r_8` 无间距）。
pub fn menu_surface(width_px: f32, palette: &FmPalette) -> Div {
    div()
        .w(px(width_px))
        .p(px(MENU_INSET))
        .rounded(px(R_12))
        .bg(palette.overlay())
        .shadow(palette.elev_menu())
        .flex()
        .flex_col()
}

/// Arke 菜单行（30px 高，左侧图标/勾选 + 文案 + 可选快捷键徽标）。
pub fn menu_row(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    glyph: Option<LucideIcon>,
    checked: bool,
    shortcut: Option<&'static str>,
    palette: &FmPalette,
) -> Stateful<Div> {
    let fg = if checked {
        palette.text()
    } else {
        palette.text_muted()
    };
    let hover_bg = palette.wash();
    let text_hi = palette.text();
    let label: SharedString = label.into();
    let aria = label.clone();

    div()
        .id(id.into())
        .role(gpui::Role::MenuItem)
        .aria_label(aria)
        .aria_selected(checked)
        .h(px(H_CTL_MD))
        .px(px(S_8))
        .rounded(px(R_8))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_8))
        .bg(if checked {
            palette.wash_strong()
        } else {
            palette.clear().into()
        })
        .text_size(px(FS_14))
        .text_color(fg)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg).text_color(text_hi))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S_8))
                .when_some(glyph, |el, g| {
                    el.child(icon(
                        g,
                        14.0,
                        if checked {
                            palette.signal()
                        } else {
                            g.semantic_tint(palette)
                                .unwrap_or_else(|| palette.text_subtle())
                        },
                    ))
                })
                .child(label),
        )
        .when_some(shortcut, |el, k| el.child(keycap(k, palette)))
}

/// Arke 侧栏分区极细分割线（9px 高区域内居中 1px hairline）。
pub fn side_rule(palette: &FmPalette) -> impl IntoElement {
    div()
        .h(px(crate::theme::SIDE_RULE_H))
        .w_full()
        .px(px(S_8))
        .flex()
        .items_center()
        .child(div().h(px(1.0)).w_full().bg(palette.line()))
}
