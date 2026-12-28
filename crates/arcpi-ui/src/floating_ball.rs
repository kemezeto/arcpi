//! 主窗口最小化后的桌面悬浮球窗口：项目 Logo、完成角标与一次性完成动画。

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    div, img, prelude::*, px, Animation, AnimationExt, AnyWindowHandle, Context, MouseButton,
    MouseDownEvent, MouseMoveEvent, Pixels, Point, Render, SharedString, WeakEntity, Window,
};

use crate::theme::{ArkeTheme, FmPalette, FW_STRONG, R_FULL};

/// 悬浮球窗口标题（用于平台层按标题+进程定位 HWND）。
pub(crate) const BALL_WINDOW_TITLE: &str = "ArcPiFloatingBall";
/// 悬浮球窗口的逻辑尺寸（含光晕和角标留白）。
pub(crate) const BALL_WINDOW_SIZE: f32 = 76.0;
/// 圆形球体直径。
const BALL_SIZE: f32 = 54.0;
/// 完成/审批/错误动画时长。
const COMPLETION_ANIMATION_MS: u64 = 1250;

/// 悬浮球提示色调。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FloatingBallTone {
    Normal,
    Approval,
    Error,
}

/// 主窗口隐藏期间由主界面与悬浮球窗口共享的轻量状态。
#[derive(Debug, Clone)]
pub(crate) struct FloatingBallState {
    pub theme: ArkeTheme,
    pub completed_count: u32,
    pub completion_epoch: u64,
    pub last_completed_at: Option<Instant>,
    pub pending_approvals: u32,
    pub error_sessions: HashSet<String>,
    pub alert_epoch: u64,
    pub last_alert_at: Option<Instant>,
}

