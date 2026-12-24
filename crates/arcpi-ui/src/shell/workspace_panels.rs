//! `workspace.rs` 拆分模块：工作区辅助面板（操作中心）。

use super::*;

impl ArcPiShell {
    pub(crate) fn render_workspace_operations_panel(
        &self,
        palette: &FmPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let query = self.ops_filter.value.trim().to_lowercase();
        let filtered: Vec<&crate::fm_state::OperationLog> = self
            .fm
            .operations
            .iter()
            .filter(|op| {
                query.is_empty()
                    || op.label.to_lowercase().contains(&query)
                    || op.detail.to_lowercase().contains(&query)
            })
            .collect();
        let input_inner: AnyElement = if self.ops_filter.value.is_empty() {
            div()
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child(self.ops_filter.placeholder.clone())
                .into_any_element()
        } else {
            div()
                .text_size(px(FS_12))
                .text_color(palette.text())
                .truncate()
                .child(self.ops_filter.value.clone())
                .into_any_element()
        };
        let clear_enabled = !self.fm.operations.is_empty();
        let rows: Vec<AnyElement> = filtered
            .into_iter()
            .map(|op| {
                crate::components::card(palette)
                    .p(px(S_8))
                    .rounded(px(R_12))
                    .flex()
                    .flex_col()
                    .gap(px(S_4))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .text_size(px(FS_13))
                            .child(
                                div()
                                    .font_weight(FW_STRONG)
                                    .text_color(palette.text())
                                    .child(op.label.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(FS_12))
                                    .text_color(palette.text_subtle())
                                    .child(op.timestamp.clone()),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(FS_12))
                            .text_color(palette.text_muted())
                            .child(op.detail.clone()),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .w(px(280.0))
            .h_full()
            .rounded(px(R_8))
            .bg(palette.surface())
            .border_1()
            .border_color(palette.line())
            .p(px(S_16))
            .flex()
            .flex_col()
            .gap(px(S_8))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(FS_12))
                            .font_weight(FW_STRONG)
                            .text_color(palette.text_subtle())
                            .child("操作中心"),
                    )
                    .child(
                        button(
                            "ops-clear",
                            "清空",
                            None,
                            ButtonVariant::Quiet,
                            ButtonSize::Small,
                            palette,
                        )
                        .opacity(if clear_enabled { 1.0 } else { 0.4 })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.operations.clear();
                            cx.notify();
                        })),
                    ),
            )
            .child(
                div()
                    .id("ops-filter-input")
                    .role(gpui::Role::TextInput)
                    .aria_label("筛选操作记录")
                    .h(px(28.0))
                    .w_full()
                    .px(px(S_8))
                    .rounded(px(R_8))
                    .bg(palette.wash())
                    .border_1()
                    .border_color(if self.ops_filter_focused {
                        palette.signal_line()
                    } else {
                        palette.line()
                    })
                    .flex()
                    .items_center()
                    .cursor_text()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.ops_filter_focused = true;
                            this.fm.search_focused = false;
                            this.fm.path_input_focused = false;
                            cx.notify();
                        }),
                    )
                    .child(input_inner),
            )
            .child(
                div()
                    .id("workspace-ops-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(S_8))
                    .when(rows.is_empty(), |el| {
                        el.child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .child(if query.is_empty() {
                                    "暂无操作记录"
                                } else {
                                    "没有匹配的操作记录"
                                }),
                        )
                    })
                    .children(rows),
            )
            .into_any_element()
    }
}
