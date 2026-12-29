//! 主窗口最小化后的桌面悬浮球窗口：项目 Logo、运行/审批/错误/完成状态、位置吸附与伴随菜单。

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    div, point, prelude::*, px, radians, size, svg, Animation, AnimationExt, AnyElement,
    AnyWindowHandle, Context, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, Render,
    SharedString, Transformation, WeakEntity, Window,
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
/// 完成单次青绿涟漪最大外扩增量（`56 + 22 = 78px`，半径 39px < 44px）。
const COMPLETION_RIPPLE_SPREAD: f32 = 22.0;
/// 图标原始品牌色（外青绿弧 / 内暖金弧）、低饱和朱砂红与石块固定配色。
const BRAND_OUTER_GREEN: u32 = 0x4E7B67;
const BRAND_INNER_GOLD: u32 = 0xE8BD58;
const BRAND_ERROR_CINNABAR: u32 = 0xD9534F;
const BADGE_INK_DARK: u32 = 0x1E2421;
const CORE_BASE_COLOR: u32 = 0xB4C6BA;
const CORE_LIGHT_COLOR: u32 = 0xDFE7E1;
const CORE_SHADOW_COLOR: u32 = 0x91A397;
const CORE_STROKE_COLOR: u32 = 0x547765;
/// 石块拆层 SVG `viewBox="11.25 6.95 10 10"` 在 `38×38` 图标框中的缩放与静止坐标。
const CORE_SVG_SCALE: f32 = MARK_SIZE / 24.0;
const CORE_SIZE: f32 = 10.0 * CORE_SVG_SCALE;
const CORE_REST_LEFT: f32 = 11.25 * CORE_SVG_SCALE;
const CORE_REST_TOP: f32 = 6.95 * CORE_SVG_SCALE;
/// `38×38` 图标框与石块静止中心相对 `88×88` 窗口中心 `(44, 44)` 的偏移。
const MARK_ORIGIN: f32 = (BALL_WINDOW_SIZE - MARK_SIZE) * 0.5;
const CORE_REST_CENTER_DX: f32 = MARK_ORIGIN + 16.25 * CORE_SVG_SCALE - BALL_WINDOW_SIZE * 0.5;
const CORE_REST_CENTER_DY: f32 = MARK_ORIGIN + 11.95 * CORE_SVG_SCALE - BALL_WINDOW_SIZE * 0.5;
/// 运行中态：石块绕 56px 球体外缘做圆周公转的轨道半径（替代原右上角绿点）。
const RUNNING_ORBIT_RADIUS: f32 = BALL_SIZE * 0.5;
/// 边缘安全留白与自动吸附阈值。
const EDGE_MARGIN: f32 = 12.0;
const EDGE_SNAP_THRESHOLD: f32 = 28.0;
/// 五阶段石块核心动效时长。
pub(crate) const COMPLETION_DROP_BOUNCE_MS: u64 = 750;
#[cfg(test)]
pub(crate) const COMPLETION_ANIMATION_MS: u64 = COMPLETION_DROP_BOUNCE_MS;
pub(crate) const COMPLETION_DWELL_MS: u64 = 4000;
const ERROR_CYCLE_MS: u64 = 1850;
const APPROVAL_CYCLE_MS: u64 = 2500;
const RUNNING_CYCLE_MS: u64 = 2800;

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
    pub orbit_started_at: Option<Instant>,
    pub last_orbit_stopped: Option<(f32, Instant)>,
    pub completion_start_theta: f32,
    pub completion_orbit_arc: f32,
    pub completion_orbit_ms: u64,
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
            orbit_started_at: None,
            last_orbit_stopped: None,
            completion_start_theta: 0.0,
            completion_orbit_arc: 0.0,
            completion_orbit_ms: 0,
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

    /// 记录指定会话完成并保存直达目标与摘要；若此前处于公转运行态，记录收尾弧长实现无缝衔接。
    pub(crate) fn on_completed_session(
        &mut self,
        session_key: Option<String>,
        summary: Option<String>,
        now: Instant,
    ) {
        let top_theta = drop_top_theta();
        let active_theta = self
            .orbit_started_at
            .map(|started| orbit_theta_at(started, now))
            .or_else(|| {
                self.last_orbit_stopped
                    .take()
                    .and_then(|(theta, stopped_at)| {
                        (now.saturating_duration_since(stopped_at) < Duration::from_secs(2))
                            .then_some(theta)
                    })
            });
        if let Some(start_theta) = active_theta {
            let tau = std::f32::consts::TAU;
            let rem = (top_theta - start_theta).rem_euclid(tau);
            let arc = if rem < 0.20 * tau { rem + tau } else { rem };
            let orbit_ms = ((arc / tau) * RUNNING_CYCLE_MS as f32).round() as u64;
            self.completion_start_theta = start_theta;
            self.completion_orbit_arc = arc;
            self.completion_orbit_ms = orbit_ms;
        } else {
            self.completion_start_theta = top_theta;
            self.completion_orbit_arc = 0.0;
            self.completion_orbit_ms = 0;
        }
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
        if count > 0 && self.orbit_started_at.is_none() {
            self.orbit_started_at = Some(Instant::now());
            self.last_orbit_stopped = None;
        } else if count == 0 {
            if let Some(started) = self.orbit_started_at.take() {
                let now = Instant::now();
                self.last_orbit_stopped = Some((orbit_theta_at(started, now), now));
            }
        }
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
        self.orbit_started_at = None;
        self.last_orbit_stopped = None;
        self.completion_start_theta = 0.0;
        self.completion_orbit_arc = 0.0;
        self.completion_orbit_ms = 0;
        self.pending_approvals = 0;
        self.approval_session_key = None;
        self.error_sessions.clear();
        self.error_session_key = None;
        self.recent_summary = None;
        self.alert_epoch = self.alert_epoch.wrapping_add(1);
        self.last_alert_at = None;
    }

    /// 当前完成动画总时长（收尾公转时长 + 下落轻跃阻尼时长）。
    pub(crate) fn completion_total_ms(&self) -> u64 {
        self.completion_orbit_ms + COMPLETION_DROP_BOUNCE_MS
    }

    fn progress_since_duration(
        started: Option<Instant>,
        duration_ms: u64,
        now: Instant,
    ) -> Option<f32> {
        let started = started?;
        let total = duration_ms.max(1);
        let elapsed = now.saturating_duration_since(started).as_millis() as u64;
        if elapsed >= total {
            None
        } else {
            Some(elapsed as f32 / total as f32)
        }
    }

    /// 当前完成动画进度 `0..1`；没有动画或已结束时返回 `None`。
    pub(crate) fn animation_progress(&self, now: Instant) -> Option<f32> {
        Self::progress_since_duration(self.last_completed_at, self.completion_total_ms(), now)
    }

    /// 刚完成后的驻留窗口（动画时长 + 驻留 `4000ms`）是否仍在生效。
    pub(crate) fn completion_dwell_active(&self, now: Instant) -> bool {
        let Some(started) = self.last_completed_at else {
            return false;
        };
        let elapsed = now.saturating_duration_since(started).as_millis() as u64;
        elapsed < self.completion_total_ms() + COMPLETION_DWELL_MS
    }

    /// 当前审批/错误提醒动画进度 `0..1`。
    #[cfg(test)]
    pub(crate) fn alert_animation_progress(&self, now: Instant) -> Option<f32> {
        Self::progress_since_duration(self.last_alert_at, COMPLETION_ANIMATION_MS, now)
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
    CompletedDwell,
    Approval,
    Error,
    Reduced,
}

