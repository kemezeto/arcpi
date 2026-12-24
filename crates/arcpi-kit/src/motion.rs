use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui::{px, Animation, AnimationExt, ElementId, IntoElement, Styled, Window};

static REDUCE_MOTION: AtomicBool = AtomicBool::new(false);

/// 全局“减少动画”偏好：由 Shell 渲染入口同步，供弹簧/淡入工具统一读取。
pub fn set_reduce_motion(enabled: bool) {
    REDUCE_MOTION.store(enabled, Ordering::Relaxed);
}

pub fn reduce_motion() -> bool {
    REDUCE_MOTION.load(Ordering::Relaxed)
}

pub fn effective_duration(duration: Duration) -> Duration {
    if reduce_motion() {
        Duration::ZERO
    } else {
        duration
    }
}

/// 循环动画时长：reduce-motion 开启时返回 `None`，调用方应渲染静态样式而非挂循环动画。
pub fn repeat_duration(duration: Duration) -> Option<Duration> {
    if reduce_motion() {
        None
    } else {
        Some(duration)
    }
}

pub const FAST: Duration = Duration::from_millis(120);
pub const MENU: Duration = Duration::from_millis(100);
pub const BASE: Duration = Duration::from_millis(180);

pub fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

pub fn ease_out_quint(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u * u * u
}

/// 轻量闭式临界/微欠阻尼弹簧参数（纯标准库，零新增依赖）。
#[derive(Clone, Copy, Debug)]
pub struct SpringSpec {
    /// 刚度（越高响应越快）。
    pub stiffness: f32,
    /// 阻尼（接近 2*sqrt(stiffness) 时几乎无过冲）。
    pub damping: f32,
    /// 位置收敛阈值。
    pub epsilon: f32,
    /// 速度收敛阈值。
    pub vel_epsilon: f32,
}

impl SpringSpec {
    /// 清脆跟手（适合左侧磁吸刻度波浪、高亮滑块）。
    pub const SNAPPY: Self = Self {
        stiffness: 320.0,
        damping: 32.0,
        epsilon: 0.005,
        vel_epsilon: 0.02,
    };

    /// 平滑柔和（适合悬浮卡片展开/收起、面板进出）。
    pub const SMOOTH: Self = Self {
        stiffness: 210.0,
        damping: 26.0,
        epsilon: 0.003,
        vel_epsilon: 0.015,
    };

    /// 临界阻尼惯性滚动（适合正文消息流鼠标滚轮顺滑过渡，几乎无回弹、收敛后 0% CPU）。
    pub const SCROLL: Self = Self {
        stiffness: 220.0,
        damping: 30.0,
        epsilon: 0.35,
        vel_epsilon: 1.0,
    };
}

/// 状态驱动弹簧值：中途切换目标时保留当前位置与速度，避免生硬跳变。
#[derive(Clone, Debug)]
pub struct SpringValue {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub spec: SpringSpec,
    last_tick: Option<Instant>,
}

impl SpringValue {
    pub fn new(initial: f32, spec: SpringSpec) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
            spec,
            last_tick: None,
        }
    }

    pub fn set_target(&mut self, next: f32) {
        if (self.target - next).abs() > self.spec.epsilon {
            self.target = next;
            if self.last_tick.is_none() {
                self.last_tick = Some(Instant::now());
            }
        }
    }

    pub fn snap_to(&mut self, v: f32) {
        self.value = v;
        self.target = v;
        self.velocity = 0.0;
        self.last_tick = None;
    }

    pub fn is_animating(&self) -> bool {
        (self.value - self.target).abs() > self.spec.epsilon
            || self.velocity.abs() > self.spec.vel_epsilon
    }

    /// 推进到 `now`（单步限制 `<= 50ms` 防止切后台回来数值发散），返回是否仍在运动。
    pub fn advance_at(&mut self, now: Instant) -> bool {
        let dt = self
            .last_tick
            .map(|prev| {
                now.saturating_duration_since(prev)
                    .as_secs_f32()
                    .clamp(0.0, 0.05)
            })
            .unwrap_or(1.0 / 60.0);
        self.last_tick = Some(now);

        if !self.is_animating() {
            self.value = self.target;
            self.velocity = 0.0;
            self.last_tick = None;
            return false;
        }

        // 半隐式欧拉子步积分（稳定性高，极低开销）
        let substeps = 4;
        let h = dt / substeps as f32;
        for _ in 0..substeps {
            let disp = self.value - self.target;
            let accel = -self.spec.stiffness * disp - self.spec.damping * self.velocity;
            self.velocity += accel * h;
            self.value += self.velocity * h;
        }

        if !self.is_animating() {
            self.value = self.target;
            self.velocity = 0.0;
            self.last_tick = None;
            false
        } else {
            true
        }
    }

    /// 在 GPUI `render()` 内安全推进并在未收敛时请求下一帧；收敛后零额外重绘。
    pub fn tick(&mut self, window: &mut Window) -> f32 {
        if reduce_motion() {
            self.snap_to(self.target);
            return self.value;
        }
        if self.is_animating() || self.last_tick.is_some() {
            let active = self.advance_at(Instant::now());
            if active {
                window.on_next_frame(|window, _| window.refresh());
            }
        }
        self.value
    }
}

