//! 轻量 Toast / 提示条组件。

use super::*;

use crate::theme::FS_12;

/// Toast 语义色调。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToastTone {
    #[default]
    Info,
    Success,
    Warning,
    Danger,
}

/// 解析 Toast 状态点颜色。
pub fn toast_dot_color(tone: ToastTone, palette: &FmPalette) -> Rgba {
    match tone {
        ToastTone::Info => palette.diff_unique(),
        ToastTone::Success => palette.success,
        ToastTone::Warning => palette.warning,
        ToastTone::Danger => palette.danger,
    }
}

/// 轻量提示条：调用方可通过返回的 `Stateful<Div>` 继续追加操作按钮（如“撤销”）。
pub fn toast(
    id: impl Into<SharedString>,
    message: impl Into<SharedString>,
    tone: ToastTone,
    palette: &FmPalette,
) -> Stateful<Div> {
    let dot = toast_dot_color(tone, palette);
    div()
        .id(id.into())
        .role(gpui::Role::Alert)
        .px(px(S_8))
        .py(px(S_2))
        .rounded(px(R_8))
        .bg(palette.overlay())
        .border_1()
        .border_color(palette.line())
        .shadow(palette.elev_float())
        .flex()
        .items_center()
        .gap(px(S_8))
        .text_size(px(FS_12))
        .child(div().size(px(6.0)).rounded(px(R_FULL)).bg(dot).flex_none())
        .child(div().text_color(palette.text()).child(message.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_tone_colors_follow_semantic_tokens() {
        let p = FmPalette::for_theme(crate::theme::KitThemeMode::Dark);
        assert_eq!(toast_dot_color(ToastTone::Info, &p), p.diff_unique());
        assert_eq!(toast_dot_color(ToastTone::Success, &p), p.success);
        assert_eq!(toast_dot_color(ToastTone::Warning, &p), p.warning);
        assert_eq!(toast_dot_color(ToastTone::Danger, &p), p.danger);
    }
}
