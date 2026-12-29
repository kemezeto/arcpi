//! 主窗口最小化后的桌面悬浮球窗口：项目 Logo、运行/审批/错误/完成状态、位置吸附与伴随菜单。

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    div, img, prelude::*, px, radians, svg, Animation, AnimationExt, AnyElement, AnyWindowHandle,
    Context, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, Render, SharedString,
    Transformation, WeakEntity, Window,
};

use crate::floating_ball_menu::FloatingBallPopupKind;
use crate::theme::{ArkeTheme, FmPalette, FW_STRONG, R_FULL};

/// 悬浮球窗口标题（用于平台层按标题+进程定位 HWND）。
pub(crate) const BALL_WINDOW_TITLE: &str = "ArcPiFloatingBall";
/// 悬浮球伴随弹窗窗口标题（用于看门狗命中检测）。
pub(crate) const BALL_POPUP_WINDOW_TITLE: &str = "ArcPiFloatingBallPopup";
/// 悬浮球窗口的逻辑尺寸（88px 给光晕、阴影和角标留足安全边距，避免硬裁剪裁边）。
pub(crate) const BALL_WINDOW_SIZE: f32 = 88.0;
/// 圆形球体直径与三层图标容器尺寸。
const BALL_SIZE: f32 = 56.0;
const MARK_SIZE: f32 = 38.0;
/// 角标尺寸与距窗口上/右缘的安全偏移（严格落在 `CreateEllipticRgn(0,0,88,88)` 半径 44px 圆内）。
const STATUS_DOT_SIZE: f32 = 12.0;
const STATUS_DOT_OFFSET: f32 = 19.0;
const BADGE_SIZE: f32 = 18.0;
const BADGE_OFFSET: f32 = 16.0;
/// 完成双色涟漪最大外扩增量（`56 + 22 = 78px`，半径 39px < 44px）。
const COMPLETION_RIPPLE_SPREAD: f32 = 22.0;
/// 图标原始品牌色（外青绿弧 / 内暖金弧）与浅色徽章深墨字色。
const BRAND_OUTER_GREEN: u32 = 0x4E7B67;
const BRAND_INNER_GOLD: u32 = 0xE8BD58;
const BADGE_INK_DARK: u32 = 0x1E2421;
/// 边缘安全留白与自动吸附阈值。
const EDGE_MARGIN: f32 = 12.0;
const EDGE_SNAP_THRESHOLD: f32 = 28.0;
/// 完成 / 运行 / 审批 / 异常统一动效时长（避免多周期互相打架）。
const COMPLETION_ANIMATION_MS: u64 = 900;
const LOOP_BREATH_MS: u64 = 2200;
const ERROR_SHAKE_MS: u64 = 360;

