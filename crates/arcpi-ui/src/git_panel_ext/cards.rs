//! Git 侧栏底部卡片与历史抽屉：撤销栏、提交卡片与提交历史抽屉（从 `git_panel_ext.rs` 拆出）。

use std::collections::HashMap;

use arcpi_core::{GitCommitFile, GitCommitSummary};
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, SharedString, Window};

use crate::components::{blinking_caret, icon};
use crate::git_panel_tree::{commit_button_label, commit_message_hint};
use crate::icons::LucideIcon;
use crate::input::render_field_text_content;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, UiFont as _, FS_11, FS_12, FW_STRONG, R_12, R_4, R_8, S_12, S_4, S_6, S_8,
};

use super::{render_count_pill, render_line_stat};

pub(super) fn render_undo_bar(
    oid: &str,
    subject: &str,
    is_busy: bool,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    div()
        .flex_none()
        .mx(px(S_8))
        .mb(px(S_4))
        .px(px(S_8))
        .py(px(S_6))
        .rounded(px(R_8))
        .border_1()
        .border_color(palette.line())
        .bg(palette.wash())
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_8))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(S_6))
                .child(
                    div()
                        .flex_none()
                        .size(px(6.0))
                        .rounded_full()
                        .bg(palette.success),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(FS_11))
                        .text_color(palette.text_muted())
                        .truncate()
                        .child(format!("已提交 {oid}：{subject}")),
                ),
        )
        .child(
            div()
                .id("rp-git-undo-commit")
                .flex_none()
                .px(px(S_8))
                .py(px(2.0))
                .rounded(px(R_4))
                .bg(palette.card())
                .border_1()
                .border_color(palette.line())
                .text_size(px(FS_11))
                .text_color(if is_busy {
                    palette.text_disabled()
                } else {
                    palette.signal()
                })
                .when(!is_busy, |el| {
                    el.cursor_pointer()
                        .hover(|s| s.bg(palette.wash_strong()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.spawn_git_undo_last_commit(cx);
                        }))
                })
                .child("撤销"),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_compose_card(
    active_tab: Option<&crate::fm_files::RightPanelTab>,
    commit_msg: &str,
    commit_focused: bool,
    amend: bool,
    staged_count: usize,
    total_count: usize,
    has_remote: bool,
    is_busy: bool,
    window: &Window,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    if let Some(tab) = active_tab {
        tab.git_commit_input.prepare_layout(12.0);
    }
    let commit_empty = commit_msg.is_empty();
    let commit_layout_paint = active_tab.map(|tab| tab.git_commit_input.layout_cell());
    let input_inner: AnyElement = active_tab
        .map(|tab| {
            if commit_empty {
                let mut row = div().flex().items_center().gap(px(1.0));
                if commit_focused {
                    row = row.child(blinking_caret(
                        "rp-git-commit-empty-caret",
                        15.0,
                        palette.signal(),
                    ));
                }
                row.child(if amend {
                    SharedString::from("修改后的提交信息")
                } else {
                    tab.git_commit_input.placeholder.clone()
                })
                .into_any_element()
            } else {
                render_field_text_content(
                    &tab.git_commit_input,
                    palette,
                    commit_focused,
                    "rp-git-commit-caret",
                    15.0,
                    12.0,
                    window,
                )
                .into_any_element()
            }
        })
        .unwrap_or_else(|| div().into_any_element());

    let ready = !is_busy && !commit_msg.trim().is_empty() && (amend || total_count > 0);
    let btn_label = commit_button_label(staged_count, total_count, amend, is_busy);
    let hint = commit_message_hint(commit_msg);

    div()
        .flex_none()
        .w_full()
        .px(px(S_8))
        .pb(px(S_8))
        .pt(px(S_4))
        .child(
            div()
                .w_full()
                .rounded(px(R_12))
                .bg(palette.card())
                .border_1()
                .border_color(if commit_focused {
                    palette.signal_line()
                } else {
                    palette.line()
                })
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("rp-git-commit-input")
                        .role(gpui::Role::TextInput)
                        .aria_label("Git 提交信息")
                        .relative()
                        .w_full()
                        .min_h(px(62.0))
                        .max_h(px(124.0))
                        .overflow_y_scroll()
                        .px(px(S_12))
                        .py(px(S_8))
                        .text_size(px(FS_12))
                        .text_color(if commit_empty {
                            palette.text_subtle()
                        } else {
                            palette.text()
                        })
                        .cursor_text()
                        .when_some(commit_layout_paint, |el, layout_paint| {
                            el.child(
                                gpui::canvas(
                                    move |bounds, _w, _cx| {
                                        let l = f32::from(bounds.origin.x) + 8.0;
                                        let t = f32::from(bounds.origin.y) + 6.0;
                                        let w = (f32::from(bounds.size.width) - 16.0).max(0.0);
                                        let h = (f32::from(bounds.size.height) - 12.0).max(0.0);
                                        let mut info = layout_paint.get().unwrap_or_default();
                                        info.left = l;
                                        info.top = t;
                                        info.width = w;
                                        info.height = h;
                                        layout_paint.set(Some(info));
                                    },
                                    |_bounds, (), _w, _cx| {},
                                )
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full(),
                            )
                        })
                        .child(input_inner)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, ev: &gpui::MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.fm.right_terminal_focused = false;
                                this.fm.chat_reply_focused = false;
                                this.fm.new_chat.focused = false;
                                this.fm.search_focused = false;
                                this.fm.settings.search_focused = false;
                                this.fm.overlay = None;
                                this.text_menu = None;
                                if let Some(tab) = this.fm.right_panel.active_tab_mut() {
                                    tab.git_search_focused = false;
                                    tab.git_commit_focused = true;
                                    let byte = tab
                                        .git_commit_input
                                        .byte_at_point(
                                            window,
                                            f32::from(ev.position.x),
                                            f32::from(ev.position.y),
                                        )
                                        .unwrap_or(tab.git_commit_input.value.len());
                                    if ev.click_count >= 3 {
                                        tab.git_commit_input.select_all();
                                    } else if ev.click_count == 2 {
                                        tab.git_commit_input.select_word_at_byte(byte);
                                    } else {
                                        tab.git_commit_input
                                            .set_caret_byte(byte, ev.modifiers.shift);
                                    }
                                    tab.git_commit_input.dragging = true;
                                }
                                cx.notify();
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                if let Some(tab) = this.fm.right_panel.active_tab_mut() {
                                    tab.git_search_focused = false;
                                    tab.git_commit_focused = true;
                                }
                                this.fm.right_terminal_focused = false;
                                this.fm.overlay = None;
                                this.text_menu =
                                    Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                                cx.notify();
                            }),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .px(px(S_8))
                        .py(px(S_6))
                        .bg(palette.wash())
                        .border_t_1()
                        .border_color(palette.line())
                        .flex()
                        .flex_col()
                        .gap(px(S_6))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(S_6))
                                .child(
                                    div()
                                        .id("rp-git-amend-toggle")
                                        .flex()
                                        .items_center()
                                        .gap(px(S_6))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.spawn_git_toggle_amend(cx);
                                        }))
                                        .child(
                                            div()
                                                .size(px(14.0))
                                                .rounded(px(4.0))
                                                .border_1()
                                                .border_color(if amend {
                                                    palette.signal()
                                                } else {
                                                    palette.line_strong()
                                                })
                                                .bg(if amend {
                                                    palette.signal()
                                                } else {
                                                    palette.card()
                                                })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_size(px(10.0))
                                                .text_color(palette.on_accent)
                                                .when(amend, |el| el.child("✓")),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(FS_11))
                                                .text_color(palette.text_muted())
                                                .child("修改上次提交"),
                                        ),
                                )
                                .when_some(hint, |el, text| {
                                    el.child(
                                        div()
                                            .flex_none()
                                            .text_size(px(FS_11))
                                            .text_color(palette.warning)
                                            .child(text),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .gap(px(S_6))
                                .child(
                                    div()
                                        .id("rp-git-commit-btn")
                                        .flex_1()
                                        .h(px(32.0))
                                        .rounded(px(R_8))
                                        .bg(if ready {
                                            palette.signal()
                                        } else {
                                            palette.wash_strong()
                                        })
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(FS_12))
                                        .font_weight(FW_STRONG)
                                        .text_color(if ready {
                                            palette.on_accent
                                        } else {
                                            palette.text_disabled()
                                        })
                                        .when(ready, |el| {
                                            el.cursor_pointer().hover(|s| s.opacity(0.9)).on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.spawn_git_commit(false, cx);
                                                }),
                                            )
                                        })
                                        .child(btn_label),
                                )
                                .when(has_remote, |el| {
                                    el.child(
                                        div()
                                            .id("rp-git-commit-push-btn")
                                            .flex_none()
                                            .h(px(32.0))
                                            .px(px(S_8))
                                            .rounded(px(R_8))
                                            .bg(palette.card())
                                            .border_1()
                                            .border_color(palette.line())
                                            .flex()
                                            .items_center()
                                            .text_size(px(FS_12))
                                            .text_color(if ready {
                                                palette.text()
                                            } else {
                                                palette.text_disabled()
                                            })
                                            .when(ready, |b| {
                                                b.cursor_pointer()
                                                    .hover(|s| s.bg(palette.wash_strong()))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.spawn_git_commit(true, cx);
                                                    }))
                                            })
                                            .child("提交并推送"),
                                    )
                                }),
                        ),
                ),
        )
        .into_any_element()
}

