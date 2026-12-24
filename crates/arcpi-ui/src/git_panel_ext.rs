//! Git 面板增强组件：变更文件内联 Diff 预览与 Worktree 增删查列表（复用 `arcpi_core::git_service`）。

use std::collections::HashMap;
use std::path::PathBuf;

use arcpi_core::{GitChangeEntry, GitWorktreeInfo};
use gpui::{div, prelude::*, px, rgb, AnyElement, Context, MouseButton, SharedString, Window};

use crate::components::{blinking_caret, icon, icon_button, IconButtonSize};
use crate::fm_state::{FmOverlay, FmState, ToastNotice};
use crate::icons::LucideIcon;
use crate::input::render_field_text_content;
use crate::right_panel::with_tooltip;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, UiFont as _, FS_11, FS_12, FS_13, FS_15, FW_STRONG, R_4, R_8, S_12, S_16, S_2, S_20,
    S_4, S_6, S_8,
};

/// 右侧 Git 面板外部只读视图快照（保持 `render_right_panel` 参数精简）。
pub struct GitPanelView<'a> {
    pub diff_view: Option<&'a (String, String)>,
    pub worktrees: &'a HashMap<String, Vec<GitWorktreeInfo>>,
}

/// 渲染右侧拓展栏 Git 面板（分支与同步角标、可点击 Diff 预览的变更列表、Worktree 增删查）。
pub fn render_git_panel(
    fm: &FmState,
    view: GitPanelView<'_>,
    window: &Window,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let diff_view = view.diff_view;
    let wt_map = view.worktrees;
    let active_tab = fm.right_panel.active_tab();
    let git_search_focused = active_tab.is_some_and(|tab| tab.git_search_focused);
    let git_search_empty = active_tab.is_none_or(|tab| tab.git_search.value.is_empty());
    let git_query = active_tab
        .map(|tab| tab.git_search.value.trim().to_lowercase())
        .unwrap_or_default();
    let show_search_bar = git_search_focused || !git_search_empty;
    let worktrees_collapsed = active_tab.is_some_and(|tab| tab.worktrees_collapsed);
    let tab_key = fm.active_tab().chat_key().to_owned();
    let thread = fm.chat_threads.get(&tab_key);
    let repo_path = thread
        .and_then(|t| t.git_repo_path.clone())
        .or_else(|| fm.active_project_path());
    let worktrees = repo_path
        .as_deref()
        .and_then(|p| wt_map.get(p))
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let probed = thread.is_some_and(|t| t.git_probed);
    let branch = thread.and_then(|t| t.git_branch.clone());
    let ahead = thread.map(|t| t.git_ahead).unwrap_or(0);
    let behind = thread.map(|t| t.git_behind).unwrap_or(0);
    let changes: Vec<GitChangeEntry> = thread.map(|t| t.git_changes.clone()).unwrap_or_default();
    let header = div()
        .w_full()
        .px(px(S_12))
        .py(px(S_8))
        .border_b_1()
        .border_color(palette.line())
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(S_8))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S_8))
                .min_w_0()
                .child(icon(LucideIcon::GitFork, 15.0, palette.fav_music))
                .child(
                    div()
                        .mono_font()
                        .text_size(px(FS_13))
                        .text_color(palette.text())
                        .truncate()
                        .child(branch.clone().unwrap_or_else(|| "Git".to_owned())),
                )
                .when(!probed, |el| {
                    el.child(
                        div()
                            .flex_none()
                            .text_size(px(FS_11))
                            .text_color(palette.text_subtle())
                            .child("刷新中…"),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S_2))
                .child(
                    with_tooltip(
                        icon_button(
                            "rp-git-search-btn",
                            LucideIcon::Search,
                            IconButtonSize::Compact,
                            show_search_bar,
                            true,
                            palette,
                        ),
                        "搜索变更文件",
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.right_terminal_focused = false;
                        this.fm.chat_reply_focused = false;
                        this.fm.new_chat.focused = false;
                        this.fm.search_focused = false;
                        this.fm.overlay = None;
                        if let Some(tab) = this.fm.right_panel.active_tab_mut() {
                            tab.git_search_focused = true;
                            tab.git_search.select_all();
                        }
                        cx.notify();
                    })),
                )
                .child(
                    with_tooltip(
                        icon_button(
                            "rp-git-refresh",
                            LucideIcon::RefreshCw,
                            IconButtonSize::Compact,
                            false,
                            true,
                            palette,
                        ),
                        "刷新 Git 状态",
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.refresh_active_git_panel(cx);
                    })),
                ),
        );

    let sync_badges = div()
        .flex()
        .items_center()
        .gap(px(S_6))
        .child(
            div()
                .px(px(S_6))
                .py(px(2.0))
                .rounded(px(R_8))
                .bg(palette.wash())
                .text_size(px(FS_12))
                .text_color(palette.text_muted())
                .child(format!("↑{ahead}")),
        )
        .child(
            div()
                .px(px(S_6))
                .py(px(2.0))
                .rounded(px(R_8))
                .bg(palette.wash())
                .text_size(px(FS_12))
                .text_color(palette.text_muted())
                .child(format!("↓{behind}")),
        );

    let search_bar: AnyElement = if branch.is_some() && show_search_bar {
        if let Some(tab) = active_tab {
            tab.git_search.prepare_layout(13.0);
        }
        let search_layout_paint = active_tab.map(|tab| tab.git_search.layout_cell());
        let search_inner: AnyElement = active_tab
            .map(|tab| {
                if git_search_empty {
                    let mut row = div().flex().items_center().gap(px(1.0));
                    if git_search_focused {
                        row = row.child(blinking_caret(
                            "rp-git-search-empty-caret",
                            15.0,
                            palette.signal(),
                        ));
                    }
                    row.child(tab.git_search.placeholder.clone())
                        .into_any_element()
                } else {
                    render_field_text_content(
                        &tab.git_search,
                        palette,
                        git_search_focused,
                        "rp-git-search-caret",
                        15.0,
                        13.0,
                        window,
                    )
                    .into_any_element()
                }
            })
            .unwrap_or_else(|| div().into_any_element());
        div()
            .w_full()
            .px(px(S_8))
            .py(px(S_6))
            .border_b_1()
            .border_color(palette.line())
            .flex_none()
            .child(
                div()
                    .id("rp-git-search-box")
                    .role(gpui::Role::TextInput)
                    .aria_label("搜索 Git 变更文件")
                    .relative()
                    .h(px(30.0))
                    .w_full()
                    .px(px(S_8))
                    .rounded(px(R_8))
                    .bg(palette.wash())
                    .border_1()
                    .border_color(if git_search_focused {
                        palette.signal_line()
                    } else {
                        palette.line()
                    })
                    .flex()
                    .items_center()
                    .gap(px(S_6))
                    .text_size(px(FS_13))
                    .text_color(if git_search_empty {
                        palette.text_subtle()
                    } else {
                        palette.text()
                    })
                    .child(icon(LucideIcon::Search, 13.0, palette.text_subtle()))
                    .when_some(search_layout_paint, |el, layout_paint| {
                        el.child(
                            gpui::canvas(
                                move |bounds, _w, _cx| {
                                    let l = f32::from(bounds.origin.x) + 8.0;
                                    let t = f32::from(bounds.origin.y);
                                    let w = (f32::from(bounds.size.width) - 16.0).max(0.0);
                                    let h = f32::from(bounds.size.height);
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
                    .child(div().flex_1().min_w_0().child(search_inner))
                    .when(!git_search_empty, |el| {
                        el.child(
                            div()
                                .id("rp-git-search-clear")
                                .size(px(18.0))
                                .rounded(px(R_4))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.wash_strong()))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    if let Some(tab) = this.fm.right_panel.active_tab_mut() {
                                        tab.git_search.clear();
                                        tab.git_search_focused = true;
                                    }
                                    cx.notify();
                                }))
                                .child(icon(LucideIcon::X, 11.0, palette.text_subtle())),
                        )
                    })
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
                                tab.git_search_focused = true;
                                let byte = tab
                                    .git_search
                                    .byte_at_point(
                                        window,
                                        f32::from(ev.position.x),
                                        f32::from(ev.position.y),
                                    )
                                    .unwrap_or(tab.git_search.value.len());
                                if ev.click_count >= 3 {
                                    tab.git_search.select_all();
                                } else if ev.click_count == 2 {
                                    tab.git_search.select_word_at_byte(byte);
                                } else {
                                    tab.git_search.set_caret_byte(byte, ev.modifiers.shift);
                                }
                                tab.git_search.dragging = true;
                            }
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            if let Some(tab) = this.fm.right_panel.active_tab_mut() {
                                tab.git_search_focused = true;
                            }
                            this.fm.right_terminal_focused = false;
                            this.fm.overlay = None;
                            this.text_menu =
                                Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                            cx.notify();
                        }),
                    ),
            )
            .into_any_element()
    } else {
        div().into_any_element()
    };

    let body: AnyElement = if branch.is_none() {
        let (title, desc) = if probed {
            (
                "未检测到 Git 仓库",
                "当前项目不是 Git 仓库，或本机未安装 git CLI。",
            )
        } else {
            (
                "正在检测 Git 状态…",
                "首次打开时会异步读取当前分支与工作区变更。",
            )
        };
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .p(px(S_20))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(S_8))
            .child(icon(LucideIcon::GitFork, 24.0, palette.fav_music))
            .child(
                div()
                    .text_size(px(FS_15))
                    .font_weight(FW_STRONG)
                    .text_color(palette.text())
                    .child(title),
            )
            .child(
                div()
                    .max_w(px(240.0))
                    .text_size(px(FS_13))
                    .text_color(palette.text_subtle())
                    .child(desc),
            )
            .into_any_element()
    } else {
        let filtered: Vec<&GitChangeEntry> = changes
            .iter()
            .filter(|change| {
                git_query.is_empty() || change.path.to_lowercase().contains(&git_query)
            })
            .collect();
        let staged: Vec<&GitChangeEntry> = filtered.iter().copied().filter(|c| c.staged).collect();
        let unstaged: Vec<&GitChangeEntry> =
            filtered.iter().copied().filter(|c| !c.staged).collect();
        let mut rows: Vec<AnyElement> = Vec::new();
        if changes.is_empty() {
            rows.push(
                div()
                    .p(px(S_16))
                    .text_size(px(FS_13))
                    .text_color(palette.text_subtle())
                    .child("工作区干净，没有待处理的文件变更")
                    .into_any_element(),
            );
        } else if filtered.is_empty() {
            rows.push(
                div()
                    .p(px(S_12))
                    .text_size(px(FS_12))
                    .text_color(palette.text_subtle())
                    .child(format!("没有匹配“{}”的变更文件", git_query))
                    .into_any_element(),
            );
        } else {
            for (label, group) in [("未暂存", unstaged), ("已暂存", staged)] {
                if group.is_empty() {
                    continue;
                }
                rows.push(
                    div()
                        .w_full()
                        .px(px(S_8))
                        .pt(px(S_6))
                        .pb(px(S_2))
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(FS_11))
                        .text_color(palette.text_subtle())
                        .child(format!("{label} · {}", group.len()))
                        .into_any_element(),
                );
                for (idx, change) in group.into_iter().enumerate() {
                    rows.push(render_git_change_row(
                        repo_path.clone(),
                        change,
                        idx,
                        palette,
                        cx,
                    ));
                }
            }
        }
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(S_12))
                    .py(px(S_8))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child(format!("工作区变更 · {} 项", changes.len())),
                    )
                    .child(sync_badges),
            )
            .child(
                div()
                    .id("rp-git-changes-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .p(px(S_6))
                    .flex()
                    .flex_col()
                    .gap(px(S_2))
                    .children(rows)
                    .when_some(diff_view, |el, (fp, diff)| {
                        el.child(render_git_diff_preview(
                            fp,
                            diff,
                            fm.settings.git_diff_expanded,
                            palette,
                            cx,
                        ))
                    })
                    .child(render_worktree_section(
                        repo_path.as_deref(),
                        worktrees,
                        worktrees_collapsed,
                        palette,
                        cx,
                    )),
            )
            .child(
                div()
                    .flex_none()
                    .px(px(S_12))
                    .py(px(S_6))
                    .border_t_1()
                    .border_color(palette.line())
                    .text_size(px(FS_11))
                    .text_color(palette.text_subtle())
                    .child("只读状态视图 · 暂存/提交请在终端或外部 Git 工具中操作"),
            )
            .into_any_element()
    };

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(header)
        .child(search_bar)
        .child(body)
        .into_any_element()
}

