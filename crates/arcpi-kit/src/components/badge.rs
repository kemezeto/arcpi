//! 紧凑徽章 / 胶囊组件。

use super::*;

use crate::theme::{FS_11, FW_STRONG};

/// 徽章语义色调。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BadgeTone {
    #[default]
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
    Info,
}

/// 解析徽章的前景/背景色（背景为语义色 12% 叠色）。
pub fn badge_colors(tone: BadgeTone, palette: &FmPalette) -> (Rgba, Rgba) {
    match tone {
        BadgeTone::Neutral => (palette.text_muted(), palette.wash()),
        BadgeTone::Accent => (palette.signal(), palette.signal_wash()),
        BadgeTone::Success => (palette.success, palette.success.alpha(0.12)),
        BadgeTone::Warning => (palette.warning, palette.warning.alpha(0.12)),
        BadgeTone::Danger => (palette.danger, palette.danger_wash(false)),
        BadgeTone::Info => (palette.diff_unique(), palette.diff_unique().alpha(0.12)),
    }
}

fn badge_with_colors(label: impl Into<SharedString>, fg: Rgba, bg: Rgba) -> impl IntoElement {
    div()
        .px(px(S_6))
        .py(px(1.5))
        .rounded(px(R_FULL))
        .bg(bg)
        .text_size(px(FS_11))
        .font_weight(FW_STRONG)
        .text_color(fg)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S_4))
        .child(label.into())
}

/// 语义色调徽章。
pub fn badge(
    label: impl Into<SharedString>,
    tone: BadgeTone,
    palette: &FmPalette,
) -> impl IntoElement {
    let (fg, bg) = badge_colors(tone, palette);
    badge_with_colors(label, fg, bg)
}

/// 解析自定义色徽章的前景/背景色（背景为原色 12% 透明）。
pub fn tinted_colors(color: Rgba) -> (Rgba, Rgba) {
    (color, color.alpha(0.12))
}

/// 自定义色徽章：前景为原色，背景为原色 12% 透明。
pub fn badge_tinted(label: impl Into<SharedString>, color: Rgba) -> impl IntoElement {
    let (fg, bg) = tinted_colors(color);
    badge_with_colors(label, fg, bg)
}

/// 图标 + 标签徽章。
pub fn badge_with_icon(
    glyph: LucideIcon,
    label: impl Into<SharedString>,
    tone: BadgeTone,
    palette: &FmPalette,
) -> impl IntoElement {
    let (fg, bg) = badge_colors(tone, palette);
    div()
        .px(px(S_6))
        .py(px(1.5))
        .rounded(px(R_FULL))
        .bg(bg)
        .text_size(px(FS_11))
        .font_weight(FW_STRONG)
        .text_color(fg)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S_4))
        .child(icon(glyph, 11.0, fg))
        .child(label.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_tones_resolve_theme_aware_colors() {
        for theme in crate::theme::ArkeTheme::ALL {
            let p = FmPalette::for_arke_theme(theme);
            assert_eq!(
                badge_colors(BadgeTone::Neutral, &p),
                (p.text_muted(), p.wash())
            );
            assert_eq!(
                badge_colors(BadgeTone::Danger, &p),
                (p.danger, p.danger_wash(false))
            );
            let (fg, bg) = badge_colors(BadgeTone::Accent, &p);
            assert_eq!(fg, p.signal());
            assert!(bg.a > 0.0 && bg.a < 1.0);
        }
    }

    #[test]
    fn badge_tinted_uses_twelve_percent_background() {
        let p = FmPalette::for_theme(crate::theme::KitThemeMode::Dark);
        let color = p.signal();
        let (fg, bg) = tinted_colors(color);
        assert_eq!(fg, color);
        assert!((bg.a - 0.12).abs() < 1e-5);
    }
}
