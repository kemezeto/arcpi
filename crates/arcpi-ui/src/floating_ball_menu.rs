//! 桌面悬浮球伴随弹窗：悬停状态摘要胶囊与右键快捷菜单。

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    div, prelude::*, px, AnyWindowHandle, Context, MouseButton, Render, WeakEntity, Window,
};

use crate::components::icon;
use crate::floating_ball::{FloatingBallState, FloatingBallTone};
use crate::icons::LucideIcon;
use crate::theme::{FmPalette, FS_11, FS_12, FW_STRONG, R_12, R_8, R_FULL, S_12, S_4, S_6, S_8};

/// 悬浮球伴随弹窗类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FloatingBallPopupKind {
    HoverSummary,
    ContextMenu,
}

impl FloatingBallPopupKind {
    pub(crate) fn size(self) -> (f32, f32) {
        match self {
            Self::HoverSummary => (224.0, 58.0),
            Self::ContextMenu => (196.0, 148.0),
        }
    }
}

/// 悬浮球伴随弹窗视图。
pub(crate) struct FloatingBallPopupView {
    kind: FloatingBallPopupKind,
    state: Rc<RefCell<FloatingBallState>>,
    main_window: AnyWindowHandle,
    shell: WeakEntity<crate::shell::ArcPiShell>,
}

impl FloatingBallPopupView {
    pub(crate) fn new(
        kind: FloatingBallPopupKind,
        state: Rc<RefCell<FloatingBallState>>,
        main_window: AnyWindowHandle,
        shell: WeakEntity<crate::shell::ArcPiShell>,
    ) -> Self {
        Self {
            kind,
            state,
            main_window,
            shell,
        }
    }
}

impl Render for FloatingBallPopupView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snapshot = self.state.borrow().clone();
        let palette = FmPalette::for_arke_theme(snapshot.theme);
        let tone_color = match snapshot.tone() {
            FloatingBallTone::Error => palette.danger,
            FloatingBallTone::Approval => palette.warning,
            FloatingBallTone::Running => palette.signal(),
            FloatingBallTone::Normal => palette.success,
        };

        match self.kind {
            FloatingBallPopupKind::HoverSummary => {
                let summary_line = snapshot.status_summary_line();
                let detail = snapshot
                    .recent_summary
                    .clone()
                    .unwrap_or_else(|| "右键查看更多快捷操作".to_owned());
                let main_restore = self.main_window;
                div()
                    .id("fb-hover-summary")
                    .size_full()
                    .rounded(px(R_12))
                    .bg(palette.surface())
                    .border_1()
                    .border_color(palette.line_strong())
                    .shadow(palette.elev_float())
                    .px(px(S_12))
                    .py(px(S_8))
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(S_4))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            let _ = this.shell.update(cx, |shell, cx| {
                                shell.activate_from_floating_ball(main_restore, false, cx);
                            });
                        }),
                    )
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        if !*hovered {
                            let _ = this.shell.update(cx, |shell, cx| {
                                shell.dismiss_hover_summary_if_outside(cx);
                            });
                        }
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(S_6))
                            .child(div().size(px(7.0)).rounded(px(R_FULL)).bg(tone_color))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(FS_12))
                                    .font_weight(FW_STRONG)
                                    .text_color(palette.text())
                                    .child(summary_line),
                            ),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(FS_11))
                            .text_color(palette.text_muted())
                            .child(detail),
                    )
                    .into_any_element()
            }
            FloatingBallPopupKind::ContextMenu => {
                let has_target = snapshot.target_session_key().is_some();
                let main_restore = self.main_window;
                let main_jump = self.main_window;
                let row = |id: &'static str, label: &'static str, ic: LucideIcon, enabled: bool| {
                    div()
                        .id(id)
                        .w_full()
                        .h(px(32.0))
                        .px(px(S_8))
                        .rounded(px(R_8))
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .text_size(px(FS_12))
                        .text_color(if enabled {
                            palette.text()
                        } else {
                            palette.text_subtle()
                        })
                        .when(enabled, |el| {
                            el.cursor_pointer().hover(|s| s.bg(palette.wash()))
                        })
                        .child(icon(
                            ic,
                            13.0,
                            if enabled {
                                palette.text_muted()
                            } else {
                                palette.text_subtle()
                            },
                        ))
                        .child(label)
                };
                div()
                    .size_full()
                    .p(px(S_6))
                    .rounded(px(R_12))
                    .bg(palette.surface())
                    .border_1()
                    .border_color(palette.line_strong())
                    .shadow(palette.elev_float())
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(2.0))
                    .child(
                        row("fb-restore", "恢复主窗口", LucideIcon::Square, true).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                let _ = this.shell.update(cx, |shell, cx| {
                                    shell.activate_from_floating_ball(main_restore, false, cx);
                                });
                            }),
                        ),
                    )
                    .child(
                        row(
                            "fb-jump",
                            "跳转目标会话",
                            LucideIcon::MessageSquare,
                            has_target,
                        )
                        .when(has_target, |el| {
                            el.on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    let _ = this.shell.update(cx, |shell, cx| {
                                        shell.activate_from_floating_ball(main_jump, true, cx);
                                    });
                                }),
                            )
                        }),
                    )
                    .child(
                        row("fb-hide-once", "本次隐藏悬浮球", LucideIcon::Minus, true)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    let _ = this.shell.update(cx, |shell, cx| {
                                        shell.dismiss_floating_ball_temporarily(cx);
                                    });
                                }),
                            ),
                    )
                    .child(
                        row("fb-disable", "关闭悬浮球功能", LucideIcon::X, true).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                let _ = this.shell.update(cx, |shell, cx| {
                                    shell.disable_floating_ball_permanently(cx);
                                });
                            }),
                        ),
                    )
                    .into_any_element()
            }
        }
    }
}