/// Git 变更文件行：点击打开 Diff 预览，右键打开文件操作菜单。
fn render_git_change_row(
    repo_path: Option<String>,
    change: &GitChangeEntry,
    idx: usize,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let color = match change.status_label.as_str() {
        "删除" | "冲突" => palette.danger,
        "新增" => palette.diff_add_fg(),
        "未跟踪" => palette.text_subtle(),
        _ => palette.signal(),
    };
    let full_path = match repo_path.as_deref() {
        Some(repo) if !repo.is_empty() => std::path::Path::new(repo)
            .join(&change.path)
            .to_string_lossy()
            .into_owned(),
        _ => change.path.clone(),
    };
    let (rp_clk, path_clk, staged_clk) = (repo_path.clone(), change.path.clone(), change.staged);
    let menu_path = full_path.clone();
    let menu_name = change.path.clone();
    div()
        .id(SharedString::from(format!(
            "rp-git-change-{}-{idx}",
            change.staged
        )))
        .w_full()
        .px(px(S_12))
        .py(px(S_6))
        .flex()
        .items_center()
        .gap(px(S_8))
        .rounded(px(R_8))
        .cursor_pointer()
        .hover(|s| s.bg(palette.wash()))
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(ref repo) = rp_clk {
                this.open_git_file_diff(repo.clone(), path_clk.clone(), staged_clk, cx);
            }
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let pos = ev.position;
                this.fm.menu_anchor = Some((f32::from(pos.x), f32::from(pos.y)));
                this.fm.overlay = Some(FmOverlay::RightPanelFileMenu {
                    path: menu_path.clone(),
                    name: menu_name.clone(),
                    is_dir: false,
                });
                cx.notify();
            }),
        )
        .child(
            div()
                .w(px(58.0))
                .flex_none()
                .text_size(px(FS_12))
                .text_color(color)
                .child(change.status_label.clone()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .mono_font()
                .text_size(px(FS_12))
                .text_color(palette.text_muted())
                .truncate()
                .child(change.path.clone()),
        )
        .when(change.staged, |el| {
            el.child(
                div()
                    .flex_none()
                    .text_size(px(FS_11))
                    .text_color(palette.text_subtle())
                    .child("已暂存"),
            )
        })
        .into_any_element()
}

