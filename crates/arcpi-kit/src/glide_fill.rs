//! 共享滑动悬停高亮（Glide Fill）：列表/导航菜单共用一个弹簧跟随背景块，消除逐行闪烁。
//!
//! 仅使用 `motion::SpringValue` 与原生绝对定位块实现，零新增依赖。

use gpui::{div, prelude::*, px, AnyElement, Rgba, Window};

use crate::motion::{SpringSpec, SpringValue};
use crate::theme::R_ROW;

/// 单容器共享悬停滑块状态（保存目标行位置与弹簧动画进度）。
#[derive(Debug, Clone)]
pub struct GlideFillState {
    y: SpringValue,
    h: SpringValue,
    opacity: SpringValue,
    hovered_key: Option<String>,
    initialized: bool,
}

impl Default for GlideFillState {
    fn default() -> Self {
        Self::new()
    }
}

impl GlideFillState {
    pub fn new() -> Self {
        Self {
            y: SpringValue::new(0.0, SpringSpec::SNAPPY),
            h: SpringValue::new(0.0, SpringSpec::SNAPPY),
            opacity: SpringValue::new(0.0, SpringSpec::SNAPPY),
            hovered_key: None,
            initialized: false,
        }
    }

    /// 指针移入某一行时更新滑块目标位置（首次显现时立即对齐避免从 `(0, 0)` 飞入）。
    pub fn point_at(&mut self, key: impl Into<String>, top_px: f32, height_px: f32) {
        let key = key.into();
        let h = height_px.max(0.0);
        if !self.initialized || self.opacity.value <= 0.02 {
            self.y.snap_to(top_px);
            self.h.snap_to(h);
            self.initialized = true;
        } else {
            self.y.set_target(top_px);
            self.h.set_target(h);
        }
        self.opacity.set_target(1.0);
        self.hovered_key = Some(key);
    }

    /// 指针离开列表容器时平滑淡出。
    pub fn clear(&mut self) {
        self.opacity.set_target(0.0);
        self.hovered_key = None;
    }

    pub fn hovered_key(&self) -> Option<&str> {
        self.hovered_key.as_deref()
    }

    /// 推进三路弹簧并返回本帧渲染快照 `(top_px, height_px, opacity)`。
    pub fn tick(&mut self, window: &mut Window) -> (f32, f32, f32) {
        let y = self.y.tick(window);
        let h = self.h.tick(window).max(0.0);
        let a = self.opacity.tick(window).clamp(0.0, 1.0);
        (y, h, a)
    }

    pub fn snapshot(&self) -> (f32, f32, f32) {
        (
            self.y.value,
            self.h.value.max(0.0),
            self.opacity.value.clamp(0.0, 1.0),
        )
    }
}

/// 计算行尾快捷操作图标与共享滑块高亮的垂直重叠透明度，确保图标随滑块同步淡入淡出。
pub fn glide_row_action_opacity(
    glide_y: f32,
    glide_h: f32,
    glide_opacity: f32,
    row_y: f32,
    row_h: f32,
) -> f32 {
    if glide_opacity <= 0.01 || glide_h <= 1.0 || row_h <= 1.0 {
        return 0.0;
    }
    let overlap_top = glide_y.max(row_y);
    let overlap_bottom = (glide_y + glide_h).min(row_y + row_h);
    let overlap = (overlap_bottom - overlap_top).max(0.0);
    let ratio = (overlap / row_h).clamp(0.0, 1.0);
    ((ratio - 0.35) / 0.65).clamp(0.0, 1.0) * glide_opacity
}

/// 渲染共享滑块背景层（置于相对定位列表容器的首个绝对定位子节点）。
pub fn render_glide_fill_layer(
    top_px: f32,
    height_px: f32,
    opacity: f32,
    inset_x_px: f32,
    color: Rgba,
) -> AnyElement {
    render_glide_fill_layer_x(top_px, height_px, opacity, inset_x_px, inset_x_px, color)
}

/// 左右不同内边距的共享滑块背景层。
pub fn render_glide_fill_layer_x(
    top_px: f32,
    height_px: f32,
    opacity: f32,
    left_px: f32,
    right_px: f32,
    color: Rgba,
) -> AnyElement {
    if opacity <= 0.01 || height_px <= 1.0 {
        return div().into_any_element();
    }
    div()
        .absolute()
        .left(px(left_px))
        .right(px(right_px))
        .top(px(top_px))
        .h(px(height_px))
        .rounded(px(R_ROW))
        .bg(color.alpha(color.a * opacity))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glide_fill_snaps_on_first_hover_and_tracks_key() {
        let mut glide = GlideFillState::new();
        assert!(glide.hovered_key().is_none());
        glide.point_at("cat-general", 42.0, 32.0);
        let (y, h, _) = glide.snapshot();
        assert!((y - 42.0).abs() < 1e-3);
        assert!((h - 32.0).abs() < 1e-3);
        assert_eq!(glide.hovered_key(), Some("cat-general"));

        glide.clear();
        assert!(glide.hovered_key().is_none());
    }

    #[test]
    fn glide_row_action_opacity_tracks_highlight_overlap() {
        // 不重叠或滑块未显现时完全隐藏
        assert_eq!(glide_row_action_opacity(0.0, 32.0, 1.0, 64.0, 32.0), 0.0);
        assert_eq!(glide_row_action_opacity(64.0, 32.0, 0.0, 64.0, 32.0), 0.0);
        // 重叠不超过 35% 时仍隐藏（避免提前闪现）
        assert_eq!(glide_row_action_opacity(43.2, 32.0, 1.0, 64.0, 32.0), 0.0);
        // 重叠 35% -> 100% 期间平滑渐显
        let mid = glide_row_action_opacity(54.0, 32.0, 1.0, 64.0, 32.0);
        assert!(mid > 0.0 && mid < 1.0, "expected mid opacity, got {mid}");
        // 完全重叠时等于滑块自身透明度
        assert!((glide_row_action_opacity(64.0, 32.0, 0.8, 64.0, 32.0) - 0.8).abs() < 1e-5);
    }
}
