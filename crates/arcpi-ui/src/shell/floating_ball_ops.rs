//! 主窗口最小化后的悬浮球窗口生命周期、位置持久化、直达会话与伴随弹窗。

use std::time::{Duration, Instant};

use arcpi_contract::SessionId;
use gpui::{
    point, px, size, AnyWindowHandle, AppContext, Bounds, Context, Pixels, TitlebarOptions,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, WindowVisibility,
};

use crate::floating_ball::{
    compute_floating_ball_popup_origin, snap_floating_ball_origin, FloatingBallView,
    BALL_POPUP_WINDOW_TITLE, BALL_WINDOW_SIZE, BALL_WINDOW_TITLE, COMPLETION_DWELL_MS,
};
use crate::floating_ball_menu::{FloatingBallPopupKind, FloatingBallPopupView};

use super::ArcPiShell;

fn display_tuple(bounds: Bounds<Pixels>) -> (f32, f32, f32, f32) {
    (
        f32::from(bounds.origin.x),
        f32::from(bounds.origin.y),
        f32::from(bounds.size.width),
        f32::from(bounds.size.height),
    )
}

impl ArcPiShell {
    fn pending_approval_summary(&self) -> (u32, Option<String>, Option<String>) {
        let mut count = 0u32;
        let mut first_key: Option<String> = None;
        let mut first_title: Option<String> = None;
        for (key, thread) in &self.fm.chat_threads {
            if !thread.pending_approvals.is_empty() {
                count = count.saturating_add(1);
                if first_key.is_none() {
                    first_key = Some(key.clone());
                    first_title = Some(format!("待审批：{}", self.session_display_label(key)));
                }
            }
        }
        (count, first_key, first_title)
    }

    fn running_session_summary(&self) -> (u32, Option<String>) {
        let mut count = 0u32;
        let mut first_key: Option<String> = None;
        for (key, thread) in &self.fm.chat_threads {
            if thread.is_streaming {
                count = count.saturating_add(1);
                if first_key.is_none() {
                    first_key = Some(key.clone());
                }
            }
        }
        (count, first_key)
    }

    fn session_display_label(&self, session_key: &str) -> String {
        if let Some(tab) = self
            .fm
            .tabs
            .iter()
            .find(|t| t.chat_key() == session_key && t.agent.is_some())
        {
            return tab.display_title();
        }
        let sid = SessionId::from_raw(session_key);
        if let Some((_, title, _)) = self.fm.find_project_session_by_db_id(&sid) {
            return title;
        }
        session_key.to_owned()
    }

    fn refresh_floating_ball_window(&self, cx: &mut Context<Self>) {
        if let Some(handle) = self.floating_ball_window {
            let _ = handle.update(cx, |_view, window, cx| {
                window.refresh();
                cx.notify();
            });
        }
        if let Some((_, handle)) = self.floating_ball_popup {
            let _ = handle.update(cx, |_view, window, cx| {
                window.refresh();
                cx.notify();
            });
        }
    }

    fn find_display_for_point(
        &self,
        pos: (f32, f32),
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let px_x = px(pos.0);
        let px_y = px(pos.1);
        for display in cx.displays() {
            let b = display.visible_bounds();
            if px_x >= b.origin.x
                && px_x <= b.origin.x + b.size.width
                && px_y >= b.origin.y
                && px_y <= b.origin.y + b.size.height
            {
                return Some(b);
            }
        }
        None
    }

    fn save_floating_ball_position(&mut self, cx: &mut Context<Self>) {
        let Some(handle) = self.floating_ball_window else {
            return;
        };
        type CapturedBallPos = ((f32, f32), Option<Bounds<Pixels>>);
        let mut captured: Option<CapturedBallPos> = None;
        let _ = handle.update(cx, |_view, window, cx| {
            let origin = window.bounds().origin;
            let disp = window.display(cx).map(|d| d.visible_bounds());
            captured = Some(((f32::from(origin.x), f32::from(origin.y)), disp));
        });
        let Some((raw_origin, disp)) = captured else {
            return;
        };
        let display = disp
            .or_else(|| self.find_display_for_point(raw_origin, cx))
            .or_else(|| cx.displays().first().map(|d| d.visible_bounds()));
        let saved = match display {
            Some(bounds) => {
                snap_floating_ball_origin(raw_origin, BALL_WINDOW_SIZE, display_tuple(bounds))
            }
            None => raw_origin,
        };
        if self.fm.floating_ball_pos != Some(saved) {
            self.fm.floating_ball_pos = Some(saved);
            self.persist_ui_state_if_dirty();
        }
    }