impl Default for FloatingBallState {
    fn default() -> Self {
        Self {
            theme: ArkeTheme::Dark,
            completed_count: 0,
            completion_epoch: 0,
            last_completed_at: None,
            pending_approvals: 0,
            error_sessions: HashSet::new(),
            alert_epoch: 0,
            last_alert_at: None,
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

    /// 当前应展示的提示色调：错误优先于等待审批。
    pub(crate) fn tone(&self) -> FloatingBallTone {
        if !self.error_sessions.is_empty() {
            FloatingBallTone::Error
        } else if self.pending_approvals > 0 {
            FloatingBallTone::Approval
        } else {
            FloatingBallTone::Normal
        }
    }

    /// 记录一次后台对话完成，并重新触发完成动画。
    pub(crate) fn on_completed(&mut self, now: Instant) {
        self.completed_count = self.completed_count.saturating_add(1);
        self.completion_epoch = self.completion_epoch.wrapping_add(1);
        self.last_completed_at = Some(now);
    }

    /// 同步等待审批的数量；新增审批时触发一次提醒动画。
    pub(crate) fn set_pending_approvals(&mut self, count: u32, now: Instant) {
        if count == self.pending_approvals {
            return;
        }
        let increased = count > self.pending_approvals;
        self.pending_approvals = count;
        if increased && count > 0 {
            self.alert_epoch = self.alert_epoch.wrapping_add(1);
            self.last_alert_at = Some(now);
        }
    }

    /// 记录某个会话进入错误状态（回合失败或异常退出）。
    pub(crate) fn mark_error(&mut self, session_key: &str, now: Instant) {
        if self.error_sessions.insert(session_key.to_owned()) {
            self.alert_epoch = self.alert_epoch.wrapping_add(1);
            self.last_alert_at = Some(now);
        }
    }

    /// 清除某个会话的错误状态（后续成功完成或重新开始）。
    pub(crate) fn clear_error(&mut self, session_key: &str) -> bool {
        self.error_sessions.remove(session_key)
    }

    /// 清空角标、审批与错误状态（恢复主窗口/重新最小化时调用）。
    pub(crate) fn reset_badge(&mut self) {
        self.completed_count = 0;
        self.completion_epoch = self.completion_epoch.wrapping_add(1);
        self.last_completed_at = None;
        self.pending_approvals = 0;
        self.error_sessions.clear();
        self.alert_epoch = self.alert_epoch.wrapping_add(1);
        self.last_alert_at = None;
    }

    fn progress_since(started: Option<Instant>, now: Instant) -> Option<f32> {
        let started = started?;
        let elapsed = now.saturating_duration_since(started).as_millis() as u64;
        if elapsed >= COMPLETION_ANIMATION_MS {
            None
        } else {
            Some(elapsed as f32 / COMPLETION_ANIMATION_MS as f32)
        }
    }

    /// 当前完成动画进度 `0..1`；没有动画或已结束时返回 `None`。
    pub(crate) fn animation_progress(&self, now: Instant) -> Option<f32> {
        Self::progress_since(self.last_completed_at, now)
    }

    /// 当前审批/错误提醒动画进度 `0..1`。
    pub(crate) fn alert_animation_progress(&self, now: Instant) -> Option<f32> {
        Self::progress_since(self.last_alert_at, now)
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

/// 鼠标从按下位置移动超过 4px 时视为拖动而非点击。
pub(crate) fn drag_threshold_reached(dx: f32, dy: f32) -> bool {
    dx * dx + dy * dy >= 16.0
}

/// 悬浮球独立窗口的根视图。
pub(crate) struct FloatingBallView {
    state: Rc<RefCell<FloatingBallState>>,
    main_window: AnyWindowHandle,
    shell: WeakEntity<crate::shell::ArcPiShell>,
    press_start: Option<Point<Pixels>>,
    drag_started: bool,
}

impl FloatingBallView {
    pub(crate) fn new(
        state: Rc<RefCell<FloatingBallState>>,
        main_window: AnyWindowHandle,
        shell: WeakEntity<crate::shell::ArcPiShell>,
    ) -> Self {
        Self {
            state,
            main_window,
            shell,
            press_start: None,
            drag_started: false,
        }
    }
}

impl Render for FloatingBallView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snapshot = self.state.borrow().clone();
        let palette = FmPalette::for_arke_theme(snapshot.theme);
        let now = Instant::now();
        let tone = snapshot.tone();
        let tone_color = match tone {
            FloatingBallTone::Error => palette.danger,
            FloatingBallTone::Approval => palette.warning,
            FloatingBallTone::Normal => palette.success,
        };
        let alert_progress = snapshot.alert_animation_progress(now);
        let completion_progress = snapshot.animation_progress(now);
        let (progress, ring_color, animation_key) = if let Some(progress) = alert_progress {
            (
                Some(progress),
                tone_color,
                format!("alert-{}", snapshot.alert_epoch),
            )
        } else if let Some(progress) = completion_progress {
            (
                Some(progress),
                palette.success,
                format!("complete-{}", snapshot.completion_epoch),
            )
        } else {
            (None, palette.success, String::new())
        };
        let animate = progress.is_some() && !crate::motion::reduce_motion();

        let ring = animate.then(|| {
            div()
                .absolute()
                .rounded(px(R_FULL))
                .border_2()
                .border_color(ring_color)
                .with_animation(
                    SharedString::from(format!("floating-ball-ring-{animation_key}")),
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

        let urgent_ring = (tone != FloatingBallTone::Normal).then(|| {
            let size = BALL_SIZE + 8.0;
            let offset = (BALL_WINDOW_SIZE - size) * 0.5;
            div()
                .absolute()
                .w(px(size))
                .h(px(size))
                .left(px(offset))
                .top(px(offset))
                .rounded(px(R_FULL))
                .border_2()
                .border_color(tone_color.alpha(0.75))
        });

        let ball = div()
            .size(px(BALL_SIZE))
            .rounded(px(R_FULL))
            .bg(palette.surface())
            .border_1()
            .border_color(if tone == FloatingBallTone::Normal {
                palette.line_strong()
            } else {
                tone_color
            })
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
                SharedString::from(format!("floating-ball-bounce-{animation_key}")),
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

        let badge_spec = match tone {
            FloatingBallTone::Error => Some(("!".to_owned(), palette.danger)),
            FloatingBallTone::Approval => Some((
                if snapshot.pending_approvals > 1 {
                    snapshot.pending_approvals.to_string()
                } else {
                    "!".to_owned()
                },
                palette.warning,
            )),
            FloatingBallTone::Normal if snapshot.completed_count > 0 => {
                let count = snapshot.completed_count;
                Some((
                    if count > 99 {
                        "99+".to_owned()
                    } else {
                        count.to_string()
                    },
                    palette.success,
                ))
            }
            FloatingBallTone::Normal => None,
        };
        let badge = badge_spec.map(|(label, color)| {
            div()
                .absolute()
                .top(px(3.0))
                .right(px(3.0))
                .min_w(px(20.0))
                .h(px(20.0))
                .px(px(5.0))
                .rounded(px(R_FULL))
                .bg(color)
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
                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.press_start = Some(ev.position);
                    this.drag_started = false;
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                let Some(start) = this.press_start else {
                    return;
                };
                if this.drag_started {
                    return;
                }
                let dx = f32::from(ev.position.x) - f32::from(start.x);
                let dy = f32::from(ev.position.y) - f32::from(start.y);
                if drag_threshold_reached(dx, dy) {
                    this.drag_started = true;
                    let _ = this.shell.update(cx, |shell, _cx| {
                        shell.begin_floating_ball_drag();
                    });
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let dragged = this.drag_started;
                    this.press_start = None;
                    this.drag_started = false;
                    if !dragged {
                        let main_window = this.main_window;
                        let _ = cx.update_window(main_window, |_, window, _| {
                            window.activate_window();
                        });
                    }
                    cx.notify();
                }),
            )
            .children(ring)
            .children(urgent_ring)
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

    #[test]
    fn approval_and_error_tone_priority_and_reset_work() {
        let start = Instant::now();
        let mut state = FloatingBallState::new(ArkeTheme::Dark);
        assert_eq!(state.tone(), FloatingBallTone::Normal);

        state.set_pending_approvals(2, start);
        assert_eq!(state.tone(), FloatingBallTone::Approval);
        assert!(state.alert_animation_progress(start).is_some());

        state.mark_error("session-a", start);
        assert_eq!(state.tone(), FloatingBallTone::Error);
        state.mark_error("session-a", start);
        assert_eq!(state.error_sessions.len(), 1);

        assert!(state.clear_error("session-a"));
        assert_eq!(state.tone(), FloatingBallTone::Approval);
        state.set_pending_approvals(0, start);
        assert_eq!(state.tone(), FloatingBallTone::Normal);

        state.mark_error("session-b", start);
        state.reset_badge();
        assert_eq!(state.tone(), FloatingBallTone::Normal);
        assert!(state.error_sessions.is_empty());
        assert_eq!(state.pending_approvals, 0);
        assert!(state.alert_animation_progress(start).is_none());
    }

    #[test]
    fn drag_threshold_distinguishes_click_and_drag() {
        assert!(!drag_threshold_reached(0.0, 0.0));
        assert!(!drag_threshold_reached(3.0, 0.0));
        assert!(!drag_threshold_reached(2.0, 2.0));
        assert!(drag_threshold_reached(4.0, 0.0));
        assert!(drag_threshold_reached(3.0, 3.0));
    }
}
