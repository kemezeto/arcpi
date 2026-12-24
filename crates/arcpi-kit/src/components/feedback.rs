//! 进度环、勾选标、光标、旋转弧线与波浪/扫光/旋转箭头动效。

use super::*;

use crate::motion::repeat_duration;

/// 计算圆形进度环在 `0..=100` 百分比下的终点坐标（12 点钟起顺时针）。
pub fn ring_arc_endpoint(cx: f32, cy: f32, radius: f32, pct: f32) -> (f32, f32, bool) {
    let clamped = pct.clamp(0.0, 100.0);
    let angle = -FRAC_PI_2 + (clamped / 100.0) * TAU;
    let ex = cx + radius * angle.cos();
    let ey = cy + radius * angle.sin();
    let large_arc = clamped > 50.0;
    (ex, ey, large_arc)
}

/// 矢量圆形进度环（零新增依赖，基于 GPUI 原生 `canvas` + `PathBuilder::stroke`）。
pub fn circular_progress_ring(
    pct: u8,
    size_px: f32,
    stroke_px: f32,
    track_color: Rgba,
    fill_color: Rgba,
) -> impl IntoElement {
    let p = (pct as f32).clamp(0.0, 100.0);
    canvas(
        move |_bounds, _window, _cx| p,
        move |bounds, pct_val, window, _cx| {
            let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
            let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
            let side = f32::from(bounds.size.width).min(f32::from(bounds.size.height));
            let r = ((side - stroke_px) * 0.5).max(1.0);

            let top = point(px(cx), px(cy - r));
            let bottom = point(px(cx), px(cy + r));
            let radii = point(px(r), px(r));

            let mut track = PathBuilder::stroke(px(stroke_px));
            track.move_to(top);
            track.arc_to(radii, px(0.0), false, true, bottom);
            track.arc_to(radii, px(0.0), false, true, top);
            if let Ok(path) = track.build() {
                window.paint_path(path, track_color);
            }

            if pct_val >= 99.5 {
                let mut full = PathBuilder::stroke(px(stroke_px));
                full.move_to(top);
                full.arc_to(radii, px(0.0), false, true, bottom);
                full.arc_to(radii, px(0.0), false, true, top);
                if let Ok(path) = full.build() {
                    window.paint_path(path, fill_color);
                }
            } else if pct_val > 0.5 {
                let (ex, ey, large_arc) = ring_arc_endpoint(cx, cy, r, pct_val);
                let mut arc = PathBuilder::stroke(px(stroke_px));
                arc.move_to(top);
                arc.arc_to(radii, px(0.0), large_arc, true, point(px(ex), px(ey)));
                if let Ok(path) = arc.build() {
                    window.paint_path(path, fill_color);
                }
            }
        },
    )
    .size(px(size_px))
    .flex_none()
}

/// 矢量细线对勾图标（跨平台字体一致，不依赖 Unicode `✓` 字形）。
pub fn check_mark(size_px: f32, color: Rgba) -> impl IntoElement {
    canvas(
        |_bounds, _window, _cx| (),
        move |bounds, (), window, _cx| {
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            let mut path = PathBuilder::stroke(px(1.6));
            path.move_to(point(px(ox + w * 0.16), px(oy + h * 0.52)));
            path.line_to(point(px(ox + w * 0.40), px(oy + h * 0.76)));
            path.line_to(point(px(ox + w * 0.84), px(oy + h * 0.24)));
            if let Ok(built) = path.build() {
                window.paint_path(built, color);
            }
        },
    )
    .size(px(size_px))
    .flex_none()
}

/// 输入框聚焦时的原生闪烁光标（基于 GPUI `Animation::repeat()`，失焦卸载后 0% 空闲 CPU）。
pub fn blinking_caret(
    id: impl Into<SharedString>,
    height_px: f32,
    color: Rgba,
) -> impl IntoElement {
    let caret = div()
        .w(px(1.5))
        .h(px(height_px))
        .rounded(px(R_FULL))
        .bg(color)
        .flex_none();
    match repeat_duration(Duration::from_millis(1060)) {
        Some(duration) => caret
            .with_animation(id.into(), Animation::new(duration).repeat(), |el, t| {
                el.opacity(if t < 0.55 { 1.0 } else { 0.0 })
            })
            .into_any_element(),
        None => caret.into_any_element(),
    }
}