    /// 主窗口 visibility 变化：最小化时打开悬浮球，恢复时关闭并清空完成角标。
    pub(crate) fn handle_main_window_visibility(
        &mut self,
        visibility: WindowVisibility,
        main_handle: AnyWindowHandle,
        display_bounds: Option<Bounds<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        self.floating_ball_main_window = Some(main_handle);
        match visibility {
            WindowVisibility::Hidden => {
                if !self.fm.settings.show_floating_ball
                    || self.floating_ball_dismissed_until_restore
                {
                    self.floating_ball_visible = false;
                    self.close_floating_ball_window(cx);
                    return;
                }
                let was_visible = self.floating_ball_visible;
                self.floating_ball_visible = true;
                if !was_visible {
                    self.floating_ball_generation = self.floating_ball_generation.wrapping_add(1);
                    let (pending, approval_key, approval_summary) = self.pending_approval_summary();
                    let (running, running_key) = self.running_session_summary();
                    let mut state = self.floating_ball_state.borrow_mut();
                    state.theme = self.theme;
                    state.reset_badge();
                    state.set_running(running, running_key);
                    state.set_approval_session(
                        pending,
                        approval_key,
                        approval_summary,
                        Instant::now(),
                    );
                }
                if self.floating_ball_window.is_some() || self.floating_ball_opening.is_some() {
                    self.refresh_floating_ball_window(cx);
                    return;
                }
                self.open_floating_ball_window(main_handle, display_bounds, cx);
            }
            WindowVisibility::Visible => {
                self.floating_ball_dismissed_until_restore = false;
                let active = self.floating_ball_visible
                    || self.floating_ball_window.is_some()
                    || self.floating_ball_opening.is_some()
                    || self.floating_ball_popup.is_some();
                if active {
                    self.floating_ball_visible = false;
                    self.floating_ball_generation = self.floating_ball_generation.wrapping_add(1);
                    self.floating_ball_opening = None;
                    self.close_floating_ball_window(cx);
                    self.floating_ball_state.borrow_mut().reset_badge();
                }
            }
        }
    }

    fn open_floating_ball_window(
        &mut self,
        main_handle: AnyWindowHandle,
        display_bounds: Option<Bounds<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        let generation = self.floating_ball_generation;
        self.floating_ball_opening = Some(generation);
        let ball_size = px(BALL_WINDOW_SIZE);
        let fallback_display = display_bounds.or_else(|| {
            cx.displays()
                .first()
                .map(|display| display.visible_bounds())
        });
        let origin = if let Some(saved) = self.fm.floating_ball_pos {
            match self.find_display_for_point(saved, cx).or(fallback_display) {
                Some(display) => {
                    let (x, y) =
                        snap_floating_ball_origin(saved, BALL_WINDOW_SIZE, display_tuple(display));
                    point(px(x), px(y))
                }
                None => point(px(24.0), px(24.0)),
            }
        } else {
            match fallback_display {
                Some(display) => {
                    let margin = px(24.0);
                    let min_x = display.origin.x;
                    let min_y = display.origin.y;
                    point(
                        (display.origin.x + display.size.width - ball_size - margin).max(min_x),
                        (display.origin.y + display.size.height - ball_size - margin).max(min_y),
                    )
                }
                None => point(px(24.0), px(24.0)),
            }
        };
        let bounds = Bounds::new(origin, size(ball_size, ball_size));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(BALL_WINDOW_TITLE.into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            window_background: WindowBackgroundAppearance::Transparent,
            kind: WindowKind::PopUp,
            focus: false,
            show: true,
            is_resizable: false,
            is_movable: true,
            is_minimizable: false,
            app_id: Some("arcpi-floating-ball".to_owned()),
            ..Default::default()
        };
        let state = self.floating_ball_state.clone();
        let shell = cx.weak_entity();
        let task = cx.open_window(options, move |_window, cx| {
            cx.new(|_cx| FloatingBallView::new(state, main_handle, shell))
        });
        cx.spawn(async move |this, cx| match task.await {
            Ok(handle) => {
                let _ = this.update(cx, |shell, cx| {
                    shell.on_floating_ball_opened(generation, handle, cx);
                });
            }
            Err(err) => {
                tracing::warn!(error = %err, "failed to open floating ball window");
                let _ = this.update(cx, |shell, _cx| {
                    if shell.floating_ball_opening == Some(generation) {
                        shell.floating_ball_opening = None;
                    }
                });
            }
        })
        .detach();
    }

