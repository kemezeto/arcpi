//! 极简高速版 Git 侧栏（参考 Winc）：零克隆借用、预计算扁平索引缓存、`gpui::uniform_list` 虚拟滚动、
//! 后台单遍预解析 `GitDiffDoc`、单行上下文栏、悬停无重排操作与按需懒加载提交历史抽屉。

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

mod cards;
mod row;

use arcpi_core::{GitCommitFile, GitCommitSummary, GitWorktreeInfo};
use gpui::{div, prelude::*, px, uniform_list, AnyElement, Context, SharedString, Window};

use self::cards::{render_compose_card, render_history_drawer, render_undo_bar};
use self::row::render_flat_row;
use crate::components::{icon, icon_button, IconButtonSize};
use crate::fm_state::{FmOverlay, FmState};
pub use crate::git_diff_preview::{render_git_diff_preview, render_git_loading_skeleton};
use crate::git_panel_tree::{
    compute_sync_next_step, get_or_build_flat_cache, GitDiffDoc, GitFlatCache,
};
use crate::icons::LucideIcon;
use crate::right_panel::with_tooltip;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, UiFont as _, FS_11, FS_12, FS_13, FS_15, FW_STRONG, R_8, S_12, S_2, S_20, S_4, S_6,
    S_8,
};

/// 右侧 Git 面板外部只读视图快照（保持 `render_right_panel` 参数精简）。
pub struct GitPanelView<'a> {
    pub diff_view: Option<&'a GitDiffDoc>,
    pub diff_state: Option<&'a gpui::Entity<gpui_component::diff::DiffState>>,
    pub worktrees: &'a HashMap<String, Vec<GitWorktreeInfo>>,
    pub commit_files: &'a HashMap<String, Vec<GitCommitFile>>,
    pub flat_cache: &'a RefCell<Option<GitFlatCache>>,
    pub probing: bool,
}

