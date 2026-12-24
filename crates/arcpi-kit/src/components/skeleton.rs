//! 骨架屏占位组件。

use super::*;

use crate::motion::repeat_duration;

/// 骨架呼吸透明度曲线（`t` 为 `0..=1` 的循环相位）。
pub fn skeleton_opacity(t: f32) -> f32 {
    let wave = 0.5 - 0.5 * (t.clamp(0.0, 1.0) * TAU).cos();
    0.55 + 0.45 * wave
}

/// 骨架占位块（圆角灰块，正常模式带低频微光呼吸；reduce-motion 下静态）。
pub fn skeleton(
    id: impl Into<SharedString>,
    width_px: f32,
    height_px: f32,
    radius_px: f32,
    palette: &FmPalette,
) -> impl IntoElement {
    let block = div()
        .w(px(width_px.max(1.0)))
        .h(px(height_px.max(1.0)))
        .rounded(px(radius_px.max(0.0)))
        .bg(palette.wash_strong())
        .flex_none();
    match repeat_duration(Duration::from_millis(1400)) {
        Some(duration) => block
            .with_animation(id.into(), Animation::new(duration).repeat(), |el, t| {
                el.opacity(skeleton_opacity(t))
            })
            .into_any_element(),
        None => block.into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skeleton_opacity_stays_within_breath_range() {
        assert!((skeleton_opacity(0.0) - 0.55).abs() < 1e-4);
        assert!((skeleton_opacity(0.5) - 1.0).abs() < 1e-4);
        assert!((skeleton_opacity(1.0) - 0.55).abs() < 1e-4);
        assert!(skeleton_opacity(0.25) > 0.55 && skeleton_opacity(0.25) < 1.0);
    }
}