/// 渲染选中变更文件的内联 `git diff` 预览（增行绿底、删行红底、hunk 头蓝字，支持展开完整行数）。
pub fn render_git_diff_preview(
    file_path: &str,
    diff_text: &str,
    expanded: bool,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let total_lines = diff_text.lines().count();
    let additions = diff_text
        .lines()
        .filter(|line| line.starts_with('+') && !line.starts_with("+++"))
        .count();
    let deletions = diff_text
        .lines()
        .filter(|line| line.starts_with('-') && !line.starts_with("---"))
        .count();
    let truncated = !expanded && total_lines > 240;
    let limit = if expanded { total_lines } else { 240 };
    let lines: Vec<String> = diff_text.lines().take(limit).map(str::to_owned).collect();
    let empty = lines.is_empty();
    let dark = palette.is_dark;
    let add_bg = if dark { rgb(0x132b1c) } else { rgb(0xe7f6ec) };
    let del_bg = if dark { rgb(0x351a1c) } else { rgb(0xfceaea) };
    let add_fg = if dark { rgb(0x86efac) } else { rgb(0x166534) };
    let del_fg = if dark { rgb(0xfca5a5) } else { rgb(0x991b1b) };
    let hunk_fg = if dark { rgb(0x93c5fd) } else { rgb(0x1d4ed8) };

    div()
        .id("rp-git-diff-card")
        .w_full()
        .rounded(px(R_8))
        .bg(palette.card())
        .border_1()
        .border_color(palette.line())
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .px(px(S_8))
                .py(px(S_4))
                .rounded_t(px(R_8 - 1.0))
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
                        .child(file_path.to_owned()),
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
                                .text_color(palette.diff_add_fg())
                                .child(format!("+{additions}")),
                        )
                        .child(
                            div()
                                .text_color(palette.danger)
                                .child(format!("-{deletions}")),
                        ),
                )
                .when(total_lines > 240, |el| {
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
                                "收起至 240 行".to_owned()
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
                .max_h(px(260.0))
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
                .children(lines.into_iter().map(|line| {
                    let (bg, fg) = if line.starts_with('+') && !line.starts_with("+++") {
                        (add_bg, add_fg)
                    } else if line.starts_with('-') && !line.starts_with("---") {
                        (del_bg, del_fg)
                    } else if line.starts_with("@@") {
                        (gpui::rgba(0x00000000), hunk_fg)
                    } else {
                        (gpui::rgba(0x00000000), palette.text_muted())
                    };
                    div()
                        .w_full()
                        .px(px(S_6))
                        .bg(bg)
                        .mono_font()
                        .text_size(px(FS_12))
                        .line_height(px(18.0))
                        .text_color(fg)
                        .child(line)
                })),
        )
        .into_any_element()
}