/// 悬浮球提示色调（优先级：`Error > Approval > Running > Normal`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FloatingBallTone {
    Normal,
    Running,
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
    pub completed_session_key: Option<String>,
    pub running_count: u32,
    pub running_session_key: Option<String>,
    pub pending_approvals: u32,
    pub approval_session_key: Option<String>,
    pub error_sessions: HashSet<String>,
    pub error_session_key: Option<String>,
    pub recent_summary: Option<String>,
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
            completed_session_key: None,
            running_count: 0,
            running_session_key: None,
            pending_approvals: 0,
            approval_session_key: None,
            error_sessions: HashSet::new(),
            error_session_key: None,
            recent_summary: None,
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

    /// 当前应展示的提示色调：错误 > 等待审批 > 运行中 > 正常。
    pub(crate) fn tone(&self) -> FloatingBallTone {
        if !self.error_sessions.is_empty() {
            FloatingBallTone::Error
        } else if self.pending_approvals > 0 {
            FloatingBallTone::Approval
        } else if self.running_count > 0 {
            FloatingBallTone::Running
        } else {
            FloatingBallTone::Normal
        }
    }

    /// 点击悬浮球直达的目标会话键（按 `错误 > 审批 > 完成 > 运行中` 选择）。
    pub(crate) fn target_session_key(&self) -> Option<&str> {
        self.error_session_key
            .as_deref()
            .filter(|k| self.error_sessions.contains(*k))
            .or_else(|| self.error_sessions.iter().next().map(String::as_str))
            .or_else(|| {
                (self.pending_approvals > 0)
                    .then_some(self.approval_session_key.as_deref())
                    .flatten()
            })
            .or(self.completed_session_key.as_deref())
            .or_else(|| {
                (self.running_count > 0)
                    .then_some(self.running_session_key.as_deref())
                    .flatten()
            })
    }

    /// 悬停摘要胶囊第一行状态文案。
    pub(crate) fn status_summary_line(&self) -> String {
        let mut parts = Vec::new();
        if !self.error_sessions.is_empty() {
            parts.push(format!("异常 {}", self.error_sessions.len()));
        }
        if self.pending_approvals > 0 {
            parts.push(format!("待审批 {}", self.pending_approvals));
        }
        if self.running_count > 0 {
            parts.push(format!("运行中 {}", self.running_count));
        }
        if self.completed_count > 0 {
            parts.push(format!("已完成 {}", self.completed_count));
        }
        if parts.is_empty() {
            "空闲 · 点击恢复主窗口".to_owned()
        } else {
            parts.join(" · ")
        }
    }

    /// 记录一次后台对话完成，并重新触发完成动画。
    #[cfg(test)]
    pub(crate) fn on_completed(&mut self, now: Instant) {
        self.on_completed_session(None, None, now);
    }

    /// 记录指定会话完成并保存直达目标与摘要。
    pub(crate) fn on_completed_session(
        &mut self,
        session_key: Option<String>,
        summary: Option<String>,
        now: Instant,
    ) {
        self.completed_count = self.completed_count.saturating_add(1);
        self.completion_epoch = self.completion_epoch.wrapping_add(1);
        self.last_completed_at = Some(now);
        if session_key.is_some() {
            self.completed_session_key = session_key;
        }
        if summary.is_some() {
            self.recent_summary = summary;
        }
    }

    /// 同步运行中会话数量与代表会话键；有变化返回 `true`。
    pub(crate) fn set_running(&mut self, count: u32, session_key: Option<String>) -> bool {
        let next_key = if count > 0 { session_key } else { None };
        let changed = self.running_count != count || self.running_session_key != next_key;
        self.running_count = count;
        self.running_session_key = next_key;
        changed
    }

    /// 同步等待审批的数量；新增审批时触发一次提醒动画。
    #[cfg(test)]
    pub(crate) fn set_pending_approvals(&mut self, count: u32, now: Instant) {
        self.set_approval_session(count, None, None, now);
    }

    /// 同步等待审批的数量、目标会话键与摘要；返回状态是否发生变化。
    pub(crate) fn set_approval_session(
        &mut self,
        count: u32,
        session_key: Option<String>,
        summary: Option<String>,
        now: Instant,
    ) -> bool {
        let next_key = if count > 0 {
            session_key.or_else(|| self.approval_session_key.clone())
        } else {
            None
        };
        let increased = count > self.pending_approvals;
        let changed = self.pending_approvals != count || self.approval_session_key != next_key;
        self.pending_approvals = count;
        self.approval_session_key = next_key;
        if increased && count > 0 {
            self.alert_epoch = self.alert_epoch.wrapping_add(1);
            self.last_alert_at = Some(now);
            if summary.is_some() {
                self.recent_summary = summary;
            }
        }
        changed
    }

    /// 记录某个会话进入错误状态（回合失败或异常退出）。
    pub(crate) fn mark_error(&mut self, session_key: &str, now: Instant) {
        let inserted = self.error_sessions.insert(session_key.to_owned());
        self.error_session_key = Some(session_key.to_owned());
        if inserted {
            self.alert_epoch = self.alert_epoch.wrapping_add(1);
            self.last_alert_at = Some(now);
        }
    }

    /// 清除某个会话的错误状态（后续成功完成或重新开始）。
    pub(crate) fn clear_error(&mut self, session_key: &str) -> bool {
        let removed = self.error_sessions.remove(session_key);
        if self.error_session_key.as_deref() == Some(session_key) {
            self.error_session_key = self.error_sessions.iter().next().cloned();
        }
        removed
    }

    /// 清空角标、审批与错误状态（恢复主窗口/重新最小化时调用）。
    pub(crate) fn reset_badge(&mut self) {
        self.completed_count = 0;
        self.completion_epoch = self.completion_epoch.wrapping_add(1);
        self.last_completed_at = None;
        self.completed_session_key = None;
        self.running_count = 0;
        self.running_session_key = None;
        self.pending_approvals = 0;
        self.approval_session_key = None;
        self.error_sessions.clear();
        self.error_session_key = None;
        self.recent_summary = None;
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

/// 将悬浮球左上角坐标钳制在显示器可用工作区内，并在靠近左/右边缘 `< 28px` 时吸附到 `12px`。
pub(crate) fn snap_floating_ball_origin(
    origin: (f32, f32),
    ball_size: f32,
    display: (f32, f32, f32, f32),
) -> (f32, f32) {
    let (dx, dy, dw, dh) = display;
    let min_x = dx + EDGE_MARGIN;
    let max_x = (dx + dw - ball_size - EDGE_MARGIN).max(min_x);
    let min_y = dy + EDGE_MARGIN;
    let max_y = (dy + dh - ball_size - EDGE_MARGIN).max(min_y);
    let mut x = origin.0.clamp(min_x, max_x);
    let y = origin.1.clamp(min_y, max_y);
    if (x - dx) < EDGE_SNAP_THRESHOLD {
        x = min_x;
    } else if (dx + dw - (x + ball_size)) < EDGE_SNAP_THRESHOLD {
        x = max_x;
    }
    (x, y)
}

/// 计算伴随弹窗（悬停摘要/右键菜单）坐标：默认在球体左侧，左侧空间不足时翻转到右侧。
pub(crate) fn compute_floating_ball_popup_origin(
    ball_origin: (f32, f32),
    ball_size: f32,
    popup_size: (f32, f32),
    display: (f32, f32, f32, f32),
) -> (f32, f32) {
    let (dx, dy, dw, dh) = display;
    let (pw, ph) = popup_size;
    let gap = 8.0;
    let left_x = ball_origin.0 - pw - gap;
    let right_x = ball_origin.0 + ball_size + gap;
    let x = if left_x >= dx + EDGE_MARGIN {
        left_x
    } else {
        right_x.min((dx + dw - pw - EDGE_MARGIN).max(dx + EDGE_MARGIN))
    };
    let max_y = (dy + dh - ph - EDGE_MARGIN).max(dy + EDGE_MARGIN);
    let centered_y = ball_origin.1 + (ball_size - ph) * 0.5;
    let y = centered_y.clamp(dy + EDGE_MARGIN, max_y);
    (x, y)
}

/// 悬浮球动效单一状态机（所有视觉层统一由本枚举驱动，避免布尔条件互相打架）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BallAnimMode {
    Idle,
    Hover,
    Pressed,
    Running,
    Completed,
    Approval,
    ErrorShake,
    ErrorStatic,
    Reduced,
}

