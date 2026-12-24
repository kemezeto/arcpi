//! `arcpi-kit` 通用 UI 组件（按职责拆分为 `button`、`control`、`surface`、`feedback`、`model_picker`（模型切换弹窗组件）、`telemetry_popovers`）。

use gpui::{
    canvas, div, point, prelude::*, px, Animation, AnimationExt as _, Div, PathBuilder, Rgba,
    SharedString, Stateful,
};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::icons::{lucide, LucideIcon};
use crate::theme::{
    FmPalette, FS_12, FS_14, H_CTL, H_CTL_MD, H_CTL_SM, H_CTL_XS, ICON, ICON_SM, MENU_INSET, R_12,
    R_4, R_8, R_FULL, SEGMENT_RADIUS, SWITCH_H, SWITCH_THUMB, SWITCH_W, S_12, S_2, S_20, S_4, S_6,
    S_8,
};

mod button;
mod control;
mod feedback;
mod model_picker;
mod surface;
mod telemetry_popovers;
mod tooltip;

pub use button::{
    button, icon, icon_aria_label, icon_button, os_icon, tinted_icon, ButtonSize, ButtonVariant,
    IconButtonSize,
};
pub use control::{keycap, segment_item, segmented_track, switch, switch_disabled};
pub use feedback::{
    animated_arc_spinner, animated_chevron, animated_dot_wave, animated_pulse_dot,
    animated_shimmer_bar, animated_typing_cursor, blinking_caret, check_mark,
    circular_progress_ring, ring_arc_endpoint,
};
pub use model_picker::{
    model_rating_meter, model_switcher_card, model_switcher_notice_footer, model_switcher_rail_tab,
    model_switcher_row, model_switcher_settings_button, popover_badge, ModelChip, ModelRating,
    ModelSwitcherHeader, ModelSwitcherLayout, ModelSwitcherModel,
};
pub use surface::{card, dialog_surface, menu_row, menu_surface, side_rule};
pub use telemetry_popovers::{
    context_popover_card, normalized_avg_ratio, speed_popover_card, ContextPopoverProps,
    ContextSegment, SpeedPopoverProps,
};
pub use tooltip::tooltip_view;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_button_sizes_match_arke_metrics() {
        assert_eq!(IconButtonSize::Small.metrics(), (20.0, 4.0, 12.0));
        assert_eq!(IconButtonSize::Compact.metrics(), (24.0, 4.0, 16.0));
        assert_eq!(IconButtonSize::Medium.metrics(), (26.0, 8.0, 16.0));
        assert_eq!(IconButtonSize::Large.metrics(), (32.0, 8.0, 16.0));
    }

    #[test]
    fn ring_arc_endpoint_starts_at_top_and_sweeps_clockwise() {
        let (x0, y0, l0) = ring_arc_endpoint(10.0, 10.0, 5.0, 0.0);
        assert!((x0 - 10.0).abs() < 1e-4 && (y0 - 5.0).abs() < 1e-4 && !l0);

        let (x25, y25, l25) = ring_arc_endpoint(10.0, 10.0, 5.0, 25.0);
        assert!((x25 - 15.0).abs() < 1e-4 && (y25 - 10.0).abs() < 1e-4 && !l25);

        let (x50, y50, l50) = ring_arc_endpoint(10.0, 10.0, 5.0, 50.0);
        assert!((x50 - 10.0).abs() < 1e-4 && (y50 - 15.0).abs() < 1e-4 && !l50);

        let (x75, y75, l75) = ring_arc_endpoint(10.0, 10.0, 5.0, 75.0);
        assert!((x75 - 5.0).abs() < 1e-4 && (y75 - 10.0).abs() < 1e-4 && l75);
    }

    #[test]
    fn icon_aria_labels_cover_every_lucide_icon() {
        for glyph in LucideIcon::ALL {
            assert!(!icon_aria_label(*glyph).trim().is_empty());
        }
    }

    #[test]
    fn normalized_avg_ratio_handles_empty_and_normal_samples() {
        assert_eq!(normalized_avg_ratio(&[]), 0.0);
        let ratio = normalized_avg_ratio(&[2, 2, 1, 2, 2, 1, 8, 1, 1, 1, 1, 1]);
        assert!(ratio > 0.2 && ratio < 0.3);
        assert!(normalized_avg_ratio(&[10, 10]) > 0.9);
    }
}