/// 渲染 Worktree 列表与安全创建/移除操作（拒绝 `--force` 强删未提交改动）。
pub fn render_worktree_section(
    repo_path: Option<&str>,
    worktrees: &[GitWorktreeInfo],
    collapsed: bool,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let Some(repo_str) = repo_path else {
        return div().into_any_element();
    };
    let repo_for_create = repo_str.to_owned();
    let repo_for_rm = repo_str.to_owned();

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(S_4))
        .pt(px(S_8))
        .border_t_1()
        .border_color(palette.line())
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .id("rp-wt-toggle")
                        .flex()
                        .items_center()
                        .gap(px(S_4))
                        .cursor_pointer()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .hover(|s| s.text_color(palette.text_muted()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(tab) = this.fm.right_panel.active_tab_mut() {
                                tab.worktrees_collapsed = !tab.worktrees_collapsed;
                            }
                            cx.notify();
                        }))
                        .child(icon(
                            if collapsed {
                                LucideIcon::ChevronRight
                            } else {
                                LucideIcon::ChevronDown
                            },
                            12.0,
                            palette.text_subtle(),
                        ))
                        .child(format!("Worktree（{}）", worktrees.len())),
                )
                .child(
                    div()
                        .id("rp-wt-create")
                        .px(px(S_8))
                        .py(px(2.0))
                        .rounded(px(R_4))
                        .bg(palette.wash())
                        .text_size(px(FS_12))
                        .text_color(palette.text())
                        .cursor_pointer()
                        .hover(|s| s.bg(palette.wash_strong()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let repo_dir = PathBuf::from(&repo_for_create);
                            let repo_name = repo_dir
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| "repo".to_owned());
                            let stamp = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_secs())
                                .unwrap_or(0);
                            let branch = format!("wt/session-{stamp}");
                            let wt_dir = repo_dir
                                .parent()
                                .unwrap_or(&repo_dir)
                                .join(format!("{repo_name}-worktrees"))
                                .join(format!("session-{stamp}"));
                            match arcpi_core::create_worktree(&repo_dir, &branch, &wt_dir) {
                                Ok(()) => {
                                    let wt_path = wt_dir.to_string_lossy().into_owned();
                                    if let Some(pid) = this.fm.add_host_project(
                                        crate::fm_state::HostKind::ThisPc,
                                        wt_path,
                                    ) {
                                        this.fm.open_new_chat_tab(Some(pid));
                                        this.nav_open_spring.snap_to(0.0);
                                    }
                                    if let Ok(wts) = arcpi_core::list_worktrees(&repo_dir) {
                                        this.git_worktrees.insert(repo_for_create.clone(), wts);
                                    }
                                    this.fm.toast = Some(ToastNotice {
                                        message: format!("已创建 Worktree：{branch}"),
                                        can_undo: false,
                                    });
                                }
                                Err(err) => {
                                    this.fm.toast = Some(ToastNotice {
                                        message: format!("创建失败：{}", err.message),
                                        can_undo: false,
                                    });
                                }
                            }
                            cx.notify();
                        }))
                        .child("新建"),
                ),
        )
        .when(!collapsed, |el| {
            el.children(worktrees.iter().enumerate().map(|(idx, wt)| {
                let is_main = idx == 0;
                let wt_path_rm = wt.path.clone();
                let repo_rm = repo_for_rm.clone();
                let label = wt.branch.clone().unwrap_or_else(|| "(detached)".to_owned());
                div()
                    .id(SharedString::from(format!("rp-wt-row-{idx}")))
                    .w_full()
                    .px(px(S_8))
                    .py(px(S_4))
                    .rounded(px(R_8))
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
                            .flex_col()
                            .gap(px(S_2))
                            .child(
                                div()
                                    .mono_font()
                                    .text_size(px(FS_12))
                                    .text_color(palette.text())
                                    .truncate()
                                    .child(label),
                            )
                            .child(
                                div()
                                    .text_size(px(FS_12))
                                    .text_color(palette.text_subtle())
                                    .truncate()
                                    .child(wt.path.clone()),
                            ),
                    )
                    .when(!is_main, |el| {
                        el.child(
                            div()
                                .id(SharedString::from(format!("rp-wt-rm-{idx}")))
                                .px(px(S_6))
                                .py(px(2.0))
                                .rounded(px(R_4))
                                .text_size(px(FS_12))
                                .text_color(palette.danger)
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.wash_strong()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    match arcpi_core::remove_worktree(
                                        &PathBuf::from(&repo_rm),
                                        &PathBuf::from(&wt_path_rm),
                                    ) {
                                        Ok(()) => {
                                            if let Ok(wts) =
                                                arcpi_core::list_worktrees(&PathBuf::from(&repo_rm))
                                            {
                                                this.git_worktrees.insert(repo_rm.clone(), wts);
                                            }
                                            this.fm.toast = Some(ToastNotice {
                                                message: "已安全移除 Worktree".to_owned(),
                                                can_undo: false,
                                            });
                                        }
                                        Err(err) => {
                                            this.fm.toast = Some(ToastNotice {
                                                message: format!("无法移除：{}", err.message),
                                                can_undo: false,
                                            });
                                        }
                                    }
                                    cx.notify();
                                }))
                                .child("移除"),
                        )
                    })
            }))
        })
        .into_any_element()
}
