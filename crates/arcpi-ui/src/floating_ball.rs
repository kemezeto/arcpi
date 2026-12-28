//! 主窗口最小化后的桌面悬浮球窗口：项目 Logo、完成角标与一次性完成动画。

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    div, img, prelude::*, px, Animation, AnimationExt, AnyWindowHandle, Context, MouseButton,
    Render, SharedString, Window,
};

use crate::theme::{ArkeTheme, FmPalette, FW_STRONG, R_FULL};

/// 悬浮球窗口的逻辑尺寸（含光晕和角标留白）。
pub(crate) const BALL_WINDOW_SIZE: f32 = 76.0;
/// 圆形球体直径。
const BALL_SIZE: f32 = 54.0;
/// 完成动画时长。
const COMPLETION_ANIMATION_MS: u64 = 1250;

/// 主窗口隐藏期间由主界面与悬浮球窗口共享的轻量状态。
#[derive(Debug, Clone)]
pub(crate) struct FloatingBallState {
    pub theme: ArkeTheme,
    pub completed_count: u32,
    pub completion_epoch: u64,
    pub last_completed_at: Option<Instant>,
}

impl Default for FloatingBallState {
    fn default() -> Self {
        Self {
            theme: ArkeTheme::Dark,
            completed_count: 0,
            completion_epoch: 0,
            last_completed_at: None,
        }
    }
}

impl FloatingBallState {
    pub(crate) fn new(theme: ArkeTheme) -> Self {
        Self {
            theme,
            ..Self::default()
        }
    }

    /// 记录一次后台对话完成，并重新触发完成动画。
    pub(crate) fn on_completed(&mut self, now: Instant) {
        self.completed_count = self.completed_count.saturating_add(1);
        self.completion_epoch = self.completion_epoch.wrapping_add(1);
        self.last_completed_at = Some(now);
    }

    /// 清空角标并结束当前动画（恢复主窗口/重新最小化时调用）。
    pub(crate) fn reset_badge(&mut self) {
        self.completed_count = 0;
        self.completion_epoch = self.completion_epoch.wrapping_add(1);
        self.last_completed_at = None;
    }

    /// 当前完成动画进度 `0..1`；没有动画或已结束时返回 `None`。
    pub(crate) fn animation_progress(&self, now: Instant) -> Option<f32> {
        let started = self.last_completed_at?;
        let elapsed = now.saturating_duration_since(started).as_millis() as u64;
        if elapsed >= COMPLETION_ANIMATION_MS {
            None
        } else {
            Some(elapsed as f32 / COMPLETION_ANIMATION_MS as f32)
        }
    }
}

/// 是否应在当前事件下播放悬浮球完成提示。
///
/// 仅在主窗口最小化、功能开启、会话真正空闲且没有排队消息继续自动发送时触发。
pub(crate) fn should_notify_floating_ball(
    turn_done: bool,
    exited: bool,
    main_hidden: bool,
    enabled: bool,
    still_streaming: bool,
    has_queued_prompt: bool,
) -> bool {
    turn_done && !exited && main_hidden && enabled && !still_streaming && !has_queued_prompt
}

/// 悬浮球独立窗口的根视图。
pub(crate) struct FloatingBallView {
    state: Rc<RefCell<FloatingBallState>>,
    main_window: AnyWindowHandle,
}

impl FloatingBallView {
    pub(crate) fn new(state: Rc<RefCell<FloatingBallState>>, main_window: AnyWindowHandle) -> Self {
        Self { state, main_window }
    }
}