/// 按严格优先级解析当前唯一动效模式。
pub(crate) fn resolve_ball_anim_mode(
    tone: FloatingBallTone,
    completion_active: bool,
    alert_active: bool,
    hovered: bool,
    pressed: bool,
    reduce_motion: bool,
) -> BallAnimMode {
    if reduce_motion {
        return BallAnimMode::Reduced;
    }
    if pressed {
        return BallAnimMode::Pressed;
    }
    match tone {
        FloatingBallTone::Error if alert_active => BallAnimMode::ErrorShake,
        FloatingBallTone::Error => BallAnimMode::ErrorStatic,
        FloatingBallTone::Approval => BallAnimMode::Approval,
        FloatingBallTone::Running => BallAnimMode::Running,
        FloatingBallTone::Normal if completion_active => BallAnimMode::Completed,
        FloatingBallTone::Normal if hovered => BallAnimMode::Hover,
        FloatingBallTone::Normal => BallAnimMode::Idle,
    }
}

/// 按主题深浅返回悬浮球实体材质配色：`(ball_bg, inner_bevel, base_border)`。
pub(crate) fn ball_surface_colors(theme: ArkeTheme) -> (gpui::Rgba, gpui::Rgba, gpui::Rgba) {
    if theme.is_dark() {
        (
            gpui::rgb(0x1B201E),
            gpui::rgba(0xFFFFFF18),
            gpui::rgba(0xFFFFFF28),
        )
    } else {
        (
            gpui::rgb(0xF6F4EE),
            gpui::rgba(0xFFFFFFCC),
            gpui::rgba(0x1C262228),
        )
    }
}

/// 计算完成双色涟漪（青绿先发、暖金延迟 `delay`）的直径与不透明度。
pub(crate) fn completion_ripple_radius(t: f32, delay: f32) -> Option<(f32, f32)> {
    let local = (t - delay) / (1.0 - delay).max(0.01);
    if !(0.0..=1.0).contains(&local) {
        return None;
    }
    let eased = crate::motion::ease_out_cubic(local);
    let size = BALL_SIZE + COMPLETION_RIPPLE_SPREAD * eased;
    let opacity = (1.0 - local).clamp(0.0, 1.0) * 0.85;
    Some((size, opacity))
}

/// 计算异常态瞬间阻尼正弦水平微震偏移（`±2.5px`，结束归零）。
pub(crate) fn error_shake_offset_x(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t >= 1.0 {
        return 0.0;
    }
    let decay = 1.0 - t;
    (t * std::f32::consts::TAU * 3.0).sin() * 2.5 * decay
}

/// 计算待审批态内暖金弧 `±6°` 温和钟摆旋转弧度（保持双弧抱核不穿模）。
pub(crate) fn approval_sway_radians(t: f32) -> f32 {
    let angle_deg = (t.clamp(0.0, 1.0) * std::f32::consts::TAU).sin() * 6.0;
    angle_deg.to_radians()
}

/// 计算静态 / 减少动画状态下的外青绿弧与内暖金弧角度（单位：度）。
pub(crate) fn static_arc_angles(tone: FloatingBallTone, hovered: bool) -> (f32, f32) {
    match tone {
        FloatingBallTone::Normal if hovered => (-5.0, 6.0),
        _ => (0.0, 0.0),
    }
}