/// 完成数字角标仅在石块完全落下并平稳后显示（动画进行中暂不展示）。
pub(crate) fn should_show_completed_badge(
    tone: FloatingBallTone,
    completed_count: u32,
    mode: BallAnimMode,
) -> bool {
    tone == FloatingBallTone::Normal && completed_count > 0 && mode != BallAnimMode::Completed
}

/// 按严格优先级解析当前唯一动效模式。
pub(crate) fn resolve_ball_anim_mode(
    tone: FloatingBallTone,
    completion_active: bool,
    completion_dwell: bool,
    hovered: bool,
    pressed: bool,
    reduce_motion: bool,
) -> BallAnimMode {
    if reduce_motion {
        return BallAnimMode::Reduced;
    }
    match tone {
        FloatingBallTone::Error => BallAnimMode::Error,
        FloatingBallTone::Approval => BallAnimMode::Approval,
        FloatingBallTone::Running => BallAnimMode::Running,
        FloatingBallTone::Normal if pressed => BallAnimMode::Pressed,
        FloatingBallTone::Normal if completion_active => BallAnimMode::Completed,
        FloatingBallTone::Normal if completion_dwell => BallAnimMode::CompletedDwell,
        FloatingBallTone::Normal if hovered => BallAnimMode::Hover,
        FloatingBallTone::Normal => BallAnimMode::Idle,
    }
}

/// 石块核心几何姿态（固定配色，无明暗变化）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CorePose {
    pub dx: f32,
    pub dy: f32,
    pub deg: f32,
    pub scale: f32,
}

impl CorePose {
    pub(crate) const REST: Self = Self {
        dx: 0.0,
        dy: 0.0,
        deg: 0.0,
        scale: 1.0,
    };
}

