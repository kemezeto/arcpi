//! `shell.rs` 拆分模块：panels（由 ADR-012 记录）。

use super::*;

impl ArcPiShell {
    pub(crate) fn render_right_splitter(
        &self,
        width: f32,
        cur_panel_w: f32,
        palette: &FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let dragging = self.right_panel_drag.is_some();
        let line_hover = palette.line_strong();
        let pill = div()
            .w(px(2.0))
            .h(px(if dragging { 56.0 } else { 36.0 }))
            .rounded_full()
            .when(dragging, |el| el.bg(palette.signal()))
            .when(!dragging, |el| {
                el.group_hover("rp-splitter", move |s| s.bg(line_hover))
            });

        div()
            .id("right-panel-splitter")
            .group("rp-splitter")
            .w(px(width.max(0.0)))
            .h_full()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .cursor_col_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if ev.click_count >= 2 {
                        this.right_panel_drag = None;
                        this.fm.toggle_right_panel_expand();
                        cx.notify();
                        return;
                    }
                    this.right_panel_drag = Some((f32::from(ev.position.x), cur_panel_w));
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.right_panel_drag = None;
                    this.fm.right_panel.expanded = false;
                    this.fm.right_panel.custom_width = None;
                    cx.notify();
                }),
            )
            .child(pill)
    }
    pub(crate) fn render_sidebar_splitter(
        &self,
        absolute_edge: bool,
        cur_w: f32,
        palette: &FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let dragging = self.sidebar_drag.is_some();
        let line_hover = palette.line_strong();
        let pill = div()
            .w(px(2.0))
            .h(px(if dragging { 56.0 } else { 36.0 }))
            .rounded_full()
            .when(dragging, |el| el.bg(palette.signal()))
            .when(!dragging, |el| {
                el.group_hover("sb-splitter", move |s| s.bg(line_hover))
            });

        div()
            .id("sidebar-splitter")
            .group("sb-splitter")
            .when(absolute_edge, |el| el.absolute().top_0().right_0())
            .w(px(SIDEBAR_SPLITTER_W))
            .h_full()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .cursor_col_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    this.right_panel_drag = None;
                    this.sidebar_drag = Some((f32::from(ev.position.x), cur_w));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(pill)
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_status_bar(
        &self,
        visible_count: usize,
        hidden_count: usize,
        selected_label: Option<&str>,
        truncated: bool,
        search_active: bool,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut hidden_text = if search_active {
            format!("匹配 {visible_count} 项")
        } else {
            format!("{visible_count} 个项目")
        };
        if hidden_count > 0 && !self.fm.show_hidden {
            hidden_text.push_str(&format!(" · 另有 {hidden_count} 个隐藏项 (Ctrl+H 显示)"));
        }
        if truncated {
            hidden_text.push_str(" · 仅显示前 1000 项，可搜索缩小范围");
        }
        if let Some(selected) = selected_label {
            hidden_text.push_str(&format!(" · 已选：{selected}"));
        }

        div()
            .h(px(28.0))
            .w_full()
            .px(px(S_16))
            .border_t_1()
            .border_color(palette.line())
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .text_size(px(FS_12))
            .text_color(palette.text_subtle())
            .child(hidden_text)
            .when_some(self.fm.toast.clone(), |el, toast| {
                el.child(
                    div()
                        .px(px(S_8))
                        .py(px(S_2))
                        .rounded(px(R_8))
                        .bg(palette.overlay())
                        .shadow(palette.elev_float())
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .child(div().text_color(palette.text()).child(toast.message))
                        .when(toast.can_undo, |el| {
                            el.child(
                                button(
                                    "toast-undo-btn",
                                    "撤销",
                                    Some(LucideIcon::Undo2),
                                    ButtonVariant::Subtle,
                                    ButtonSize::Small,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.undo_last_persisted();
                                        cx.notify();
                                    },
                                )),
                            )
                        }),
                )
            })
    }
}