/// 极细竖线呼吸打字光标（用于方案 A「正在回复」流式末尾）。
pub fn animated_typing_cursor(
    id: impl Into<SharedString>,
    height_px: f32,
    color: Rgba,
) -> impl IntoElement {
    let cursor = div()
        .w(px(2.0))
        .h(px(height_px))
        .rounded(px(R_FULL))
        .bg(color)
        .flex_none();
    match repeat_duration(Duration::from_millis(820)) {
        Some(duration) => cursor
            .with_animation(id.into(), Animation::new(duration).repeat(), |el, t| {
                let wave = 0.5 - 0.5 * (t * TAU).cos();
                el.opacity(0.2 + 0.8 * wave)
            })
            .into_any_element(),
        None => cursor.into_any_element(),
    }
}

/// 极简旋转矢量圆弧（方案 A 无框单行状态指示器；仅在挂载时逐帧重绘，空闲零开销）。
pub fn animated_arc_spinner(size_px: f32, color: Rgba) -> impl IntoElement {
    static SPIN_EPOCH: OnceLock<Instant> = OnceLock::new();
    let track = Rgba {
        a: color.a * 0.18,
        ..color
    };
    let animate = !crate::motion::reduce_motion();
    canvas(
        move |_b, _w, _cx| (),
        move |bounds, (), window, _cx| {
            let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
            let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
            let r = (f32::from(bounds.size.width).min(f32::from(bounds.size.height)) * 0.5 - 1.2)
                .max(2.0);
            let start = if animate {
                let elapsed = SPIN_EPOCH.get_or_init(Instant::now).elapsed().as_secs_f32();
                (elapsed * TAU / 0.92).rem_euclid(TAU)
            } else {
                0.0
            };

            // 底圈极淡轨道
            let mut ring = PathBuilder::stroke(px(1.5));
            let ring_segs = 28usize;
            for i in 0..=ring_segs {
                let a = (i as f32 / ring_segs as f32) * TAU;
                let pt = point(px(cx + r * a.cos()), px(cy + r * a.sin()));
                if i == 0 {
                    ring.move_to(pt);
                } else {
                    ring.line_to(pt);
                }
            }
            if let Ok(built) = ring.build() {
                window.paint_path(built, track);
            }

            // 235° 旋转前弧（reduce-motion 下固定在起始角度）
            let sweep = TAU * 0.65;
            let arc_segs = 20usize;
            let mut arc = PathBuilder::stroke(px(1.6));
            for i in 0..=arc_segs {
                let a = start + (i as f32 / arc_segs as f32) * sweep;
                let pt = point(px(cx + r * a.cos()), px(cy + r * a.sin()));
                if i == 0 {
                    arc.move_to(pt);
                } else {
                    arc.line_to(pt);
                }
            }
            if let Ok(built) = arc.build() {
                window.paint_path(built, color);
            }

            if animate {
                window.request_animation_frame();
            }
        },
    )
    .size(px(size_px))
    .flex_none()
}

/// 呼吸脉冲圆点（用于正在回复尾部光标与底部状态条）。
pub fn animated_pulse_dot(
    id: impl Into<SharedString>,
    size_px: f32,
    color: Rgba,
) -> impl IntoElement {
    let dot = div()
        .size(px(size_px))
        .rounded(px(R_FULL))
        .bg(color)
        .flex_none();
    match repeat_duration(Duration::from_millis(980)) {
        Some(duration) => dot
            .with_animation(id.into(), Animation::new(duration).repeat(), |el, t| {
                let wave = 0.5 - 0.5 * (t * TAU).cos();
                el.opacity(0.28 + 0.72 * wave)
            })
            .into_any_element(),
        None => dot.into_any_element(),
    }
}

/// 三点错峰起伏波浪动画（用于「正在启动会话」「正在思考与处理」状态）。
pub fn animated_dot_wave(id_prefix: &'static str, color: Rgba) -> impl IntoElement {
    let duration = repeat_duration(Duration::from_millis(1120));
    let dot = |idx: usize| {
        let base = div()
            .size(px(5.0))
            .rounded(px(R_FULL))
            .bg(color)
            .flex_none();
        match duration {
            Some(duration) => {
                let phase = idx as f32 * 0.22;
                base.with_animation(
                    SharedString::from(format!("{id_prefix}-{idx}")),
                    Animation::new(duration).repeat(),
                    move |el, t| {
                        let s = ((t - phase).rem_euclid(1.0) * TAU).sin();
                        let lift = s.max(0.0);
                        el.opacity(0.26 + 0.74 * lift).mt(px(-2.5 * lift))
                    },
                )
                .into_any_element()
            }
            None => base.into_any_element(),
        }
    };
    div()
        .h(px(12.0))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.0))
        .child(dot(0))
        .child(dot(1))
        .child(dot(2))
}

