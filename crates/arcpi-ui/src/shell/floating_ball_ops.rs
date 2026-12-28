//! 主窗口最小化后的悬浮球窗口生命周期与后台完成通知。

use std::time::Instant;

use gpui::{
    point, px, size, AnyWindowHandle, AppContext, Bounds, Context, Pixels, TitlebarOptions,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, WindowVisibility,
};

use crate::floating_ball::{FloatingBallView, BALL_WINDOW_SIZE, BALL_WINDOW_TITLE};

use super::ArcPiShell;

impl ArcPiShell {
    fn pending_approval_thread_count(&self) -> u32 {
        self.fm
            .chat_threads
            .values()
            .filter(|thread| !thread.pending_approvals.is_empty())
            .count()
            .min(u32::MAX as usize) as u32
    }

    fn refresh_floating_ball_window(&self, cx: &mut Context<Self>) {
        if let Some(handle) = self.floating_ball_window {
            let _ = handle.update(cx, |_view, window, cx| {
                window.refresh();
                cx.notify();
            });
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
        match visibility {
            WindowVisibility::Hidden => {
                if !self.fm.settings.show_floating_ball {
                    self.floating_ball_visible = false;
                    self.close_floating_ball_window(cx);
                    return;
                }
                let was_visible = self.floating_ball_visible;
                self.floating_ball_visible = true;
                if !was_visible {
                    self.floating_ball_generation = self.floating_ball_generation.wrapping_add(1);
                    let pending = self.pending_approval_thread_count();
                    let mut state = self.floating_ball_state.borrow_mut();
                    state.theme = self.theme;
                    state.reset_badge();
                    state.pending_approvals = pending;
                }
                if self.floating_ball_window.is_some() || self.floating_ball_opening.is_some() {
                    self.refresh_floating_ball_window(cx);
                    return;
                }
                self.open_floating_ball_window(main_handle, display_bounds, cx);
            }
            WindowVisibility::Visible => {
                let active = self.floating_ball_visible
                    || self.floating_ball_window.is_some()
                    || self.floating_ball_opening.is_some();
                if active {
                    self.floating_ball_visible = false;
                    self.floating_ball_generation = self.floating_ball_generation.wrapping_add(1);
                    self.floating_ball_opening = None;
                    self.floating_ball_state.borrow_mut().reset_badge();
                    self.close_floating_ball_window(cx);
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
        let display_bounds = display_bounds.or_else(|| {
            cx.displays()
                .first()
                .map(|display| display.visible_bounds())
        });
        let bounds = match display_bounds {
            Some(display) => {
                let margin = px(24.0);
                let min_x = display.origin.x;
                let min_y = display.origin.y;
                let origin = point(
                    (display.origin.x + display.size.width - ball_size - margin).max(min_x),
                    (display.origin.y + display.size.height - ball_size - margin).max(min_y),
                );
                Bounds::new(origin, size(ball_size, ball_size))
            }
            None => Bounds::new(point(px(24.0), px(24.0)), size(ball_size, ball_size)),
        };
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
            is_movable: false,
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
        self.floating_ball_opening = None;
        if let Some(handle) = self.floating_ball_window.take() {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
    }

    /// 后台对话完成时播放悬浮球动画并累计完成角标。
    pub(crate) fn notify_floating_ball_completed(&mut self, cx: &mut Context<Self>) {
        if !self.floating_ball_visible || !self.fm.settings.show_floating_ball {
            return;
        }
        self.floating_ball_state
            .borrow_mut()
            .on_completed(Instant::now());
        self.refresh_floating_ball_window(cx);
    }

    /// 拖动悬浮球：平台层按标题找到悬浮球窗口并进入系统移动循环。
    pub(crate) fn begin_floating_ball_drag(&mut self) {
        if self.floating_ball_visible {
            self.runtime.begin_floating_ball_drag(BALL_WINDOW_TITLE);
        }
    }

    /// 同步等待审批的会话数量到悬浮球状态（审批新增时触发提醒）。
    pub(crate) fn sync_floating_ball_status(&mut self, cx: &mut Context<Self>) {
        if !self.floating_ball_visible || !self.fm.settings.show_floating_ball {
            return;
        }
        let pending = self.pending_approval_thread_count();
        let changed = {
            let mut state = self.floating_ball_state.borrow_mut();
            let before = state.pending_approvals;
            state.set_pending_approvals(pending, Instant::now());
            before != pending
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
        let changed = {
            let mut state = self.floating_ball_state.borrow_mut();
            let before = state.error_sessions.len();
            state.mark_error(session_key, Instant::now());
            before != state.error_sessions.len()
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
