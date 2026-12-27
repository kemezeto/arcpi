//! 设置页「外观 → 界面主题」紧凑色卡选择器。

use gpui::{div, prelude::*, px, AnyElement, Context, SharedString};

use crate::components::icon;
use crate::icons::LucideIcon;
use crate::shell::ArcPiShell;
use crate::theme::{
    ArkeTheme, FmPalette, FS_11, FS_12, FS_13, FS_14, FW_STRONG, R_4, R_8, S_12, S_16, S_2, S_4,
    S_6, S_8,
};

pub(crate) fn render_theme_picker(
    theme: ArkeTheme,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    div()
        .w_full()
        .px(px(S_16))
        .py(px(S_8))
        .flex()
        .flex_col()
        .gap(px(S_8))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S_12))
                .child(icon(LucideIcon::Palette, 15.0, palette.text_muted()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .child(
                            div()
                                .text_size(px(FS_14))
                                .text_color(palette.text())
                                .child("界面主题"),
                        )
                        .child(
                            div()
                                .text_size(px(FS_13))
                                .text_color(palette.text_subtle())
                                .child("六套配色方案（暗色 / 浅色），点击色卡即时切换"),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(S_6))
                .children(ArkeTheme::ALL.into_iter().map(|t| {
                    let preview = FmPalette::for_arke_theme(t);
                    let selected = theme == t;
                    let swatch = |color: gpui::Rgba, width: f32| {
                        div()
                            .h(px(12.0))
                            .w(px(width))
                            .rounded(px(R_4))
                            .bg(color)
                            .border_1()
                            .border_color(palette.line())
                    };
                    div()
                        .id(SharedString::from(format!("theme-opt-{}", t.label())))
                        .role(gpui::Role::Button)
                        .aria_label(t.label())
                        .aria_selected(selected)
                        .w(px(116.0))
                        .p(px(S_6))
                        .rounded(px(R_8))
                        .border_1()
                        .border_color(if selected {
                            palette.signal_line()
                        } else {
                            palette.line()
                        })
                        .bg(if selected {
                            palette.wash()
                        } else {
                            palette.surface()
                        })
                        .flex()
                        .flex_col()
                        .gap(px(S_4))
                        .cursor_pointer()
                        .hover(move |s| s.border_color(palette.line_strong()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_arke_theme_pub(t, cx);
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S_2))
                                .child(swatch(preview.frame(), 26.0))
                                .child(swatch(preview.surface(), 26.0))
                                .child(swatch(preview.overlay(), 20.0))
                                .child(swatch(preview.signal(), 14.0)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(S_2))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(S_2))
                                        .child(
                                            div()
                                                .text_size(px(FS_12))
                                                .font_weight(FW_STRONG)
                                                .text_color(if selected {
                                                    palette.text()
                                                } else {
                                                    palette.text_muted()
                                                })
                                                .truncate()
                                                .child(t.label()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(FS_11))
                                                .text_color(palette.text_subtle())
                                                .truncate()
                                                .child(t.description()),
                                        ),
                                )
                                .when(selected, |el| {
                                    el.child(icon(LucideIcon::SquareCheck, 12.0, palette.signal()))
                                }),
                        )
                })),
        )
        .into_any_element()
}
