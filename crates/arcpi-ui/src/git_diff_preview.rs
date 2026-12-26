//! Git 文件 Diff 预览卡片渲染（自 `git_panel_ext.rs` 拆分，保持单文件 `< 2000` 行）。

use gpui::{div, prelude::*, px, rgb, AnyElement, Context};

use crate::components::icon;
use crate::git_panel_tree::{DiffLineKind, GitDiffDoc};
use crate::icons::LucideIcon;
use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, UiFont as _, FS_11, FS_12, R_4, S_4, S_6, S_8};

/// 渲染后台单遍预解析后的 `GitDiffDoc`（零 `.lines()` 重扫描与字符串拷贝）。
pub fn render_git_diff_preview(
    doc: &GitDiffDoc,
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
                .child(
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
                .when(total_lines > 120, |el| {
                    el.child(
                        div()
                            .id("rp-git-diff-expand")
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
                            .child(if truncated {
                                format!("展开全部 {total_lines} 行")
                            } else {
                                "收起至 120 行".to_owned()
                            }),
                    )
                })
                .child(
                    div()
                        .id("rp-git-diff-close")
                        .p(px(2.0))
                        .rounded(px(R_4))
                        .cursor_pointer()
                        .hover(|s| s.bg(palette.wash_strong()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.git_diff_view = None;
                            cx.notify();
                        }))
                        .child(icon(LucideIcon::X, 12.0, palette.text_subtle())),
                ),
        )
        .child(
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
                })),
        )
        .into_any_element()
}