/// 极细平滑扫光进度条（用于新会话启动与处理中阶段，消除长时间等待焦虑）。
pub fn animated_shimmer_bar(
    id: impl Into<SharedString>,
    width_px: f32,
    track: Rgba,
    fill: Rgba,
) -> impl IntoElement {
    let bar_w = (width_px * 0.34).max(32.0);
    let travel = (width_px - bar_w).max(0.0);
    let thumb = div()
        .absolute()
        .top_0()
        .h_full()
        .w(px(bar_w))
        .rounded(px(R_FULL))
        .bg(fill);
    let inner = match repeat_duration(Duration::from_millis(1350)) {
        Some(duration) => thumb
            .with_animation(
                id.into(),
                Animation::new(duration).repeat(),
                move |el, t| {
                    let eased = 0.5 - 0.5 * (t * std::f32::consts::PI).cos();
                    el.left(px(eased * travel))
                        .opacity(0.45 + 0.55 * (1.0 - (t - 0.5).abs() * 2.0))
                },
            )
            .into_any_element(),
        None => thumb.into_any_element(),
    };
    div()
        .relative()
        .w(px(width_px))
        .h(px(3.0))
        .rounded(px(R_FULL))
        .bg(track)
        .overflow_hidden()
        .flex_none()
        .child(inner)
}

/// 将进度值钳制到 `0.0..=1.0`（非有限值视为 0）。
pub fn clamp_progress(pct: f32) -> f32 {
    if pct.is_finite() {
        pct.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// 全宽线性进度条（轨道 `wash_strong`，填充 `signal`），宽度由父容器决定。
pub fn linear_progress(pct: f32, height_px: f32, palette: &FmPalette) -> impl IntoElement {
    linear_progress_colored(pct, height_px, palette.wash_strong(), palette.signal())
}

/// 自定义轨道/填充色的全宽线性进度条。
pub fn linear_progress_colored(
    pct: f32,
    height_px: f32,
    track: Rgba,
    fill: Rgba,
) -> impl IntoElement {
    let ratio = clamp_progress(pct);
    div()
        .w_full()
        .h(px(height_px.max(1.0)))
        .rounded(px(R_FULL))
        .bg(track)
        .overflow_hidden()
        .flex_none()
        .child(
            div()
                .h_full()
                .w(gpui::relative(ratio))
                .rounded(px(R_FULL))
                .bg(fill),
        )
}

/// 连续旋转矢量箭头（`t = 0.0` 指向右 `>`，`t = 1.0` 指向下 `⌄`），与手风琴弹簧高度完全同步。
pub fn animated_chevron(t: f32, size_px: f32, color: Rgba) -> impl IntoElement {
    let progress = t.clamp(0.0, 1.0);
    canvas(
        move |_b, _w, _cx| progress,
        move |bounds, p, window, _cx| {
            let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
            let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
            let half = f32::from(bounds.size.width).min(f32::from(bounds.size.height)) * 0.24;
            let angle = p * FRAC_PI_2;
            let (sin_a, cos_a) = angle.sin_cos();
            let rot = |dx: f32, dy: f32| {
                point(
                    px(cx + dx * cos_a - dy * sin_a),
                    px(cy + dx * sin_a + dy * cos_a),
                )
            };

            let mut path = PathBuilder::stroke(px(1.5));
            path.move_to(rot(-half * 0.55, -half));
            path.line_to(rot(half * 0.65, 0.0));
            path.line_to(rot(-half * 0.55, half));
            if let Ok(built) = path.build() {
                window.paint_path(built, color);
            }
        },
    )
    .size(px(size_px))
    .flex_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_clamp_handles_bounds_and_nan() {
        assert_eq!(clamp_progress(-0.5), 0.0);
        assert_eq!(clamp_progress(0.0), 0.0);
        assert_eq!(clamp_progress(0.42), 0.42);
        assert_eq!(clamp_progress(1.0), 1.0);
        assert_eq!(clamp_progress(1.5), 1.0);
        assert_eq!(clamp_progress(f32::NAN), 0.0);
        assert_eq!(clamp_progress(f32::INFINITY), 0.0);
    }
}