/// 悬浮球独立窗口的根视图。
pub(crate) struct FloatingBallView {
    state: Rc<RefCell<FloatingBallState>>,
    main_window: AnyWindowHandle,
    shell: WeakEntity<crate::shell::ArcPiShell>,
    press_start: Option<Point<Pixels>>,
    drag_started: bool,
    drag_cooldown_until: Option<Instant>,
    hovered: bool,
    hover_seq: u64,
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
            drag_cooldown_until: None,
            hovered: false,
            hover_seq: 0,
        }
    }

    /// 强制清理悬停态并使旧的打开/关闭定时器失效。
    pub(crate) fn clear_hover(&mut self) {
        self.hovered = false;
        self.hover_seq = self.hover_seq.wrapping_add(1);
    }
}

impl Render for FloatingBallView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snapshot = self.state.borrow().clone();
        let palette = FmPalette::for_arke_theme(snapshot.theme);
        let now = Instant::now();
        let tone = snapshot.tone();
        let tone_color = match tone {
            FloatingBallTone::Error => palette.danger,
            FloatingBallTone::Approval => palette.warning,
            FloatingBallTone::Running => palette.signal(),
            FloatingBallTone::Normal => palette.success,
        };
        let alert_progress = snapshot.alert_animation_progress(now);
        let completion_progress = snapshot.animation_progress(now);
        let animation_key = if alert_progress.is_some() {
            format!("alert-{}", snapshot.alert_epoch)
        } else if completion_progress.is_some() {
            format!("complete-{}", snapshot.completion_epoch)
        } else {
            String::new()
        };
        let outer_green = gpui::rgb(BRAND_OUTER_GREEN);
        let inner_gold = gpui::rgb(BRAND_INNER_GOLD);
        let reduce = crate::motion::reduce_motion();
        let mode = resolve_ball_anim_mode(
            tone,
            completion_progress.is_some(),
            alert_progress.is_some(),
            self.hovered,
            self.press_start.is_some(),
            reduce,
        );
        let idle_dimmed = mode == BallAnimMode::Idle;
        let base_ball_size = match mode {
            BallAnimMode::Pressed => BALL_SIZE - 2.0,
            BallAnimMode::Hover => BALL_SIZE + 2.0,
            _ => BALL_SIZE,
        };
        let (static_outer_deg, static_inner_deg) = static_arc_angles(tone, self.hovered);

        let (ball_bg, inner_bevel, base_border) = ball_surface_colors(snapshot.theme);

        let make_ripple = |id: String, color: gpui::Rgba, delay: f32| {
            div()
                .absolute()
                .rounded(px(R_FULL))
                .border_1()
                .border_color(color)
                .with_animation(
                    SharedString::from(id),
                    Animation::new(Duration::from_millis(COMPLETION_ANIMATION_MS)),
                    move |el, t| match completion_ripple_radius(t, delay) {
                        Some((sz, op)) => {
                            let offset = (BALL_WINDOW_SIZE - sz) * 0.5;
                            el.w(px(sz))
                                .h(px(sz))
                                .left(px(offset))
                                .top(px(offset))
                                .opacity(op)
                        }
                        None => el.w(px(BALL_SIZE)).h(px(BALL_SIZE)).opacity(0.0),
                    },
                )
        };

        // 统一外环槽：采用紧贴球体背后的柔和半透明填充光晕，告别悬空脏灰细线框
        let mut ring_layers: Vec<AnyElement> = Vec::new();
        match mode {
            BallAnimMode::Completed => {
                ring_layers.push(
                    make_ripple(
                        format!("fb-ripple-outer-{}", snapshot.completion_epoch),
                        outer_green,
                        0.0,
                    )
                    .into_any_element(),
                );
                ring_layers.push(
                    make_ripple(
                        format!("fb-ripple-inner-{}", snapshot.completion_epoch),
                        inner_gold,
                        0.16,
                    )
                    .into_any_element(),
                );
            }
            BallAnimMode::Running => {
                ring_layers.push(
                    div()
                        .absolute()
                        .rounded(px(R_FULL))
                        .with_animation(
                            "fb-running-halo",
                            Animation::new(Duration::from_millis(LOOP_BREATH_MS)).repeat(),
                            move |el, t| {
                                let wave = (t.clamp(0.0, 1.0) * std::f32::consts::TAU)
                                    .sin()
                                    .mul_add(0.5, 0.5);
                                let sz = BALL_SIZE + 4.0 + 10.0 * wave;
                                let offset = (BALL_WINDOW_SIZE - sz) * 0.5;
                                el.w(px(sz))
                                    .h(px(sz))
                                    .left(px(offset))
                                    .top(px(offset))
                                    .bg(outer_green.alpha(0.10 + 0.16 * (1.0 - wave)))
                            },
                        )
                        .into_any_element(),
                );
            }
            BallAnimMode::Hover => {
                let sz = BALL_SIZE + 6.0;
                let offset = (BALL_WINDOW_SIZE - sz) * 0.5;
                ring_layers.push(
                    div()
                        .absolute()
                        .w(px(sz))
                        .h(px(sz))
                        .left(px(offset))
                        .top(px(offset))
                        .rounded(px(R_FULL))
                        .bg(outer_green.alpha(0.14))
                        .into_any_element(),
                );
            }
            BallAnimMode::Approval | BallAnimMode::ErrorShake | BallAnimMode::ErrorStatic => {
                let sz = BALL_SIZE + 8.0;
                let offset = (BALL_WINDOW_SIZE - sz) * 0.5;
                let color = if mode == BallAnimMode::Approval {
                    inner_gold
                } else {
                    palette.danger
                };
                ring_layers.push(
                    div()
                        .absolute()
                        .w(px(sz))
                        .h(px(sz))
                        .left(px(offset))
                        .top(px(offset))
                        .rounded(px(R_FULL))
                        .bg(color.alpha(0.20))
                        .into_any_element(),
                );
            }
            BallAnimMode::Reduced if tone != FloatingBallTone::Normal => {
                let sz = BALL_SIZE + 8.0;
                let offset = (BALL_WINDOW_SIZE - sz) * 0.5;
                ring_layers.push(
                    div()
                        .absolute()
                        .w(px(sz))
                        .h(px(sz))
                        .left(px(offset))
                        .top(px(offset))
                        .rounded(px(R_FULL))
                        .bg(tone_color.alpha(0.20))
                        .into_any_element(),
                );
            }
            _ => {}
        }

        // 三层图标：统一由 BallAnimMode 驱动，保持「双弧抱核」完整构图绝不穿模
        let static_svg = |path: &'static str, color: gpui::Rgba, deg: f32| {
            svg()
                .path(path)
                .size(px(MARK_SIZE))
                .text_color(color)
                .with_transformation(Transformation::rotate(radians(deg.to_radians())))
                .into_any_element()
        };
        let (outer_layer, inner_layer): (AnyElement, AnyElement) = match mode {
            BallAnimMode::Running => (
                svg()
                    .path("brand/arcpi-ball-outer.svg")
                    .size(px(MARK_SIZE))
                    .text_color(outer_green)
                    .with_animation(
                        "fb-outer-breath",
                        Animation::new(Duration::from_millis(LOOP_BREATH_MS)).repeat(),
                        |el, t| {
                            let deg = (t * std::f32::consts::TAU).sin() * -5.0;
                            el.with_transformation(Transformation::rotate(radians(
                                deg.to_radians(),
                            )))
                        },
                    )
                    .into_any_element(),
                svg()
                    .path("brand/arcpi-ball-inner.svg")
                    .size(px(MARK_SIZE))
                    .text_color(inner_gold)
                    .with_animation(
                        "fb-inner-breath",
                        Animation::new(Duration::from_millis(LOOP_BREATH_MS)).repeat(),
                        |el, t| {
                            let deg = (t * std::f32::consts::TAU).sin() * 5.0;
                            el.with_transformation(Transformation::rotate(radians(
                                deg.to_radians(),
                            )))
                        },
                    )
                    .into_any_element(),
            ),
            BallAnimMode::Approval => (
                static_svg("brand/arcpi-ball-outer.svg", outer_green, 0.0),
                svg()
                    .path("brand/arcpi-ball-inner.svg")
                    .size(px(MARK_SIZE))
                    .text_color(inner_gold)
                    .with_animation(
                        "fb-inner-sway",
                        Animation::new(Duration::from_millis(LOOP_BREATH_MS)).repeat(),
                        |el, t| {
                            el.with_transformation(Transformation::rotate(radians(
                                approval_sway_radians(t),
                            )))
                        },
                    )
                    .into_any_element(),
            ),
            BallAnimMode::Hover => (
                static_svg("brand/arcpi-ball-outer.svg", outer_green, static_outer_deg),
                static_svg("brand/arcpi-ball-inner.svg", inner_gold, static_inner_deg),
            ),
            _ => (
                static_svg("brand/arcpi-ball-outer.svg", outer_green, 0.0),
                static_svg("brand/arcpi-ball-inner.svg", inner_gold, 0.0),
            ),
        };

        let core_layer = img("brand/arcpi-ball-core.svg")
            .w(px(MARK_SIZE))
            .h(px(MARK_SIZE))
            .flex_shrink_0();

        let mark_box = div()
            .relative()
            .size(px(MARK_SIZE))
            .flex_shrink_0()
            .child(div().absolute().inset_0().child(outer_layer))
            .child(div().absolute().inset_0().child(inner_layer))
            .child(div().absolute().inset_0().child(core_layer));

        let layered_mark: AnyElement = if mode == BallAnimMode::ErrorShake {
            mark_box
                .with_animation(
                    SharedString::from(format!("fb-error-shake-{}", snapshot.alert_epoch)),
                    Animation::new(Duration::from_millis(ERROR_SHAKE_MS)),
                    |el, t| el.left(px(error_shake_offset_x(t))),
                )
                .into_any_element()
        } else {
            mark_box.into_any_element()
        };

        let ball = div()
            .relative()
            .size(px(base_ball_size))
            .rounded(px(R_FULL))
            .bg(ball_bg)
            .border_1()
            .border_color(match tone {
                FloatingBallTone::Error => palette.danger,
                FloatingBallTone::Approval => inner_gold,
                FloatingBallTone::Running => outer_green,
                FloatingBallTone::Normal if self.hovered => outer_green.alpha(0.75),
                FloatingBallTone::Normal => base_border,
            })
            .shadow(palette.elev_float())
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .absolute()
                    .inset(px(1.0))
                    .rounded(px(R_FULL))
                    .border_1()
                    .border_color(inner_bevel),
            )
            .child(layered_mark);

        let ball = if mode == BallAnimMode::Completed {
            ball.with_animation(
                SharedString::from(format!("fb-complete-bounce-{animation_key}")),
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

        enum BadgeSpec {
            Dot(gpui::Rgba),
            Pill {
                label: String,
                bg: gpui::Rgba,
                fg: gpui::Rgba,
            },
        }
        let badge_spec = match tone {
            FloatingBallTone::Error => Some(BadgeSpec::Pill {
                label: "!".to_owned(),
                bg: palette.danger,
                fg: palette.on_accent,
            }),
            FloatingBallTone::Approval => Some(BadgeSpec::Pill {
                label: if snapshot.pending_approvals > 1 {
                    snapshot.pending_approvals.to_string()
                } else {
                    "!".to_owned()
                },
                bg: inner_gold,
                fg: gpui::rgb(BADGE_INK_DARK),
            }),
            FloatingBallTone::Running => {
                if snapshot.running_count > 1 {
                    Some(BadgeSpec::Pill {
                        label: snapshot.running_count.to_string(),
                        bg: outer_green,
                        fg: palette.on_accent,
                    })
                } else {
                    Some(BadgeSpec::Dot(outer_green))
                }
            }
            FloatingBallTone::Normal if snapshot.completed_count > 0 => {
                let count = snapshot.completed_count;
                Some(BadgeSpec::Pill {
                    label: if count > 99 {
                        "99+".to_owned()
                    } else {
                        count.to_string()
                    },
                    bg: outer_green,
                    fg: palette.on_accent,
                })
            }
            FloatingBallTone::Normal => None,
        };
        let badge = badge_spec.map(|spec| match spec {
            BadgeSpec::Dot(color) => div()
                .absolute()
                .top(px(STATUS_DOT_OFFSET))
                .right(px(STATUS_DOT_OFFSET))
                .size(px(STATUS_DOT_SIZE))
                .rounded(px(R_FULL))
                .bg(color)
                .border_2()
                .border_color(ball_bg),
            BadgeSpec::Pill { label, bg, fg } => div()
                .absolute()
                .top(px(BADGE_OFFSET))
                .right(px(BADGE_OFFSET))
                .min_w(px(BADGE_SIZE))
                .h(px(BADGE_SIZE))
                .px(px(4.5))
                .rounded(px(R_FULL))
                .bg(bg)
                .border_2()
                .border_color(ball_bg)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.0))
                .font_weight(FW_STRONG)
                .text_color(fg)
                .child(label),
        });

        let ball_bounds = window.bounds();
        let display_bounds = window.display(cx).map(|d| d.visible_bounds());

        div()
            .id("arcpi-floating-ball")
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .opacity(if idle_dimmed { 0.92 } else { 1.0 })
            .on_hover(cx.listener(move |this, hovered: &bool, _window, cx| {
                this.hovered = *hovered;
                this.hover_seq = this.hover_seq.wrapping_add(1);
                let seq = this.hover_seq;
                if *hovered {
                    cx.spawn(async move |weak, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(350))
                            .await;
                        let _ = weak.update(cx, |view, cx| {
                            if view.hovered && view.hover_seq == seq {
                                let _ = view.shell.update(cx, |shell, cx| {
                                    shell.open_floating_ball_popup(
                                        FloatingBallPopupKind::HoverSummary,
                                        ball_bounds,
                                        display_bounds,
                                        cx,
                                    );
                                });
                            }
                        });
                    })
                    .detach();
                } else {
                    cx.spawn(async move |weak, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(120))
                            .await;
                        let _ = weak.update(cx, |view, cx| {
                            if !view.hovered && view.hover_seq == seq {
                                let _ = view.shell.update(cx, |shell, cx| {
                                    shell.close_floating_ball_popup_if_kind(
                                        FloatingBallPopupKind::HoverSummary,
                                        cx,
                                    );
                                });
                            }
                        });
                    })
                    .detach();
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let bounds = window.bounds();
                    let display = window.display(cx).map(|d| d.visible_bounds());
                    let _ = this.shell.update(cx, |shell, cx| {
                        shell.open_floating_ball_popup(
                            FloatingBallPopupKind::ContextMenu,
                            bounds,
                            display,
                            cx,
                        );
                    });
                }),
            )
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
                    // Win32 WM_NCLBUTTONDOWN/HTCAPTION 会吞掉 mouse_up，触发后立即复位状态并设冷却期。
                    this.press_start = None;
                    this.drag_started = false;
                    this.drag_cooldown_until = Some(Instant::now() + Duration::from_millis(180));
                    let _ = this.shell.update(cx, |shell, cx| {
                        shell.close_floating_ball_popup(cx);
                        shell.begin_floating_ball_drag();
                    });
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let in_cooldown = this
                        .drag_cooldown_until
                        .is_some_and(|until| Instant::now() < until);
                    let dragged = this.drag_started;
                    this.press_start = None;
                    this.drag_started = false;
                    if !dragged && !in_cooldown {
                        let main_window = this.main_window;
                        let _ = this.shell.update(cx, |shell, cx| {
                            shell.activate_from_floating_ball(main_window, true, cx);
                        });
                    }
                    cx.notify();
                }),
            )
            .children(ring_layers)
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
        let expected = 300.0 / COMPLETION_ANIMATION_MS as f32;
        assert!((progress - expected).abs() < 0.01);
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

    #[test]
    fn running_tone_priority_and_target_session_selection() {
        let start = Instant::now();
        let mut state = FloatingBallState::new(ArkeTheme::Dark);
        assert!(state.target_session_key().is_none());

        assert!(state.set_running(1, Some("run-1".to_owned())));
        assert_eq!(state.tone(), FloatingBallTone::Running);
        assert_eq!(state.target_session_key(), Some("run-1"));

        state.on_completed_session(Some("done-1".to_owned()), Some("已完成".to_owned()), start);
        assert_eq!(state.target_session_key(), Some("done-1"));

        state.set_approval_session(1, Some("ask-1".to_owned()), None, start);
        assert_eq!(state.tone(), FloatingBallTone::Approval);
        assert_eq!(state.target_session_key(), Some("ask-1"));

        state.mark_error("err-1", start);
        assert_eq!(state.tone(), FloatingBallTone::Error);
        assert_eq!(state.target_session_key(), Some("err-1"));
        assert_eq!(
            state.status_summary_line(),
            "异常 1 · 待审批 1 · 运行中 1 · 已完成 1"
        );
    }

    #[test]
    fn snap_floating_ball_origin_clamps_and_snaps_edges() {
        let display = (0.0, 0.0, 1920.0, 1080.0);
        // 丢出屏幕范围会被钳制回工作区内
        assert_eq!(
            snap_floating_ball_origin((-50.0, 2000.0), 88.0, display),
            (12.0, 980.0)
        );
        // 靠近左侧 < 28px 自动吸附到 12px
        assert_eq!(
            snap_floating_ball_origin((20.0, 400.0), 88.0, display),
            (12.0, 400.0)
        );
        // 靠近右侧 < 28px 自动吸附到右边缘留 12px
        assert_eq!(
            snap_floating_ball_origin((1815.0, 400.0), 88.0, display),
            (1820.0, 400.0)
        );
        // 中间位置保持原样
        assert_eq!(
            snap_floating_ball_origin((900.0, 500.0), 88.0, display),
            (900.0, 500.0)
        );
    }

    #[test]
    fn popup_origin_flips_side_near_left_edge() {
        let display = (0.0, 0.0, 1920.0, 1080.0);
        let left =
            compute_floating_ball_popup_origin((1820.0, 500.0), 88.0, (220.0, 58.0), display);
        assert_eq!(left, (1592.0, 515.0));
        let right = compute_floating_ball_popup_origin((12.0, 500.0), 88.0, (220.0, 58.0), display);
        assert_eq!(right, (108.0, 515.0));
    }

    #[test]
    fn orbital_animation_math_curves_stay_bounded_and_settle() {
        // 双色涟漪：延迟前不可见，推进时尺寸单调增大且结束时透明度归零
        assert!(completion_ripple_radius(0.1, 0.16).is_none());
        let (r1, o1) = completion_ripple_radius(0.2, 0.0).unwrap();
        let (r2, o2) = completion_ripple_radius(0.9, 0.0).unwrap();
        assert!(r2 > r1 && o1 > o2);
        assert_eq!(completion_ripple_radius(1.0, 0.0).unwrap().1, 0.0);

        // 异常微震有界且结束时精确归零
        assert!(error_shake_offset_x(0.15).abs() <= 2.5);
        assert_eq!(error_shake_offset_x(1.0), 0.0);

        // 审批钟摆角度控制在 ±6° 内
        assert!(approval_sway_radians(0.25).to_degrees() <= 6.01);
        assert!(approval_sway_radians(0.75).to_degrees() >= -6.01);

        // 静态角映射（保持完整抱核构图）
        assert_eq!(
            static_arc_angles(FloatingBallTone::Normal, false),
            (0.0, 0.0)
        );
        assert_eq!(
            static_arc_angles(FloatingBallTone::Normal, true),
            (-5.0, 6.0)
        );
        assert_eq!(
            static_arc_angles(FloatingBallTone::Approval, false),
            (0.0, 0.0)
        );
        assert_eq!(
            static_arc_angles(FloatingBallTone::Error, false),
            (0.0, 0.0)
        );
    }

    #[test]
    fn resolve_ball_anim_mode_has_clear_single_priority() {
        assert_eq!(
            resolve_ball_anim_mode(FloatingBallTone::Running, true, true, true, true, true),
            BallAnimMode::Reduced
        );
        assert_eq!(
            resolve_ball_anim_mode(FloatingBallTone::Error, true, true, true, true, false),
            BallAnimMode::Pressed
        );
        assert_eq!(
            resolve_ball_anim_mode(FloatingBallTone::Error, false, true, false, false, false),
            BallAnimMode::ErrorShake
        );
        assert_eq!(
            resolve_ball_anim_mode(FloatingBallTone::Error, false, false, false, false, false),
            BallAnimMode::ErrorStatic
        );
        assert_eq!(
            resolve_ball_anim_mode(FloatingBallTone::Approval, true, false, false, false, false),
            BallAnimMode::Approval
        );
        assert_eq!(
            resolve_ball_anim_mode(FloatingBallTone::Running, true, false, false, false, false),
            BallAnimMode::Running
        );
        assert_eq!(
            resolve_ball_anim_mode(FloatingBallTone::Normal, true, false, true, false, false),
            BallAnimMode::Completed
        );
        assert_eq!(
            resolve_ball_anim_mode(FloatingBallTone::Normal, false, false, true, false, false),
            BallAnimMode::Hover
        );
        assert_eq!(
            resolve_ball_anim_mode(FloatingBallTone::Normal, false, false, false, false, false),
            BallAnimMode::Idle
        );
    }

    #[test]
    fn ball_geometry_stays_inside_elliptic_region() {
        const {
            assert!(MARK_SIZE < BALL_SIZE);
        }
        let radius = std::hint::black_box(BALL_WINDOW_SIZE * 0.5);
        assert!(BALL_SIZE * 0.5 < radius);
        // 弹跳、运行光晕、审批/错误光晕、最大完成涟漪均严格在窗口内切圆内
        assert!((BALL_SIZE + 4.0) * 0.5 < radius);
        assert!((BALL_SIZE + 4.0 + 10.0) * 0.5 < radius);
        assert!((BALL_SIZE + 8.0) * 0.5 < radius);
        assert!((BALL_SIZE + COMPLETION_RIPPLE_SPREAD) * 0.5 < radius);

        // 单任务运行状态点外缘距圆心 < radius
        let dot_r = STATUS_DOT_SIZE * 0.5;
        let dot_cx = (BALL_WINDOW_SIZE - STATUS_DOT_OFFSET - dot_r) - radius;
        let dot_cy = (STATUS_DOT_OFFSET + dot_r) - radius;
        assert!((dot_cx.hypot(dot_cy) + dot_r) < radius);

        // 紧凑角标圆外缘与包围盒右上角距圆心均 < radius
        let badge_r = BADGE_SIZE * 0.5;
        let badge_cx = (BALL_WINDOW_SIZE - BADGE_OFFSET - badge_r) - radius;
        let badge_cy = (BADGE_OFFSET + badge_r) - radius;
        assert!((badge_cx.hypot(badge_cy) + badge_r) < radius);
        let corner_dx = (BALL_WINDOW_SIZE - BADGE_OFFSET) - radius;
        let corner_dy = BADGE_OFFSET - radius;
        assert!(corner_dx.hypot(corner_dy) < radius);

        // 深浅主题材质配色分离
        let dark = ball_surface_colors(ArkeTheme::Dark);
        let light = ball_surface_colors(ArkeTheme::Light);
        assert_ne!(dark.0, light.0);
        assert_eq!(ball_surface_colors(ArkeTheme::Gray), dark);
        assert_eq!(ball_surface_colors(ArkeTheme::Jade), dark);
        assert_eq!(ball_surface_colors(ArkeTheme::Paper), light);
        assert_eq!(ball_surface_colors(ArkeTheme::Mist), light);
    }
}