/// 渲染极简高速版右侧 Git 侧边栏（零克隆 + 预计算扁平缓存 + `uniform_list` 虚拟滚动）。
pub fn render_git_panel(
    fm: &FmState,
    view: GitPanelView<'_>,
    window: &Window,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let active_tab = fm.right_panel.active_tab();
    let tree_mode = active_tab.is_some_and(|tab| tab.git_tree_mode);
    let history_collapsed = active_tab.is_none_or(|tab| tab.git_history_collapsed);
    let expanded_commit = active_tab.and_then(|tab| tab.git_expanded_commit.as_deref());
    let busy_label = active_tab.and_then(|tab| tab.git_busy_label.as_deref());
    let is_busy = busy_label.is_some();
    let amend = active_tab.is_some_and(|tab| tab.git_amend);
    let commit_focused = active_tab.is_some_and(|tab| tab.git_commit_focused);
    let commit_msg = active_tab
        .map(|tab| tab.git_commit_input.value.as_str())
        .unwrap_or("");
    let last_committed = active_tab.and_then(|tab| tab.git_last_committed.as_ref());

    let tab_key = fm.active_tab().chat_key();
    let thread = fm.chat_threads.get(tab_key);
    let fallback_repo = if thread.and_then(|t| t.git_repo_path.as_deref()).is_none() {
        fm.active_project_path()
    } else {
        None
    };
    let repo_path = thread
        .and_then(|t| t.git_repo_path.as_deref())
        .or(fallback_repo.as_deref());
    let probed = thread.is_some_and(|t| t.git_probed);
    let branch = thread.and_then(|t| t.git_branch.as_deref());
    let upstream = thread.and_then(|t| t.git_upstream.as_deref());
    let has_remote = thread.is_some_and(|t| t.git_has_remote);
    let ahead = thread.map(|t| t.git_ahead).unwrap_or(0);
    let behind = thread.map(|t| t.git_behind).unwrap_or(0);
    let git_revision = thread.map(|t| t.git_revision).unwrap_or(0);
    let changes = thread.map(|t| t.git_changes.as_slice()).unwrap_or(&[]);
    let recent_commits: &[GitCommitSummary] = if history_collapsed {
        &[]
    } else {
        thread
            .map(|t| t.git_recent_commits.as_slice())
            .unwrap_or(&[])
    };

    let Some(branch_name) = branch else {
        let is_loading = !probed || view.probing;
        let top_busy = busy_label.or(is_loading.then_some("检测中…"));
        return div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(render_compact_top_bar(
                None,
                probed && !view.probing,
                top_busy,
                false,
                None,
                tree_mode,
                is_busy || is_loading,
                palette,
                cx,
            ))
            .child(if is_loading {
                render_git_loading_skeleton(repo_path, palette)
            } else {
                render_no_repo_or_loading(repo_path, probed, is_busy, palette, cx)
            })
            .into_any_element();
    };

    let sync_step = compute_sync_next_step(has_remote, upstream, ahead, behind, changes.is_empty());
    let top_bar = render_compact_top_bar(
        Some(branch_name),
        probed,
        busy_label,
        has_remote,
        Some(&sync_step),
        tree_mode,
        is_busy,
        palette,
        cx,
    );

    let (flat_rows, staged_count, total_count) = if let Some(tab) = active_tab {
        get_or_build_flat_cache(
            view.flat_cache,
            tab_key,
            git_revision,
            tree_mode,
            changes,
            &tab.git_collapsed_groups,
            &tab.git_collapsed_dirs,
        )
    } else {
        (Rc::from([]), 0, 0)
    };

    let list_body: AnyElement = if total_count == 0 {
        div()
            .id("rp-git-empty-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .child(render_clean_empty_state(
                upstream, &sync_step, is_busy, palette, cx,
            ))
            .into_any_element()
    } else {
        let rows_for_ul = Rc::clone(&flat_rows);
        let row_count = rows_for_ul.len();
        let repo_for_ul = repo_path.map(SharedString::from);
        let active_diff_for_ul = view.diff_view.map(|d| d.file_path.clone());
        let pal = *palette;
        div()
            .id("rp-git-changes-wrap")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .px(px(S_6))
            .py(px(S_4))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !*hovered {
                    this.right_panel_glide.clear();
                    cx.notify();
                }
            }))
            .child(
                uniform_list(
                    "rp-git-changes-ul",
                    row_count,
                    cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                        let glide = this.right_panel_glide_frame.get();
                        let root = this.right_panel_root_probe.clone();
                        range
                            .map(|idx| {
                                let probe = this.right_panel_probe(&format!("rp-git-{idx}"));
                                render_flat_row(
                                    (repo_for_ul.as_ref(), active_diff_for_ul.as_deref()),
                                    &rows_for_ul[idx],
                                    idx,
                                    is_busy,
                                    (glide, probe, root.clone()),
                                    &pal,
                                    cx,
                                )
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .size_full(),
            )
            .into_any_element()
    };

    let undo_bar =
        last_committed.map(|(oid, subject)| render_undo_bar(oid, subject, is_busy, palette, cx));

    let compose_card = render_compose_card(
        active_tab,
        commit_msg,
        commit_focused,
        amend,
        staged_count,
        total_count,
        has_remote,
        is_busy,
        window,
        palette,
        cx,
    );

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(top_bar)
        .child(list_body)
        .when_some(view.diff_view, |el, doc| {
            el.child(
                div()
                    .flex_none()
                    .px(px(S_6))
                    .pb(px(S_4))
                    .child(render_git_diff_preview(
                        doc,
                        view.diff_state,
                        fm.settings.git_diff_expanded,
                        palette,
                        cx,
                    )),
            )
        })
        .child(render_history_drawer(
            repo_path,
            recent_commits,
            history_collapsed,
            expanded_commit,
            view.commit_files,
            palette,
            cx,
        ))
        .when_some(undo_bar, |el, bar| el.child(bar))
        .child(compose_card)
        .into_any_element()
}

/// 合并后的单行极简顶栏：左侧分支切换（点击时按需拉取分支列表），右侧同步按钮 + 树形切换 + 刷新。
#[allow(clippy::too_many_arguments)]
fn render_compact_top_bar(
    branch: Option<&str>,
    probed: bool,
    busy_label: Option<&str>,
    has_remote: bool,
    sync_step: Option<&crate::git_panel_tree::GitSyncNextStep>,
    tree_mode: bool,
    is_busy: bool,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let status_text = busy_label.or((!probed).then_some("刷新中…"));
    div()
        .w_full()
        .h(px(40.0))
        .px(px(10.0))
        .border_b_1()
        .border_color(palette.line())
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(S_6))
        .child(match branch {
            Some(name) => div()
                .id("rp-git-branch-pick")
                .flex_1()
                .min_w_0()
                .h(px(28.0))
                .px(px(S_8))
                .rounded(px(R_8))
                .bg(palette.wash())
                .border_1()
                .border_color(palette.line())
                .flex()
                .items_center()
                .gap(px(S_4))
                .cursor_pointer()
                .hover(|s| {
                    s.bg(palette.wash_strong())
                        .border_color(palette.line_strong())
                })
                .on_click(cx.listener(|this, ev: &gpui::ClickEvent, _, cx| {
                    cx.stop_propagation();
                    let pos = ev.position();
                    this.fm.menu_anchor = Some((f32::from(pos.x), f32::from(pos.y)));
                    this.fm.overlay = Some(FmOverlay::ChatGitMenu);
                    this.spawn_git_load_branches(cx);
                    cx.notify();
                }))
                .child(icon(LucideIcon::GitFork, 13.0, palette.fav_music))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .mono_font()
                        .text_size(px(FS_12))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .truncate()
                        .child(SharedString::from(name.to_owned())),
                )
                .child(icon(LucideIcon::ChevronDown, 12.0, palette.text_subtle()))
                .when_some(status_text, |el, text| {
                    el.child(
                        div()
                            .flex_none()
                            .text_size(px(FS_11))
                            .text_color(palette.text_subtle())
                            .child(SharedString::from(text.to_owned())),
                    )
                })
                .into_any_element(),
            None => div()
                .flex()
                .items_center()
                .gap(px(S_6))
                .px(px(S_4))
                .child(icon(LucideIcon::GitFork, 14.0, palette.fav_music))
                .child(
                    div()
                        .text_size(px(FS_13))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child("Git"),
                )
                .when_some(status_text, |el, text| {
                    el.child(
                        div()
                            .text_size(px(FS_11))
                            .text_color(palette.text_subtle())
                            .child(SharedString::from(text.to_owned())),
                    )
                })
                .into_any_element(),
        })
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S_2))
                .when_some(sync_step, |el, step| {
                    let action = step.action;
                    let accent_sync = has_remote && step.empty_button_label.is_some();
                    let tooltip_label: &'static str = if !has_remote {
                        "未配置远程仓库"
                    } else {
                        match action {
                            crate::git_panel_tree::GitSyncAction::Fetch => "获取远程更新",
                            crate::git_panel_tree::GitSyncAction::Pull => "拉取上游更新",
                            crate::git_panel_tree::GitSyncAction::Push => "推送到上游",
                            crate::git_panel_tree::GitSyncAction::Publish => "发布分支并设置上游",
                            crate::git_panel_tree::GitSyncAction::Sync => {
                                "与上游同步（先拉取再推送）"
                            }
                        }
                    };
                    el.child(with_tooltip(
                        div()
                            .id("rp-git-sync-btn")
                            .flex_none()
                            .h(px(26.0))
                            .px(px(S_8))
                            .rounded(px(R_8))
                            .bg(if accent_sync {
                                palette.signal_wash()
                            } else {
                                palette.wash()
                            })
                            .border_1()
                            .border_color(if accent_sync {
                                palette.signal_line()
                            } else {
                                palette.line()
                            })
                            .flex()
                            .items_center()
                            .text_size(px(FS_11))
                            .when(accent_sync, |b| b.font_weight(FW_STRONG))
                            .text_color(if !has_remote || is_busy {
                                palette.text_disabled()
                            } else if accent_sync {
                                palette.signal()
                            } else {
                                palette.text_muted()
                            })
                            .when(has_remote && !is_busy, |b| {
                                b.cursor_pointer()
                                    .hover(|s| s.bg(palette.wash_strong()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.spawn_git_sync_action(action, cx);
                                    }))
                            })
                            .child(step.compact_label.clone()),
                        tooltip_label,
                        palette,
                    ))
                })
                .when(branch.is_some(), |el| {
                    el.child(
                        with_tooltip(
                            icon_button(
                                "rp-git-tree-toggle",
                                if tree_mode {
                                    LucideIcon::LayoutList
                                } else {
                                    LucideIcon::List
                                },
                                IconButtonSize::Compact,
                                tree_mode,
                                true,
                                palette,
                            ),
                            if tree_mode {
                                "切换为平铺列表"
                            } else {
                                "切换为目录树"
                            },
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(tab) = this.fm.right_panel.active_tab_mut() {
                                tab.git_tree_mode = !tab.git_tree_mode;
                            }
                            cx.notify();
                        })),
                    )
                })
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
        )
        .into_any_element()
}