    fn on_floating_ball_opened(
        &mut self,
        generation: u64,
        handle: gpui::WindowHandle<FloatingBallView>,
        cx: &mut Context<Self>,
    ) {
        if self.floating_ball_opening == Some(generation) {
            self.floating_ball_opening = None;
        }
        if generation == self.floating_ball_generation
            && self.floating_ball_visible
            && self.fm.settings.show_floating_ball
        {
            self.floating_ball_window = Some(handle);
            self.runtime.set_floating_ball_region(BALL_WINDOW_TITLE);
            let _ = handle.update(cx, |_view, window, cx| {
                window.refresh();
                cx.notify();
            });
        } else {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
    }

    pub(crate) fn close_floating_ball_window(&mut self, cx: &mut Context<Self>) {
        self.close_floating_ball_popup(cx);
        self.save_floating_ball_position(cx);
        self.floating_ball_opening = None;
        if let Some(handle) = self.floating_ball_window.take() {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
    }

    /// 打开悬浮球伴随弹窗（悬停摘要胶囊或右键快捷菜单）。
    pub(crate) fn open_floating_ball_popup(
        &mut self,
        kind: FloatingBallPopupKind,
        ball_bounds: Bounds<Pixels>,
        display_bounds: Option<Bounds<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        if !self.floating_ball_visible {
            return;
        }
        // 右键菜单已打开时不被悬停摘要覆盖；再次右键悬浮球则切换关闭。
        if self
            .floating_ball_popup
            .as_ref()
            .is_some_and(|(k, _)| *k == FloatingBallPopupKind::ContextMenu)
        {
            if kind == FloatingBallPopupKind::ContextMenu {
                self.close_floating_ball_popup(cx);
            }
            return;
        }
        self.close_floating_ball_popup(cx);
        let Some(main_handle) = self.floating_ball_main_window else {
            return;
        };
        let popup_size = kind.size();
        let display = display_bounds
            .or_else(|| cx.displays().first().map(|d| d.visible_bounds()))
            .map(display_tuple)
            .unwrap_or((0.0, 0.0, 1920.0, 1080.0));
        let (px_x, px_y) = compute_floating_ball_popup_origin(
            (
                f32::from(ball_bounds.origin.x),
                f32::from(ball_bounds.origin.y),
            ),
            BALL_WINDOW_SIZE,
            popup_size,
            display,
        );
        let bounds = Bounds::new(
            point(px(px_x), px(px_y)),
            size(px(popup_size.0), px(popup_size.1)),
        );
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(BALL_POPUP_WINDOW_TITLE.into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            window_background: WindowBackgroundAppearance::Transparent,
            kind: WindowKind::PopUp,
            focus: false,
            show: true,
            is_resizable: false,
            is_movable: false,
            is_minimizable: false,
            app_id: Some("arcpi-floating-ball-popup".to_owned()),
            ..Default::default()
        };
        let state = self.floating_ball_state.clone();
        let shell = cx.weak_entity();
        let generation = self.floating_ball_generation;
        let popup_epoch = self.floating_ball_popup_epoch;
        let task = cx.open_window(options, move |_window, cx| {
            cx.new(|_cx| FloatingBallPopupView::new(kind, state, main_handle, shell))
        });
        cx.spawn(async move |this, cx| match task.await {
            Ok(handle) => {
                let _ = this.update(cx, |shell, cx| {
                    if shell.floating_ball_visible
                        && shell.floating_ball_generation == generation
                        && shell.floating_ball_popup_epoch == popup_epoch
                    {
                        if let Some((_, old)) = shell.floating_ball_popup.take() {
                            let _ = old.update(cx, |_, window, _| window.remove_window());
                        }
                        shell.floating_ball_popup = Some((kind, handle));
                        shell.spawn_popup_watchdog(kind, popup_epoch, cx);
                    } else {
                        let _ = handle.update(cx, |_, window, _| window.remove_window());
                    }
                });
            }
            Err(err) => {
                tracing::warn!(error = %err, "failed to open floating ball popup");
            }
        })
        .detach();
    }

    pub(crate) fn close_floating_ball_popup(&mut self, cx: &mut Context<Self>) {
        self.floating_ball_popup_epoch = self.floating_ball_popup_epoch.wrapping_add(1);
        if let Some((_, handle)) = self.floating_ball_popup.take() {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
    }

    fn clear_floating_ball_hover(&self, cx: &mut Context<Self>) {
        if let Some(ball_handle) = self.floating_ball_window {
            let _ = ball_handle.update(cx, |view, _w, cx| {
                view.clear_hover();
                cx.notify();
            });
        }
    }

    /// 摘要弹窗自身收到移出事件后做一次快速命中复核，避免从摘要滑回悬浮球时闪烁。
    pub(crate) fn dismiss_hover_summary_if_outside(&mut self, cx: &mut Context<Self>) {
        match self
            .runtime
            .is_cursor_over_own_windows(&[BALL_WINDOW_TITLE, BALL_POPUP_WINDOW_TITLE], 10)
        {
            Some(true) => {}
            Some(false) | None => {
                self.close_floating_ball_popup_if_kind(FloatingBallPopupKind::HoverSummary, cx);
                self.clear_floating_ball_hover(cx);
            }
        }
    }

    /// 仅在悬浮球弹窗存活期间运行的轻量看门狗（每 150ms 核验一次全局指针位置，关闭即退出）。
    fn spawn_popup_watchdog(
        &self,
        kind: FloatingBallPopupKind,
        popup_epoch: u64,
        cx: &mut Context<Self>,
    ) {
        let (margin_px, miss_limit, fallback_ms) = match kind {
            FloatingBallPopupKind::HoverSummary => (10, 1u8, 3500u64),
            FloatingBallPopupKind::ContextMenu => (14, 3u8, 8000u64),
        };
        let started = Instant::now();
        let mut outside_streak = 0u8;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let mut keep_running = false;
            let updated = this.update(cx, |shell, cx| {
                let is_live = shell.floating_ball_visible
                    && shell.floating_ball_popup_epoch == popup_epoch
                    && shell
                        .floating_ball_popup
                        .as_ref()
                        .is_some_and(|(k, _)| *k == kind);
                if !is_live {
                    return;
                }
                match shell.runtime.is_cursor_over_own_windows(
                    &[BALL_WINDOW_TITLE, BALL_POPUP_WINDOW_TITLE],
                    margin_px,
                ) {
                    Some(false) => {
                        outside_streak = outside_streak.saturating_add(1);
                        if outside_streak >= miss_limit {
                            shell.close_floating_ball_popup(cx);
                            shell.clear_floating_ball_hover(cx);
                        } else {
                            keep_running = true;
                        }
                    }
                    Some(true) => {
                        outside_streak = 0;
                        keep_running = true;
                    }
                    None => {
                        if started.elapsed() >= Duration::from_millis(fallback_ms) {
                            shell.close_floating_ball_popup(cx);
                            shell.clear_floating_ball_hover(cx);
                        } else {
                            keep_running = true;
                        }
                    }
                }
            });
            if updated.is_err() || !keep_running {
                break;
            }
        })
        .detach();
    }

    pub(crate) fn close_floating_ball_popup_if_kind(
        &mut self,
        kind: FloatingBallPopupKind,
        cx: &mut Context<Self>,
    ) {
        if self
            .floating_ball_popup
            .as_ref()
            .is_some_and(|(k, _)| *k == kind)
        {
            self.close_floating_ball_popup(cx);
        }
    }

    /// 激活主窗口，并按需直达悬浮球当前目标会话（错误 > 审批 > 完成 > 运行中）。
    pub(crate) fn activate_from_floating_ball(
        &mut self,
        main_window: AnyWindowHandle,
        jump_to_target: bool,
        cx: &mut Context<Self>,
    ) {
        let target_key = jump_to_target
            .then(|| {
                self.floating_ball_state
                    .borrow()
                    .target_session_key()
                    .map(str::to_owned)
            })
            .flatten();
        self.close_floating_ball_popup(cx);
        if let Some(key) = target_key {
            if let Some(idx) = self
                .fm
                .tabs
                .iter()
                .position(|tab| tab.agent.is_some() && tab.chat_key() == key.as_str())
            {
                self.fm.select_tab(idx);
            } else {
                let sid = SessionId::from_raw(&key);
                if let Some((project_name, title, agent)) =
                    self.fm.find_project_session_by_db_id(&sid)
                {
                    self.open_persisted_session(&project_name, &title, &agent, &sid, cx);
                }
            }
        }
        let _ = cx.update_window(main_window, |_, window, _| {
            window.activate_window();
        });
        cx.notify();
    }

    /// 本次最小化期间临时隐藏悬浮球（下次恢复主窗口后自动重置）。
    pub(crate) fn dismiss_floating_ball_temporarily(&mut self, cx: &mut Context<Self>) {
        self.floating_ball_dismissed_until_restore = true;
        self.floating_ball_visible = false;
        self.floating_ball_generation = self.floating_ball_generation.wrapping_add(1);
        self.close_floating_ball_window(cx);
        cx.notify();
    }

    /// 永久关闭「最小化时显示桌面悬浮球」设置并持久化。
    pub(crate) fn disable_floating_ball_permanently(&mut self, cx: &mut Context<Self>) {
        self.fm.settings.show_floating_ball = false;
        self.floating_ball_visible = false;
        self.floating_ball_generation = self.floating_ball_generation.wrapping_add(1);
        self.close_floating_ball_window(cx);
        self.persist_ui_state_if_dirty();
        cx.notify();
    }

    /// 后台对话完成时播放悬浮球动画并累计完成角标。
    pub(crate) fn notify_floating_ball_completed(
        &mut self,
        session_key: &str,
        cx: &mut Context<Self>,
    ) {
        if !self.floating_ball_visible || !self.fm.settings.show_floating_ball {
            return;
        }
        let summary = format!("已完成：{}", self.session_display_label(session_key));
        let (epoch, total_ms) = {
            let mut state = self.floating_ball_state.borrow_mut();
            state.on_completed_session(Some(session_key.to_owned()), Some(summary), Instant::now());
            (state.completion_epoch, state.completion_total_ms())
        };
        self.refresh_floating_ball_window(cx);
        let land_after_ms = total_ms + 30;
        let dwell_after_ms = COMPLETION_DWELL_MS + 20;
        cx.spawn(async move |weak, cx| {
            // 第一阶段：石块落位平稳后刷新，进入驻留态并显示完成数字角标
            cx.background_executor()
                .timer(Duration::from_millis(land_after_ms))
                .await;
            let keep_waiting = weak
                .update(cx, |shell, cx| {
                    if shell.floating_ball_visible
                        && shell.floating_ball_state.borrow().completion_epoch == epoch
                    {
                        shell.refresh_floating_ball_window(cx);
                        true
                    } else {
                        false
                    }
                })
                .unwrap_or(false);
            if !keep_waiting {
                return;
            }
            // 第二阶段：驻留结束后刷新，平滑回落至静息态（保留完成数字角标）
            cx.background_executor()
                .timer(Duration::from_millis(dwell_after_ms))
                .await;
            let _ = weak.update(cx, |shell, cx| {
                if shell.floating_ball_visible
                    && shell.floating_ball_state.borrow().completion_epoch == epoch
                {
                    shell.refresh_floating_ball_window(cx);
                }
            });
        })
        .detach();
    }

    /// 拖动悬浮球：平台层按标题找到悬浮球窗口并进入系统移动循环。
    pub(crate) fn begin_floating_ball_drag(&mut self) {
        if self.floating_ball_visible {
            self.runtime.begin_floating_ball_drag(BALL_WINDOW_TITLE);
        }
    }

    /// 同步运行中、等待审批会话与主题到悬浮球状态（状态变化时才刷新窗口）。
    pub(crate) fn sync_floating_ball_status(&mut self, cx: &mut Context<Self>) {
        if !self.floating_ball_visible || !self.fm.settings.show_floating_ball {
            return;
        }
        let (pending, approval_key, approval_summary) = self.pending_approval_summary();
        let (running, running_key) = self.running_session_summary();
        let theme = self.theme;
        let changed = {
            let mut state = self.floating_ball_state.borrow_mut();
            let theme_changed = state.theme != theme;
            state.theme = theme;
            let running_changed = state.set_running(running, running_key);
            let approval_changed =
                state.set_approval_session(pending, approval_key, approval_summary, Instant::now());
            theme_changed || running_changed || approval_changed
        };
        if changed {
            self.refresh_floating_ball_window(cx);
        }
    }

    /// 标记某个会话异常，悬浮球显示危险色与 `!` 角标。
    pub(crate) fn mark_floating_ball_error(&mut self, session_key: &str, cx: &mut Context<Self>) {
        if !self.floating_ball_visible || !self.fm.settings.show_floating_ball {
            return;
        }
        let summary = format!("异常：{}", self.session_display_label(session_key));
        let changed = {
            let mut state = self.floating_ball_state.borrow_mut();
            let before_len = state.error_sessions.len();
            let before_key = state.error_session_key.clone();
            state.mark_error(session_key, Instant::now());
            state.recent_summary = Some(summary);
            before_len != state.error_sessions.len() || before_key != state.error_session_key
        };
        if changed {
            self.refresh_floating_ball_window(cx);
        }
    }

    /// 清除某个会话的错误状态（后续成功完成）。
    pub(crate) fn clear_floating_ball_error(&mut self, session_key: &str, cx: &mut Context<Self>) {
        if !self.floating_ball_visible {
            return;
        }
        let changed = {
            let mut state = self.floating_ball_state.borrow_mut();
            state.clear_error(session_key)
        };
        if changed {
            self.refresh_floating_ball_window(cx);
        }
    }
}