/// 默认折叠、点击展开时才按需懒加载的「提交历史」抽屉。
pub(super) fn render_history_drawer(
    repo_path: Option<&str>,
    commits: &[GitCommitSummary],
    collapsed: bool,
    expanded_oid: Option<&str>,
    commit_files_cache: &HashMap<String, Vec<GitCommitFile>>,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    div()
        .flex_none()
        .w_full()
        .flex()
        .flex_col()
        .px(px(S_6))
        .py(px(S_4))
        .border_t_1()
        .border_color(palette.line())
        .child(
            div()
                .id("rp-git-history-toggle")
                .w_full()
                .h(px(26.0))
                .px(px(S_6))
                .rounded(px(R_8))
                .flex()
                .items_center()
                .justify_between()
                .cursor_pointer()
                .hover(|s| s.bg(palette.wash()))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.spawn_git_toggle_history_drawer(cx);
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_4))
                        .child(icon(
                            if collapsed {
                                LucideIcon::ChevronRight
                            } else {
                                LucideIcon::ChevronDown
                            },
                            12.0,
                            palette.text_subtle(),
                        ))
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_muted())
                                .child("提交历史"),
                        ),
                )
                .when(!commits.is_empty(), |el| {
                    el.child(render_count_pill(commits.len(), palette))
                }),
        )
        .when(!collapsed && commits.is_empty(), |el| {
            el.child(
                div()
                    .pl(px(22.0))
                    .py(px(S_4))
                    .text_size(px(FS_11))
                    .text_color(palette.text_subtle())
                    .child("正在读取提交历史…"),
            )
        })
        .when(!collapsed && !commits.is_empty(), |el| {
            el.child(
                div()
                    .id("rp-git-history-scroll")
                    .w_full()
                    .max_h(px(200.0))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .children(commits.iter().enumerate().map(|(idx, commit)| {
                        let is_expanded = expanded_oid == Some(commit.oid.as_str());
                        let oid_clk = commit.oid.clone();
                        let repo_clk = repo_path.map(str::to_owned);
                        let files_opt = is_expanded
                            .then(|| commit_files_cache.get(&commit.oid))
                            .flatten();
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(
                                div()
                                    .id(SharedString::from(format!("rp-git-commit-row-{idx}")))
                                    .w_full()
                                    .h(px(28.0))
                                    .pl(px(12.0))
                                    .pr(px(S_6))
                                    .rounded(px(R_8))
                                    .bg(if is_expanded {
                                        palette.wash()
                                    } else {
                                        palette.clear().into()
                                    })
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(S_6))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(palette.wash()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(ref repo) = repo_clk {
                                            this.spawn_git_toggle_commit_expand(
                                                repo.clone(),
                                                oid_clk.clone(),
                                                cx,
                                            );
                                        }
                                    }))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .items_center()
                                            .gap(px(S_6))
                                            .child(
                                                div()
                                                    .flex_none()
                                                    .size(px(6.0))
                                                    .rounded_full()
                                                    .when(commit.unpushed, |d| {
                                                        d.bg(palette.signal())
                                                    })
                                                    .when(!commit.unpushed, |d| {
                                                        d.border_1()
                                                            .border_color(palette.text_disabled())
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .flex_none()
                                                    .mono_font()
                                                    .text_size(px(FS_11))
                                                    .text_color(if commit.unpushed {
                                                        palette.signal()
                                                    } else {
                                                        palette.text_disabled()
                                                    })
                                                    .child(SharedString::from(commit.oid.clone())),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_size(px(FS_12))
                                                    .text_color(palette.text())
                                                    .truncate()
                                                    .child(SharedString::from(
                                                        commit.subject.clone(),
                                                    )),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .flex()
                                            .items_center()
                                            .gap(px(S_4))
                                            .when(commit.unpushed, |d| {
                                                d.child(
                                                    div()
                                                        .text_size(px(FS_11))
                                                        .text_color(palette.signal())
                                                        .child("↑"),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .text_size(px(FS_11))
                                                    .text_color(palette.text_disabled())
                                                    .child(SharedString::from(
                                                        commit.relative_time.clone(),
                                                    )),
                                            ),
                                    ),
                            )
                            .when(is_expanded, |col| match files_opt {
                                None => col.child(
                                    div()
                                        .pl(px(28.0))
                                        .py(px(S_4))
                                        .text_size(px(FS_11))
                                        .text_color(palette.text_subtle())
                                        .child("读取文件中…"),
                                ),
                                Some(files) => {
                                    col.children(files.iter().enumerate().map(|(fi, file)| {
                                        let repo_diff = repo_path.map(str::to_owned);
                                        let oid_diff = commit.oid.clone();
                                        let path_diff = file.path.clone();
                                        div()
                                            .id(SharedString::from(format!("rp-git-cf-{idx}-{fi}")))
                                            .w_full()
                                            .h(px(24.0))
                                            .pl(px(28.0))
                                            .pr(px(S_6))
                                            .rounded(px(R_4))
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(S_6))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(palette.wash()))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(ref repo) = repo_diff {
                                                    this.open_git_commit_file_diff(
                                                        repo.clone(),
                                                        oid_diff.clone(),
                                                        path_diff.clone(),
                                                        cx,
                                                    );
                                                }
                                            }))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .mono_font()
                                                    .text_size(px(FS_11))
                                                    .text_color(palette.text_muted())
                                                    .truncate()
                                                    .child(SharedString::from(file.path.clone())),
                                            )
                                            .child(render_line_stat(
                                                file.additions.unwrap_or(0),
                                                file.deletions.unwrap_or(0),
                                                palette,
                                            ))
                                    }))
                                }
                            })
                    })),
            )
        })
        .into_any_element()
}