/// 异常态：前 `350ms` 原地短促左右震颤 3 下（`±2.5px` + `±6°`），后 `1500ms` 停顿。
pub(crate) fn error_core_pose(t: f32) -> CorePose {
    let t = t.clamp(0.0, 1.0);
    let active_frac = 350.0 / ERROR_CYCLE_MS as f32;
    if t >= active_frac {
        return CorePose::REST;
    }
    let u = t / active_frac;
    let env = (u * std::f32::consts::PI).sin();
    let osc = (u * std::f32::consts::TAU * 3.0).sin();
    CorePose {
        dx: osc * 2.5 * env,
        dy: 0.0,
        deg: osc * 6.0 * env,
        scale: 1.0,
    }
}

/// 待审批态：前 `500ms` 悬停轻叩两下（最高 `-3px`），后 `2000ms` 停顿。
pub(crate) fn approval_core_pose(t: f32) -> CorePose {
    let t = t.clamp(0.0, 1.0);
    let active_frac = 500.0 / APPROVAL_CYCLE_MS as f32;
    if t >= active_frac {
        return CorePose::REST;
    }
    let u = t / active_frac;
    let (dy, deg) = if u < 0.5 {
        let wave = (u * 2.0 * std::f32::consts::PI).sin();
        (-3.0 * wave, -5.0 * wave)
    } else {
        let wave = ((u - 0.5) * 2.0 * std::f32::consts::PI).sin();
        (-2.4 * wave, -4.0 * wave)
    };
    CorePose {
        dx: 0.0,
        dy,
        deg,
        scale: 1.0,
    }
}

/// 石块静止位置垂直正上方在公转轨道圆上的 Y 偏移（相对 `88×88` 窗口中心）。
fn drop_top_dy() -> f32 {
    -(RUNNING_ORBIT_RADIUS * RUNNING_ORBIT_RADIUS - CORE_REST_CENTER_DX * CORE_REST_CENTER_DX)
        .max(0.0)
        .sqrt()
}

/// 石块静止位置垂直正上方在公转轨道圆上的极角（弧度）。
fn drop_top_theta() -> f32 {
    drop_top_dy().atan2(CORE_REST_CENTER_DX)
}

/// 给定公转起始时刻与当前时刻，计算石块在圆周轨道上的连续极角（弧度）。
pub(crate) fn orbit_theta_at(started: Instant, now: Instant) -> f32 {
    let secs = now.saturating_duration_since(started).as_secs_f32();
    -std::f32::consts::FRAC_PI_4
        + (secs / (RUNNING_CYCLE_MS as f32 / 1000.0)) * std::f32::consts::TAU
}

/// 给定极角，返回石块相对球心（88×88 窗口中心）的 GPU 亚像素浮点平移偏移 `(dx, dy)`。
pub(crate) fn running_orbit_delta_for_theta(theta: f32) -> (f32, f32) {
    (
        RUNNING_ORBIT_RADIUS * theta.cos(),
        RUNNING_ORBIT_RADIUS * theta.sin(),
    )
}

/// 运行中态：返回石块相对球心（88×88 窗口中心）的 GPU 亚像素浮点平移偏移 `(dx, dy)`。
#[cfg(test)]
pub(crate) fn running_orbit_delta(t: f32) -> (f32, f32) {
    let theta = -std::f32::consts::FRAC_PI_4 + t.clamp(0.0, 1.0) * std::f32::consts::TAU;
    running_orbit_delta_for_theta(theta)
}

/// 运行中态：石块替代外侧绿点，从右上角出发绕球体外缘匀速圆周公转，不自身旋转。
#[cfg(test)]
pub(crate) fn running_orbit_offset(t: f32) -> (f32, f32) {
    let (dx, dy) = running_orbit_delta(t);
    let center = BALL_WINDOW_SIZE * 0.5;
    (center + dx - CORE_SIZE * 0.5, center + dy - CORE_SIZE * 0.5)
}

