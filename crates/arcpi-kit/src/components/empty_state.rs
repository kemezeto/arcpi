//! 空态 / 无结果占位组件。

use super::*;

use crate::theme::{FS_12, FS_13, FW_STRONG, S_16};

/// 渲染居中空态块（可选图标、标题与描述）；调用方可在返回元素外再包裹动作按钮。
pub fn empty_state(
    glyph: Option<LucideIcon>,
    title: impl Into<SharedString>,
    description: Option<SharedString>,
    palette: &FmPalette,
) -> impl IntoElement {
    let title: SharedString = title.into();
    div()
        .w_full()
        .px(px(S_16))
        .py(px(S_20))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(S_6))
        .when_some(glyph, |el, g| {
            el.child(
                div()
                    .mb(px(S_2))
                    .flex_none()
                    .child(icon(g, 28.0, palette.text_subtle())),
            )
        })
        .child(
            div()
                .text_size(px(FS_13))
                .font_weight(FW_STRONG)
                .text_color(palette.text_muted())
                .child(title),
        )
        .when_some(description, |el, desc| {
            el.child(
                div()
                    .max_w(px(420.0))
                    .text_center()
                    .text_size(px(FS_12))
                    .text_color(palette.text_subtle())
                    .child(desc),
            )
        })
}