fn render_no_repo_or_loading(
    repo_path: Option<&str>,
    probed: bool,
    is_busy: bool,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let (title, desc) = if probed {
        (
            "当前目录不是 Git 仓库",
            "初始化后即可在此查看更改、暂存、提交与同步。",
        )
    } else {
        ("正在读取 Git 状态…", "仅执行一次轻量状态检测。")
    };
    let init_repo = repo_path.map(str::to_owned);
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
        .child(
            div()
                .size(px(44.0))
                .rounded_full()
                .bg(palette.wash())
                .border_1()
                .border_color(palette.line())
                .flex()
                .items_center()
                .justify_center()
                .child(icon(LucideIcon::GitFork, 20.0, palette.fav_music)),
        )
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
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child(desc),
        )
        .when(probed && init_repo.is_some() && !is_busy, |el| {
            let repo_init = init_repo.clone().unwrap_or_default();
            el.child(
                div()
                    .id("rp-git-init-btn")
                    .mt(px(S_4))
                    .h(px(30.0))
                    .px(px(S_12))
                    .rounded(px(R_8))
                    .bg(palette.signal())
                    .text_size(px(FS_12))
                    .font_weight(FW_STRONG)
                    .text_color(palette.on_accent)
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.9))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.spawn_git_init(repo_init.clone(), cx);
                    }))
                    .child("初始化仓库"),
            )
        })
        .into_any_element()
}