impl Render for FloatingBallView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snapshot = self.state.borrow().clone();
        let palette = FmPalette::for_arke_theme(snapshot.theme);
        let now = Instant::now();
        let progress = snapshot.animation_progress(now);
        let animate = progress.is_some() && !crate::motion::reduce_motion();
        let epoch = snapshot.completion_epoch;
        let count = snapshot.completed_count;

        let ring = animate.then(|| {
            div()
                .absolute()
                .rounded(px(R_FULL))
                .border_2()
                .border_color(palette.success)
                .with_animation(
                    SharedString::from(format!("floating-ball-ring-{epoch}")),
                    Animation::new(Duration::from_millis(COMPLETION_ANIMATION_MS))
                        .with_easing(crate::motion::ease_out_cubic),
                    move |el, t| {
                        let size = BALL_SIZE + 20.0 * t.clamp(0.0, 1.0);
                        let offset = (BALL_WINDOW_SIZE - size) * 0.5;
                        el.w(px(size))
                            .h(px(size))
                            .left(px(offset))
                            .top(px(offset))
                            .opacity((1.0 - t).clamp(0.0, 1.0) * 0.9)
                    },
                )
        });

        let ball = div()
            .size(px(BALL_SIZE))
            .rounded(px(R_FULL))
            .bg(palette.surface())
            .border_1()
            .border_color(palette.line_strong())
            .shadow(palette.elev_float())
            .flex()
            .items_center()
            .justify_center()
            .child(
                img("brand/arcpi-mark-small.svg")
                    .w(px(30.0))
                    .h(px(30.0))
                    .flex_shrink_0(),
            );

        let ball = if animate {
            ball.with_animation(
                SharedString::from(format!("floating-ball-bounce-{epoch}")),
                Animation::new(Duration::from_millis(COMPLETION_ANIMATION_MS))
                    .with_easing(crate::motion::ease_out_cubic),
                move |el, t| {
                    let wave = (t.clamp(0.0, 1.0) * std::f32::consts::PI).sin().abs();
                    let size = BALL_SIZE + 4.0 * wave;
                    el.w(px(size)).h(px(size)).rounded(px(R_FULL))
                },
            )
            .into_any_element()
        } else {
            ball.into_any_element()
        };

        let badge = (count > 0).then(|| {
            let label = if count > 99 {
                "99+".to_owned()
            } else {
                count.to_string()
            };
            div()
                .absolute()
                .top(px(3.0))
                .right(px(3.0))
                .min_w(px(20.0))
                .h(px(20.0))
                .px(px(5.0))
                .rounded(px(R_FULL))
                .bg(palette.success)
                .border_1()
                .border_color(palette.surface())
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.5))
                .font_weight(FW_STRONG)
                .text_color(palette.on_accent)
                .child(label)
        });

        div()
            .id("arcpi-floating-ball")
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    let main_window = this.main_window;
                    let _ = cx.update_window(main_window, |_, window, _| {
                        window.activate_window();
                    });
                    cx.notify();
                }),
            )
            .children(ring)
            .child(ball)
            .children(badge)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completion_animation_and_badge_reset_work() {
        let start = Instant::now();
        let mut state = FloatingBallState::new(ArkeTheme::Light);
        assert_eq!(state.completed_count, 0);
        assert!(state.animation_progress(start).is_none());

        state.on_completed(start);
        assert_eq!(state.completed_count, 1);
        assert_eq!(state.completion_epoch, 1);
        let progress = state
            .animation_progress(start + Duration::from_millis(300))
            .expect("animation active");
        assert!((progress - 0.24).abs() < 0.01);
        assert!(state
            .animation_progress(start + Duration::from_millis(COMPLETION_ANIMATION_MS))
            .is_none());

        state.on_completed(start);
        assert_eq!(state.completed_count, 2);
        state.reset_badge();
        assert_eq!(state.completed_count, 0);
        assert!(state.last_completed_at.is_none());
    }

    #[test]
    fn completion_trigger_requires_truly_idle_background_turn() {
        assert!(should_notify_floating_ball(
            true, false, true, true, false, false
        ));
        assert!(!should_notify_floating_ball(
            true, false, false, true, false, false
        ));
        assert!(!should_notify_floating_ball(
            true, true, true, true, false, false
        ));
        assert!(!should_notify_floating_ball(
            true, false, true, false, false, false
        ));
        assert!(!should_notify_floating_ball(
            true, false, true, true, true, false
        ));
        assert!(!should_notify_floating_ball(
            true, false, true, true, false, true
        ));
    }
}
