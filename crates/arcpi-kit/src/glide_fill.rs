//! 共享滑动悬停高亮（Glide Fill）：列表/导航菜单共用一个弹簧跟随背景块，消除逐行闪烁。
//!
//! 仅使用 `motion::SpringValue` 与原生绝对定位块实现，零新增依赖。

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    canvas, div, point, prelude::*, px, quad, size, AnyElement, BorderStyle, Bounds, Pixels, Rgba,
    Window,
};

use crate::motion::{ease_out_cubic, reduce_motion, SpringSpec, SpringValue, BASE};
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
        return div().absolute().size_0().into_any_element();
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

fn blend_rgba(from: Rgba, to: Rgba, t: f32) -> Rgba {
    let u = 1.0 - t;
    Rgba {
        r: from.r * u + to.r * t,
        g: from.g * u + to.g * t,
        b: from.b * u + to.b * t,
        a: from.a * u + to.a * t,
    }
}

/// 激活焦点滑行块外观（对齐 Arke `motion::Look`）。
#[derive(Clone, Copy, Debug)]
pub struct GlideLook {
    pub fill: Rgba,
    pub line: Option<Rgba>,
    pub radius: f32,
}

struct FocusGlideState {
    key: Option<String>,
    to: Option<(Bounds<Pixels>, GlideLook)>,
    drawn: Option<(Bounds<Pixels>, GlideLook)>,
    from: Option<(Bounds<Pixels>, GlideLook, Instant)>,
}

/// 激活焦点 2D 滑行器（对齐 Arke `motion::Glide`）：
/// 仅在当前激活项切换时以 180ms `ease_out_cubic` 在图标与文字下方滑动，静止时零帧开销。
#[derive(Clone)]
pub struct FocusGlide {
    state: Rc<RefCell<FocusGlideState>>,
}

impl Default for FocusGlide {
    fn default() -> Self {
        Self::new()
    }
}

impl FocusGlide {
    pub fn new() -> Self {
        Self {
            state: Rc::new(RefCell::new(FocusGlideState {
                key: None,
                to: None,
                drawn: None,
                from: None,
            })),
        }
    }

    /// 每帧在构建子项前调用：切换激活项时从上一帧绘制位置启动 2D 滑行过渡。
    pub fn target(&self, key: Option<&str>) {
        let mut st = self.state.borrow_mut();
        if st.key.as_deref() == key {
            return;
        }
        st.key = key.map(str::to_owned);
        st.from = match (!reduce_motion(), key, st.drawn) {
            (true, Some(_), Some((bounds, look))) => Some((bounds, look, Instant::now())),
            _ => None,
        };
    }

    /// 立即静止在指定项上（不播放过渡，适用于折叠/隐藏/空态）。
    pub fn rest(&self, key: Option<&str>) {
        let mut st = self.state.borrow_mut();
        st.key = key.map(str::to_owned);
        st.from = None;
        st.drawn = None;
    }

    /// 当前是否正在滑行过渡中：滑行期间由 [`Self::layer`] 统一绘制，目标瓷砖自身保持透明。
    pub fn moving(&self) -> bool {
        self.state.borrow().from.is_some()
    }

    /// 置于当前激活瓷砖内部（需 `.relative()`），记录本帧目标位置与外观。
    pub fn mark(&self, look: GlideLook) -> AnyElement {
        let state = Rc::clone(&self.state);
        canvas(
            move |bounds, _, _| state.borrow_mut().to = Some((bounds, look)),
            |_, (), _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
    }

    /// 置于网格容器首个子节点（瓷砖行之前，画在图标与文字下方），执行 2D 滑行绘制。
    pub fn layer(&self) -> AnyElement {
        let state = Rc::clone(&self.state);
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                let mut st = state.borrow_mut();
                let to = st.to.take();
                st.drawn = to;
                let Some((from, from_look, started)) = st.from else {
                    return;
                };
                let Some((bounds, look)) = to else {
                    st.from = None;
                    return;
                };
                let elapsed = Instant::now().saturating_duration_since(started);
                let t = (elapsed.as_secs_f32() / BASE.as_secs_f32()).min(1.0);
                if t >= 1.0 {
                    st.from = None;
                }
                drop(st);
                window.request_animation_frame();
                let k = ease_out_cubic(t);
                let lerp_px = |a: Pixels, b: Pixels| a + (b - a) * k;
                let lerp_f32 = |a: f32, b: f32| a + (b - a) * k;
                let at = Bounds::new(
                    point(
                        lerp_px(from.origin.x, bounds.origin.x),
                        lerp_px(from.origin.y, bounds.origin.y),
                    ),
                    size(
                        lerp_px(from.size.width, bounds.size.width),
                        lerp_px(from.size.height, bounds.size.height),
                    ),
                );
                let clear = Rgba {
                    a: 0.0,
                    ..look.fill
                };
                let line_from = from_look.line.unwrap_or(clear);
                let line_to = look.line.unwrap_or(clear);
                let fill = blend_rgba(from_look.fill, look.fill, k);
                let line = blend_rgba(line_from, line_to, k);
                let has_line = from_look.line.is_some() || look.line.is_some();
                window.paint_quad(quad(
                    at,
                    px(lerp_f32(from_look.radius, look.radius)),
                    fill,
                    if has_line { px(1.0) } else { px(0.0) },
                    line,
                    BorderStyle::Solid,
                ));
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
    }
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

    #[test]
    fn focus_glide_tracks_target_transitions_and_rest() {
        let glide = FocusGlide::new();
        assert!(!glide.moving());

        // 首次设定目标没有上一帧 drawn，不会凭空飞入
        glide.target(Some("fav-a"));
        assert!(!glide.moving());

        // 模拟上一帧已绘制 fav-a 的位置后切换到 fav-b，启动滑行过渡
        glide.state.borrow_mut().drawn = Some((
            Bounds::new(point(px(0.0), px(0.0)), size(px(72.0), px(56.0))),
            GlideLook {
                fill: Rgba {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                },
                line: None,
                radius: 8.0,
            },
        ));
        glide.target(Some("fav-b"));
        assert!(glide.moving());

        // 同一目标重复调用不重置状态
        glide.target(Some("fav-b"));
        assert!(glide.moving());

        // rest 立即静止并清除上一帧位置
        glide.rest(None);
        assert!(!glide.moving());
        assert!(glide.state.borrow().drawn.is_none());
    }
}