fn render_clean_empty_state(
    upstream: Option<&str>,
    step: &crate::git_panel_tree::GitSyncNextStep,
    is_busy: bool,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let action = step.action;
    div()
        .w_full()
        .py(px(S_20))
        .px(px(S_12))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(S_6))
        .child(
            div()
                .size(px(44.0))
                .rounded_full()
                .bg(palette.wash())
                .border_1()
                .border_color(palette.line())
                .flex()
                .items_center()
                .justify_center()
                .mb(px(S_2))
                .child(icon(LucideIcon::SquareCheck, 20.0, palette.success)),
        )
        .child(
            div()
                .text_size(px(FS_13))
                .font_weight(FW_STRONG)
                .text_color(palette.text())
                .child("暂无待提交的更改"),
        )
        .when_some(step.relation.clone(), |el, rel| {
            el.child(
                div()
                    .text_size(px(FS_12))
                    .text_color(palette.text_subtle())
                    .child(rel),
            )
        })
        .when_some(upstream.map(str::to_owned), |el, up| {
            el.child(
                div()
                    .mono_font()
                    .text_size(px(FS_11))
                    .text_color(palette.text_disabled())
                    .child(up),
            )
        })
        .when_some(step.empty_button_label, |el, label| {
            el.child(
                div()
                    .id("rp-git-empty-next")
                    .mt(px(S_4))
                    .h(px(30.0))
                    .px(px(14.0))
                    .rounded(px(R_8))
                    .bg(palette.signal())
                    .text_size(px(FS_12))
                    .font_weight(FW_STRONG)
                    .text_color(palette.on_accent)
                    .flex()
                    .items_center()
                    .when(!is_busy, |b| {
                        b.cursor_pointer()
                            .hover(|s| s.opacity(0.9))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.spawn_git_sync_action(action, cx);
                            }))
                    })
                    .child(label),
            )
        })
        .into_any_element()
}

pub(super) fn render_line_stat(add: usize, del: usize, palette: &FmPalette) -> AnyElement {
    if add == 0 && del == 0 {
        return div().into_any_element();
    }
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S_4))
        .mono_font()
        .text_size(px(FS_11))
        .when(add > 0, |el| {
            el.child(
                div()
                    .text_color(palette.diff_add_fg())
                    .child(format!("+{add}")),
            )
        })
        .when(del > 0, |el| {
            el.child(div().text_color(palette.danger).child(format!("−{del}")))
        })
        .into_any_element()
}

pub(super) fn render_count_pill(count: usize, palette: &FmPalette) -> AnyElement {
    div()
        .flex_none()
        .h(px(16.0))
        .px(px(5.0))
        .rounded(px(8.0))
        .bg(palette.wash_strong())
        .flex()
        .items_center()
        .text_size(px(FS_11))
        .text_color(palette.text_subtle())
        .child(count.to_string())
        .into_any_element()
}