/// 刚完成态：从当前公转角无缝收尾至静止位正上方，垂直自由落体、轻跃一次并柔和阻尼归位（不放大、不旋转）。
pub(crate) fn completed_return_delta(
    t: f32,
    start_theta: f32,
    orbit_arc: f32,
    orbit_ms: u64,
) -> (f32, f32) {
    let t = t.clamp(0.0, 1.0);
    let total_ms = (orbit_ms + COMPLETION_DROP_BOUNCE_MS).max(1) as f32;
    let orbit_frac = orbit_ms as f32 / total_ms;
    if orbit_ms > 0 && t < orbit_frac {
        let u = t / orbit_frac;
        return running_orbit_delta_for_theta(start_theta + orbit_arc * u);
    }
    let u = if orbit_frac >= 1.0 {
        1.0
    } else {
        ((t - orbit_frac) / (1.0 - orbit_frac)).clamp(0.0, 1.0)
    };
    let top_y = drop_top_dy();
    let rest_y = CORE_REST_CENTER_DY;
    let y = if u < 0.42 {
        let g = (u / 0.42).powi(2);
        top_y + (rest_y - top_y) * g
    } else if u < 0.80 {
        let p = (u - 0.42) / 0.38;
        let hop = 4.0 * p * (1.0 - p);
        rest_y - 5.5 * hop
    } else {
        let q = (u - 0.80) / 0.20;
        let dip = (q * std::f32::consts::PI).sin() * (1.0 - q);
        rest_y + 1.2 * dip
    };
    (CORE_REST_CENTER_DX, y)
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

/// 计算完成细环的直径与不透明度。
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

fn core_layer_box(pose: CorePose) -> (f32, f32, f32) {
    let sz = CORE_SIZE * pose.scale;
    let left = CORE_REST_LEFT - (sz - CORE_SIZE) * 0.5 + pose.dx;
    let top = CORE_REST_TOP - (sz - CORE_SIZE) * 0.5 + pose.dy;
    (sz, left, top)
}

fn stone_core_svg_stack(sz: f32, deg: f32) -> Vec<AnyElement> {
    const LAYERS: [(&str, u32); 4] = [
        ("brand/arcpi-ball-core-base.svg", CORE_BASE_COLOR),
        ("brand/arcpi-ball-core-light.svg", CORE_LIGHT_COLOR),
        ("brand/arcpi-ball-core-shadow.svg", CORE_SHADOW_COLOR),
        ("brand/arcpi-ball-core-stroke.svg", CORE_STROKE_COLOR),
    ];
    let rot = Transformation::rotate(radians(deg.to_radians()));
    LAYERS
        .into_iter()
        .map(|(path, color)| {
            div()
                .absolute()
                .inset_0()
                .child(
                    svg()
                        .path(path)
                        .size(px(sz))
                        .text_color(gpui::rgb(color))
                        .with_transformation(rot),
                )
                .into_any_element()
        })
        .collect()
}

fn render_static_stone_core(pose: CorePose) -> AnyElement {
    let (sz, left, top) = core_layer_box(pose);
    div()
        .absolute()
        .left(px(left))
        .top(px(top))
        .size(px(sz))
        .children(stone_core_svg_stack(sz, pose.deg))
        .into_any_element()
}

fn render_animated_stone_core(
    key_prefix: String,
    duration_ms: u64,
    repeat: bool,
    pose_fn: fn(f32) -> CorePose,
) -> AnyElement {
    const LAYERS: [(&str, &str, u32); 4] = [
        ("base", "brand/arcpi-ball-core-base.svg", CORE_BASE_COLOR),
        ("light", "brand/arcpi-ball-core-light.svg", CORE_LIGHT_COLOR),
        (
            "shadow",
            "brand/arcpi-ball-core-shadow.svg",
            CORE_SHADOW_COLOR,
        ),
        (
            "stroke",
            "brand/arcpi-ball-core-stroke.svg",
            CORE_STROKE_COLOR,
        ),
    ];
    let make_anim = || {
        let anim = Animation::new(Duration::from_millis(duration_ms));
        if repeat {
            anim.repeat_synced()
        } else {
            anim
        }
    };
    let mut container = div()
        .absolute()
        .left(px(CORE_REST_LEFT))
        .top(px(CORE_REST_TOP))
        .size(px(CORE_SIZE));
    for (name, path, color) in LAYERS {
        container = container.child(
            div().absolute().inset_0().child(
                svg()
                    .path(path)
                    .size(px(CORE_SIZE))
                    .text_color(gpui::rgb(color))
                    .with_animation(
                        SharedString::from(format!("{key_prefix}-{name}")),
                        make_anim(),
                        move |el, t| {
                            let pose = pose_fn(t);
                            el.with_transformation(
                                Transformation::translate(point(px(pose.dx), px(pose.dy)))
                                    .with_rotation(radians(pose.deg.to_radians()))
                                    .with_scaling(size(pose.scale, pose.scale)),
                            )
                        },
                    ),
            ),
        );
    }
    container.into_any_element()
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
        let completion_progress = snapshot.animation_progress(now);
        let completion_dwell = snapshot.completion_dwell_active(now);
        let outer_green = gpui::rgb(BRAND_OUTER_GREEN);
        let inner_gold = gpui::rgb(BRAND_INNER_GOLD);
        let error_red = gpui::rgb(BRAND_ERROR_CINNABAR);
        let reduce = crate::motion::reduce_motion();
        let mode = resolve_ball_anim_mode(
            tone,
            completion_progress.is_some(),
            completion_dwell,
            self.hovered,
            self.press_start.is_some(),
            reduce,
        );
        let idle_dimmed = mode == BallAnimMode::Idle;
        let base_ball_size = if !reduce && self.press_start.is_some() {
            BALL_SIZE - 2.0
        } else {
            BALL_SIZE
        };

        let (ball_bg, inner_bevel, base_border) = ball_surface_colors(snapshot.theme);

        let make_ripple = |id: String, color: gpui::Rgba, duration_ms: u64, delay: f32| {
            div()
                .absolute()
                .rounded(px(R_FULL))
                .border_1()
                .border_color(color)
                .with_animation(
                    SharedString::from(id),
                    Animation::new(Duration::from_millis(duration_ms.max(1))),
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

        // 外环层：仅在异常 / 待审批 / 刚完成时按语义呈现；静息、悬停与运行中保持克制干净
        let mut ring_layers: Vec<AnyElement> = Vec::new();
        match mode {
            BallAnimMode::Completed => {
                let total_ms = snapshot.completion_total_ms().max(1);
                let impact_delay = (snapshot.completion_orbit_ms as f32
                    + 0.42 * COMPLETION_DROP_BOUNCE_MS as f32)
                    / total_ms as f32;
                ring_layers.push(
                    make_ripple(
                        format!("fb-ripple-outer-{}", snapshot.completion_epoch),
                        outer_green,
                        total_ms,
                        impact_delay,
                    )
                    .into_any_element(),
                );
            }
            BallAnimMode::Approval => {
                ring_layers.push(
                    div()
                        .absolute()
                        .rounded(px(R_FULL))
                        .border_1()
                        .border_color(inner_gold)
                        .with_animation(
                            "fb-approval-ripple",
                            Animation::new(Duration::from_millis(APPROVAL_CYCLE_MS)).repeat(),
                            move |el, t| {
                                let u = t.clamp(0.0, 1.0);
                                let eased = crate::motion::ease_out_cubic(u);
                                let sz = BALL_SIZE + 2.0 + 14.0 * eased;
                                let offset = (BALL_WINDOW_SIZE - sz) * 0.5;
                                el.w(px(sz))
                                    .h(px(sz))
                                    .left(px(offset))
                                    .top(px(offset))
                                    .opacity((1.0 - u) * 0.32)
                            },
                        )
                        .into_any_element(),
                );
            }
            BallAnimMode::Error => {
                ring_layers.push(
                    div()
                        .absolute()
                        .rounded(px(R_FULL))
                        .with_animation(
                            SharedString::from(format!("fb-error-halo-{}", snapshot.alert_epoch)),
                            Animation::new(Duration::from_millis(ERROR_CYCLE_MS)).repeat(),
                            move |el, t| {
                                let wave = (t.clamp(0.0, 1.0) * std::f32::consts::TAU)
                                    .sin()
                                    .mul_add(0.5, 0.5);
                                let sz = BALL_SIZE + 6.0 + 4.0 * wave;
                                let offset = (BALL_WINDOW_SIZE - sz) * 0.5;
                                el.w(px(sz))
                                    .h(px(sz))
                                    .left(px(offset))
                                    .top(px(offset))
                                    .bg(error_red.alpha(0.10 + 0.14 * wave))
                            },
                        )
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

        // 双月牙完全静止作为稳定怀抱/轨道，所有状态动效仅作用于固定配色的石块核心
        let outer_layer = svg()
            .path("brand/arcpi-ball-outer.svg")
            .size(px(MARK_SIZE))
            .text_color(outer_green);
        let inner_layer = svg()
            .path("brand/arcpi-ball-inner.svg")
            .size(px(MARK_SIZE))
            .text_color(inner_gold);

        let core_layer: Option<AnyElement> = match mode {
            BallAnimMode::Error => Some(render_animated_stone_core(
                format!("fb-core-err-{}", snapshot.alert_epoch),
                ERROR_CYCLE_MS,
                true,
                error_core_pose,
            )),
            BallAnimMode::Approval => Some(render_animated_stone_core(
                "fb-core-approval".to_owned(),
                APPROVAL_CYCLE_MS,
                true,
                approval_core_pose,
            )),
            BallAnimMode::Running | BallAnimMode::Completed => None,
            BallAnimMode::Hover => Some(render_static_stone_core(CorePose {
                dy: -1.5,
                ..CorePose::REST
            })),
            BallAnimMode::Idle
            | BallAnimMode::CompletedDwell
            | BallAnimMode::Pressed
            | BallAnimMode::Reduced => Some(render_static_stone_core(CorePose::REST)),
        };

        let orbiting_stone: Option<AnyElement> =
            matches!(mode, BallAnimMode::Running | BallAnimMode::Completed).then(|| {
                const LAYERS: [(&str, &str, u32); 4] = [
                    ("base", "brand/arcpi-ball-core-base.svg", CORE_BASE_COLOR),
                    ("light", "brand/arcpi-ball-core-light.svg", CORE_LIGHT_COLOR),
                    (
                        "shadow",
                        "brand/arcpi-ball-core-shadow.svg",
                        CORE_SHADOW_COLOR,
                    ),
                    (
                        "stroke",
                        "brand/arcpi-ball-core-stroke.svg",
                        CORE_STROKE_COLOR,
                    ),
                ];
                let center_offset = (BALL_WINDOW_SIZE - CORE_SIZE) * 0.5;
                let mut container = div()
                    .absolute()
                    .left(px(center_offset))
                    .top(px(center_offset))
                    .size(px(CORE_SIZE));
                let orbit_started = snapshot.orbit_started_at;
                let total_ms = snapshot.completion_total_ms().max(1);
                let start_theta = snapshot.completion_start_theta;
                let orbit_arc = snapshot.completion_orbit_arc;
                let orbit_ms = snapshot.completion_orbit_ms;
                let done_epoch = snapshot.completion_epoch;
                for (name, path, color) in LAYERS {
                    let animated_svg = if mode == BallAnimMode::Running {
                        svg()
                            .path(path)
                            .size(px(CORE_SIZE))
                            .text_color(gpui::rgb(color))
                            .with_animation(
                                SharedString::from(format!("fb-core-orbit-{name}")),
                                Animation::new(Duration::from_millis(RUNNING_CYCLE_MS))
                                    .repeat_synced(),
                                move |el, t| {
                                    let theta = match orbit_started {
                                        Some(started) => orbit_theta_at(started, Instant::now()),
                                        None => {
                                            -std::f32::consts::FRAC_PI_4
                                                + t.clamp(0.0, 1.0) * std::f32::consts::TAU
                                        }
                                    };
                                    let (dx, dy) = running_orbit_delta_for_theta(theta);
                                    el.with_transformation(Transformation::translate(point(
                                        px(dx),
                                        px(dy),
                                    )))
                                },
                            )
                    } else {
                        svg()
                            .path(path)
                            .size(px(CORE_SIZE))
                            .text_color(gpui::rgb(color))
                            .with_animation(
                                SharedString::from(format!("fb-core-done-{done_epoch}-{name}")),
                                Animation::new(Duration::from_millis(total_ms)),
                                move |el, t| {
                                    let (dx, dy) =
                                        completed_return_delta(t, start_theta, orbit_arc, orbit_ms);
                                    el.with_transformation(Transformation::translate(point(
                                        px(dx),
                                        px(dy),
                                    )))
                                },
                            )
                    };
                    container = container.child(div().absolute().inset_0().child(animated_svg));
                }
                container.into_any_element()
            });

        let layered_mark = div()
            .relative()
            .size(px(MARK_SIZE))
            .flex_shrink_0()
            .child(div().absolute().inset_0().child(outer_layer))
            .child(div().absolute().inset_0().child(inner_layer))
            .children(core_layer);

        let ball = div()
            .relative()
            .size(px(base_ball_size))
            .rounded(px(R_FULL))
            .bg(ball_bg)
            .border_1()
            .border_color(match mode {
                BallAnimMode::Error => error_red,
                BallAnimMode::Approval => inner_gold,
                BallAnimMode::Running => outer_green.alpha(0.55),
                BallAnimMode::Completed => outer_green,
                BallAnimMode::CompletedDwell | BallAnimMode::Hover => outer_green.alpha(0.75),
                BallAnimMode::Idle | BallAnimMode::Pressed | BallAnimMode::Reduced => match tone {
                    FloatingBallTone::Error => error_red,
                    FloatingBallTone::Approval => inner_gold,
                    FloatingBallTone::Running => outer_green.alpha(0.55),
                    FloatingBallTone::Normal => base_border,
                },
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
                } else if mode == BallAnimMode::Reduced {
                    Some(BadgeSpec::Dot(outer_green))
                } else {
                    None
                }
            }
            FloatingBallTone::Normal
                if should_show_completed_badge(tone, snapshot.completed_count, mode) =>
            {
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
            .children(orbiting_stone)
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
        // 单次青绿细环：推进时尺寸单调增大且结束时透明度归零
        assert!(completion_ripple_radius(0.1, 0.16).is_none());
        let (r1, o1) = completion_ripple_radius(0.2, 0.0).unwrap();
        let (r2, o2) = completion_ripple_radius(0.9, 0.0).unwrap();
        assert!(r2 > r1 && o1 > o2);
        assert_eq!(completion_ripple_radius(1.0, 0.0).unwrap().1, 0.0);

        // 异常态：前 350ms 左右震颤 ±2.5px / ±6°，后 1500ms 停顿归位
        let err_active = error_core_pose(0.05);
        assert!(err_active.dx.abs() <= 2.51);
        assert!(err_active.deg.abs() <= 6.01);
        assert_eq!(err_active.dy, 0.0);
        assert_eq!(err_active.scale, 1.0);
        assert_eq!(error_core_pose(0.5), CorePose::REST);
        assert_eq!(error_core_pose(1.0), CorePose::REST);

        // 待审批态：前 500ms 上浮轻叩两下（最高 -3px），后 2000ms 停顿归位
        let knock1 = approval_core_pose(0.05);
        assert!((-3.01..=0.01).contains(&knock1.dy));
        assert!((-5.01..=0.01).contains(&knock1.deg));
        let knock2 = approval_core_pose(0.15);
        assert!((-2.41..=0.01).contains(&knock2.dy));
        assert!((-4.01..=0.01).contains(&knock2.deg));
        assert_eq!(approval_core_pose(0.5), CorePose::REST);
        assert_eq!(approval_core_pose(1.0), CorePose::REST);

        // 运行中态：石块替代右上角绿点，绕球体外缘匀速圆周公转，不自转
        let center = BALL_WINDOW_SIZE * 0.5;
        let (ox0, oy0) = running_orbit_offset(0.0);
        let (ox_half, oy_half) = running_orbit_offset(0.5);
        let (ox1, oy1) = running_orbit_offset(1.0);
        let (cx0, cy0) = (ox0 + CORE_SIZE * 0.5, oy0 + CORE_SIZE * 0.5);
        let (cx_half, cy_half) = (ox_half + CORE_SIZE * 0.5, oy_half + CORE_SIZE * 0.5);
        assert!(cx0 > center && cy0 < center);
        assert!(cx_half < center && cy_half > center);
        assert!((cx0 + cx_half - 2.0 * center).abs() < 0.01);
        assert!((cy0 + cy_half - 2.0 * center).abs() < 0.01);
        assert!((ox1 - ox0).abs() < 0.01 && (oy1 - oy0).abs() < 0.01);
        assert!(((cx0 - center).hypot(cy0 - center) - RUNNING_ORBIT_RADIUS).abs() < 0.01);

        // 刚完成态：从当前公转角无缝收尾至正上方 -> 自由落体 -> 轻跃一次 -> 柔和阻尼归位（无放大）
        let start_theta = 0.7;
        let top_theta = drop_top_theta();
        let rem = (top_theta - start_theta).rem_euclid(std::f32::consts::TAU);
        let orbit_arc = if rem < 0.20 * std::f32::consts::TAU {
            rem + std::f32::consts::TAU
        } else {
            rem
        };
        let orbit_ms =
            ((orbit_arc / std::f32::consts::TAU) * RUNNING_CYCLE_MS as f32).round() as u64;
        let total_ms = (orbit_ms + COMPLETION_DROP_BOUNCE_MS) as f32;
        let orbit_frac = orbit_ms as f32 / total_ms;
        let (dx0, dy0) = completed_return_delta(0.0, start_theta, orbit_arc, orbit_ms);
        let (exp_x0, exp_y0) = running_orbit_delta_for_theta(start_theta);
        assert!((dx0 - exp_x0).abs() < 0.01 && (dy0 - exp_y0).abs() < 0.01);
        let (dx_top, dy_top) = completed_return_delta(orbit_frac, start_theta, orbit_arc, orbit_ms);
        assert!((dx_top - CORE_REST_CENTER_DX).abs() < 0.02);
        assert!((dy_top - drop_top_dy()).abs() < 0.02);
        let t_impact = (orbit_ms as f32 + 0.42 * COMPLETION_DROP_BOUNCE_MS as f32) / total_ms;
        let (dx_land, dy_land) = completed_return_delta(t_impact, start_theta, orbit_arc, orbit_ms);
        assert!((dx_land - CORE_REST_CENTER_DX).abs() < 0.01);
        assert!((dy_land - CORE_REST_CENTER_DY).abs() < 0.05);
        let t_hop = (orbit_ms as f32 + 0.61 * COMPLETION_DROP_BOUNCE_MS as f32) / total_ms;
        let (_, dy_hop) = completed_return_delta(t_hop, start_theta, orbit_arc, orbit_ms);
        assert!(dy_hop < CORE_REST_CENTER_DY - 4.0);
        let (dx_end, dy_end) = completed_return_delta(1.0, start_theta, orbit_arc, orbit_ms);
        assert!((dx_end - CORE_REST_CENTER_DX).abs() < 0.01);
        assert!((dy_end - CORE_REST_CENTER_DY).abs() < 0.01);

        // 从运行中切至完成会记录收尾公转时长并纳入总动画与驻留窗口
        let start = Instant::now();
        let mut state = FloatingBallState::new(ArkeTheme::Dark);
        assert!(!state.completion_dwell_active(start));
        state.set_running(1, Some("s1".to_owned()));
        state.on_completed(start);
        assert!(state.completion_orbit_ms > 0);
        let total = state.completion_total_ms();
        assert_eq!(total, state.completion_orbit_ms + COMPLETION_DROP_BOUNCE_MS);
        assert!(state.completion_dwell_active(start + Duration::from_millis(500)));
        assert!(state
            .animation_progress(start + Duration::from_millis(total + 50))
            .is_none());
        assert!(state.completion_dwell_active(start + Duration::from_millis(total + 50)));
        assert!(!state
            .completion_dwell_active(start + Duration::from_millis(total + COMPLETION_DWELL_MS)));

        // 模拟 runtime_poller 真实顺序：先 set_running(0) 清空运行态，再调用 on_completed
        let mut state2 = FloatingBallState::new(ArkeTheme::Dark);
        state2.set_running(1, Some("s2".to_owned()));
        state2.set_running(0, None);
        state2.on_completed(Instant::now());
        assert!(state2.completion_orbit_ms > 0);
        assert!(state2.completion_orbit_arc >= 0.20 * std::f32::consts::TAU);
    }

    #[test]
    fn resolve_ball_anim_mode_has_clear_single_priority() {
        assert_eq!(
            resolve_ball_anim_mode(FloatingBallTone::Running, true, true, true, true, true),
            BallAnimMode::Reduced
        );
        assert_eq!(
            resolve_ball_anim_mode(FloatingBallTone::Error, true, true, true, true, false),
            BallAnimMode::Error
        );
        assert_eq!(
            resolve_ball_anim_mode(FloatingBallTone::Approval, true, true, true, true, false),
            BallAnimMode::Approval
        );
        assert_eq!(
            resolve_ball_anim_mode(FloatingBallTone::Running, true, true, true, true, false),
            BallAnimMode::Running
        );
        assert_eq!(
            resolve_ball_anim_mode(FloatingBallTone::Normal, true, true, true, true, false),
            BallAnimMode::Pressed
        );
        assert_eq!(
            resolve_ball_anim_mode(FloatingBallTone::Error, false, false, false, false, false),
            BallAnimMode::Error
        );
        assert_eq!(
            resolve_ball_anim_mode(FloatingBallTone::Approval, true, true, false, false, false),
            BallAnimMode::Approval
        );
        assert_eq!(
            resolve_ball_anim_mode(FloatingBallTone::Running, true, true, false, false, false),
            BallAnimMode::Running
        );
        assert_eq!(
            resolve_ball_anim_mode(FloatingBallTone::Normal, true, true, true, false, false),
            BallAnimMode::Completed
        );
        assert_eq!(
            resolve_ball_anim_mode(FloatingBallTone::Normal, false, true, true, false, false),
            BallAnimMode::CompletedDwell
        );
        assert_eq!(
            resolve_ball_anim_mode(FloatingBallTone::Normal, false, false, true, false, false),
            BallAnimMode::Hover
        );
        assert_eq!(
            resolve_ball_anim_mode(FloatingBallTone::Normal, false, false, false, false, false),
            BallAnimMode::Idle
        );

        assert!(!should_show_completed_badge(
            FloatingBallTone::Normal,
            1,
            BallAnimMode::Completed
        ));
        assert!(should_show_completed_badge(
            FloatingBallTone::Normal,
            1,
            BallAnimMode::CompletedDwell
        ));
        assert!(should_show_completed_badge(
            FloatingBallTone::Normal,
            1,
            BallAnimMode::Idle
        ));
        assert!(should_show_completed_badge(
            FloatingBallTone::Normal,
            1,
            BallAnimMode::Hover
        ));
        assert!(!should_show_completed_badge(
            FloatingBallTone::Normal,
            0,
            BallAnimMode::Idle
        ));
        assert!(!should_show_completed_badge(
            FloatingBallTone::Running,
            1,
            BallAnimMode::Running
        ));
    }

    #[test]
    fn ball_geometry_stays_inside_elliptic_region() {
        const {
            assert!(MARK_SIZE < BALL_SIZE);
            assert!(CORE_SIZE < MARK_SIZE);
        }
        let radius = std::hint::black_box(BALL_WINDOW_SIZE * 0.5);
        assert!(BALL_SIZE * 0.5 < radius);
        // 审批波纹 (56+16)、错误光晕 (56+10)、完成细环 (56+22) 均严格在窗口内切圆内
        assert!((BALL_SIZE + 16.0) * 0.5 < radius);
        assert!((BALL_SIZE + 10.0) * 0.5 < radius);
        assert!((BALL_SIZE + COMPLETION_RIPPLE_SPREAD) * 0.5 < radius);

        // 单任务运行状态点外缘距圆心 < radius
        let dot_r = STATUS_DOT_SIZE * 0.5;
        let dot_cx = (BALL_WINDOW_SIZE - STATUS_DOT_OFFSET - dot_r) - radius;
        let dot_cy = (STATUS_DOT_OFFSET + dot_r) - radius;
        assert!((dot_cx.hypot(dot_cy) + dot_r) < radius);

        // 运行中公转石块整个包围盒在 360° 轨迹上严格落在窗口内切圆内
        for i in 0..32 {
            let (ox, oy) = running_orbit_offset(i as f32 / 32.0);
            for cx in [ox - radius, ox + CORE_SIZE - radius] {
                for cy in [oy - radius, oy + CORE_SIZE - radius] {
                    assert!(cx.hypot(cy) < radius, "orbit corner escaped clip at i={i}");
                }
            }
        }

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