/// 高斯磁吸权重（用于 Codex 风格左侧刻度条连续波浪曲线）。
pub fn fisheye_weight(distance: f32, sigma: f32) -> f32 {
    let s = sigma.max(0.1);
    (-(distance * distance) / (2.0 * s * s)).exp()
}

/// 元素进场淡入封装（基于 GPUI 原生 `with_animation`）。
pub fn fade_in<E: Styled + IntoElement + AnimationExt + 'static>(
    el: E,
    id: impl Into<ElementId>,
    duration: Duration,
) -> impl IntoElement {
    el.with_animation(
        id,
        Animation::new(effective_duration(duration)).with_easing(ease_out_cubic),
        |e, t| e.opacity(t),
    )
}

/// 元素进场淡入并微位移封装（基于 GPUI 原生 `with_animation`）。
pub fn fade_in_slide<E: Styled + IntoElement + AnimationExt + 'static>(
    el: E,
    id: impl Into<ElementId>,
    dx: f32,
    dy: f32,
    duration: Duration,
) -> impl IntoElement {
    el.with_animation(
        id,
        Animation::new(effective_duration(duration)).with_easing(ease_out_quint),
        move |e, t| {
            e.opacity(t)
                .left(px(dx * (1.0 - t)))
                .top(px(dy * (1.0 - t)))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_and_settles_smoothly() {
        let mut s = SpringValue::new(0.0, SpringSpec::SNAPPY);
        assert!(!s.is_animating());

        s.set_target(10.0);
        assert!(s.is_animating());

        let mut now = Instant::now();
        let mut settled = false;
        for _ in 0..120 {
            now += Duration::from_millis(16);
            if !s.advance_at(now) {
                settled = true;
                break;
            }
        }
        assert!(settled);
        assert!((s.value - 10.0).abs() < 0.01);
        assert_eq!(s.velocity, 0.0);
    }

    #[test]
    fn spring_retargeting_preserves_momentum_without_jumping() {
        let mut s = SpringValue::new(0.0, SpringSpec::SMOOTH);
        let mut now = Instant::now();
        s.set_target(10.0);
        for _ in 0..5 {
            now += Duration::from_millis(16);
            s.advance_at(now);
        }
        let mid_val = s.value;
        let mid_vel = s.velocity;
        assert!(mid_val > 0.0 && mid_val < 10.0);
        assert!(mid_vel > 0.0);

        // 中途反向切换目标：位置和瞬时速度不得突变归零
        s.set_target(2.0);
        assert_eq!(s.value, mid_val);
        assert_eq!(s.velocity, mid_vel);
    }

    #[test]
    fn scroll_spring_glides_smoothly_without_overshoot() {
        let mut s = SpringValue::new(0.0, SpringSpec::SCROLL);
        let t0 = Instant::now();
        s.set_target(-240.0);
        let mut min_val = 0.0_f32;
        for step in 1..=80 {
            s.advance_at(t0 + Duration::from_millis(step * 16));
            min_val = min_val.min(s.value);
        }
        assert!(min_val >= -242.0, "unexpected overshoot: {min_val}");
        assert!(!s.is_animating());
        assert_eq!(s.value, -240.0);
    }

    #[test]
    fn easing_and_fisheye_stay_bounded() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert_eq!(ease_out_quint(0.0), 0.0);
        assert_eq!(ease_out_quint(1.0), 1.0);
        assert!((fisheye_weight(0.0, 2.0) - 1.0).abs() < 1e-5);
        assert!(fisheye_weight(4.0, 2.0) < fisheye_weight(1.0, 2.0));
    }

    #[test]
    fn reduce_motion_disables_fades_and_repeating_animations() {
        let prev = reduce_motion();
        set_reduce_motion(true);
        assert_eq!(effective_duration(FAST), Duration::ZERO);
        assert_eq!(repeat_duration(FAST), None);

        set_reduce_motion(false);
        assert_eq!(effective_duration(FAST), FAST);
        assert_eq!(repeat_duration(FAST), Some(FAST));
        set_reduce_motion(prev);
    }
}
