//! Git 文件 Diff 预览卡片渲染（自 `git_panel_ext.rs` 拆分，保持单文件 `< 2000` 行）。
//! 已接入 `gpui_component::diff::Diff`，支持行内/并排切换、虚拟滚动、词级高亮与复制/全选。

use gpui::{div, prelude::*, px, rgb, AnyElement, Context, Entity};
use gpui_component::diff::{
    Diff, DiffChangeIndicator, DiffHoverHighlight, DiffHunkSeparator, DiffMode, DiffState,
};

use crate::components::icon;
use crate::git_panel_tree::{DiffLineKind, GitDiffDoc};
use crate::icons::LucideIcon;
use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, UiFont as _, FS_11, FS_12, R_4, S_4, S_6, S_8};

/// 渲染 Git Diff 预览卡片：有已解析 `DiffState` 时使用 `gpui_component::diff::Diff`，
/// 否则回退到空态或后台单遍预解析后的 `GitDiffDoc` 纯文本渲染。
pub fn render_git_diff_preview(
    doc: &GitDiffDoc,
    diff_state: Option<&Entity<DiffState>>,
    expanded: bool,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let total_lines = doc.total_lines;
    let truncated = !expanded && total_lines > 120;
    let limit = if expanded { total_lines } else { 120 };
    let visible_lines = &doc.lines[..doc.lines.len().min(limit)];
    let empty = visible_lines.is_empty();
    let dark = palette.is_dark;
    let add_bg = if dark { rgb(0x132b1c) } else { rgb(0xe7f6ec) };
    let del_bg = if dark { rgb(0x351a1c) } else { rgb(0xfceaea) };
    let add_fg = if dark { rgb(0x86efac) } else { rgb(0x166534) };
    let del_fg = if dark { rgb(0xfca5a5) } else { rgb(0x991b1b) };
    let hunk_fg = if dark { rgb(0x93c5fd) } else { rgb(0x1d4ed8) };

    let current_mode = diff_state.map(|state| state.read(cx).mode());
    let has_rich_diff = diff_state.is_some();

    div()
        .id("rp-git-diff-card")
        .w_full()
        .rounded(px(10.0))
        .bg(palette.card())
        .border_1()
        .border_color(palette.line())
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .px(px(S_8))
                .py(px(6.0))
                .bg(palette.wash())
                .border_b_1()
                .border_color(palette.line())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_8))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .mono_font()
                        .text_size(px(FS_12))
                        .text_color(palette.text())
                        .truncate()
                        .child(doc.file_path.clone()),
                )
                .when(!doc.loading, |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(S_4))
                            .mono_font()
                            .text_size(px(FS_11))
                            .child(
                                div()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(R_4))
                                    .bg(palette.diff_add_fg().alpha(0.14))
                                    .text_color(palette.diff_add_fg())
                                    .child(format!("+{}", doc.additions)),
                            )
                            .child(
                                div()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(R_4))
                                    .bg(palette.danger.alpha(0.14))
                                    .text_color(palette.danger)
                                    .child(format!("-{}", doc.deletions)),
                            ),
                    )
                })
                .when_some(current_mode, |el, mode| {
                    let toggle_label = match mode {
                        DiffMode::Unified => "并排",
                        _ => "行内",
                    };
                    el.child(
                        div()
                            .id("rp-git-diff-mode")
                            .flex_none()
                            .px(px(S_6))
                            .py(px(2.0))
                            .rounded(px(R_4))
                            .text_size(px(FS_12))
                            .text_color(palette.text_muted())
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.wash_strong()).text_color(palette.text()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(state) = &this.git_diff_state {
                                    state.update(cx, |s, cx| {
                                        let next = match s.mode() {
                                            DiffMode::Unified => DiffMode::Split,
                                            _ => DiffMode::Unified,
                                        };
                                        s.set_mode(next, cx);
                                    });
                                    cx.notify();
                                }
                            }))
                            .child(toggle_label),
                    )
                })
                .when(has_rich_diff || total_lines > 120, |el| {
                    let label = if has_rich_diff {
                        if expanded {
                            "收起".to_owned()
                        } else {
                            "展开".to_owned()
                        }
                    } else if truncated {
                        format!("展开全部 {total_lines} 行")
                    } else {
                        "收起至 120 行".to_owned()
                    };
                    el.child(
                        div()
                            .id("rp-git-diff-expand")
                            .flex_none()
                            .px(px(S_6))
                            .py(px(2.0))
                            .rounded(px(R_4))
                            .text_size(px(FS_12))
                            .text_color(palette.text_muted())
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.wash_strong()).text_color(palette.text()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.settings.git_diff_expanded =
                                    !this.fm.settings.git_diff_expanded;
                                cx.notify();
                            }))
                            .child(label),
                    )
                })
                .child(
                    div()
                        .id("rp-git-diff-close")
                        .flex_none()
                        .p(px(2.0))
                        .rounded(px(R_4))
                        .cursor_pointer()
                        .hover(|s| s.bg(palette.wash_strong()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.git_diff_req_seq = this.git_diff_req_seq.wrapping_add(1);
                            this.set_git_diff_view(None, Vec::new(), cx);
                            cx.notify();
                        }))
                        .child(icon(LucideIcon::X, 12.0, palette.text_subtle())),
                ),
        )
        .child(if doc.loading {
            div()
                .id("rp-git-diff-loading")
                .w_full()
                .h(px(120.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child("正在读取文件差异…")
                .into_any_element()
        } else if let Some(state) = diff_state {
            div()
                .id("rp-git-diff-surface")
                .w_full()
                .h(px(if expanded { 440.0 } else { 240.0 }))
                .min_h_0()
                .overflow_hidden()
                .child(
                    Diff::new(state)
                        .header_visible(false)
                        .sticky_header(false)
                        .line_number(true)
                        .hover_highlight(DiffHoverHighlight::Both)
                        .hunk_separator(DiffHunkSeparator::Metadata)
                        .change_indicator(DiffChangeIndicator::Signs)
                        .change_background(true),
                )
                .into_any_element()
        } else {
            div()
                .id("rp-git-diff-scroll")
                .w_full()
                .max_h(px(220.0))
                .overflow_y_scroll()
                .overflow_x_scroll()
                .p(px(S_4))
                .flex()
                .flex_col()
                .when(empty, |el| {
                    el.child(
                        div()
                            .p(px(S_8))
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child("无文本差异（可能是未跟踪新文件或二进制文件）。"),
                    )
                })
                .children(visible_lines.iter().map(|(kind, line)| {
                    let (bg, fg) = match kind {
                        DiffLineKind::Added => (add_bg, add_fg),
                        DiffLineKind::Deleted => (del_bg, del_fg),
                        DiffLineKind::Hunk => (gpui::rgba(0x00000000), hunk_fg),
                        DiffLineKind::Context => (gpui::rgba(0x00000000), palette.text_muted()),
                    };
                    div()
                        .w_full()
                        .px(px(S_6))
                        .bg(bg)
                        .mono_font()
                        .text_size(px(FS_12))
                        .line_height(px(18.0))
                        .text_color(fg)
                        .child(line.clone())
                }))
                .into_any_element()
        })
        .into_any_element()
}
