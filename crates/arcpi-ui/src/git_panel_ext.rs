//! 极简高速版 Git 侧栏（参考 Winc）：单行上下文栏、四组平铺/目录树变更列表、增删行数统计、
//! 暂存/取消暂存/确认回滚、内联 Diff、底部提交卡（Amend/撤销/Ctrl+Enter）与按需懒加载提交历史抽屉。

use std::collections::HashMap;

use arcpi_core::{GitChangeEntry, GitCommitFile, GitCommitSummary, GitWorktreeInfo};
use gpui::{div, prelude::*, px, rgb, AnyElement, Context, MouseButton, SharedString, Window};

use crate::components::{blinking_caret, icon, icon_button, IconButtonSize};
use crate::fm_state::{FmOverlay, FmState, GitConfirmKind};
use crate::git_panel_tree::{
    build_group_rows, commit_button_label, commit_message_hint, compute_sync_next_step,
    group_line_totals, GitGroupKind, GitTreeRow,
};
use crate::icons::LucideIcon;
use crate::input::render_field_text_content;
use crate::right_panel::with_tooltip;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, UiFont as _, FS_11, FS_12, FS_13, FS_15, FW_STRONG, R_4, R_8, S_12, S_2, S_20, S_4,
    S_6, S_8,
};

/// 右侧 Git 面板外部只读视图快照（保持 `render_right_panel` 参数精简）。
pub struct GitPanelView<'a> {
    pub diff_view: Option<&'a (String, String)>,
    pub worktrees: &'a HashMap<String, Vec<GitWorktreeInfo>>,
    pub commit_files: &'a HashMap<String, Vec<GitCommitFile>>,
}

/// 渲染极简高速版右侧 Git 侧边栏（默认仅跑 1~2 次 git 命令；分支列表与提交历史按需懒加载）。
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
    let expanded_commit = active_tab.and_then(|tab| tab.git_expanded_commit.clone());
    let collapsed_groups = active_tab
        .map(|tab| tab.git_collapsed_groups.clone())
        .unwrap_or_default();
    let collapsed_dirs = active_tab
        .map(|tab| tab.git_collapsed_dirs.clone())
        .unwrap_or_default();
    let busy_label = active_tab.and_then(|tab| tab.git_busy_label.clone());
    let is_busy = busy_label.is_some();
    let amend = active_tab.is_some_and(|tab| tab.git_amend);
    let commit_focused = active_tab.is_some_and(|tab| tab.git_commit_focused);
    let commit_msg = active_tab
        .map(|tab| tab.git_commit_input.value.clone())
        .unwrap_or_default();
    let last_committed = active_tab.and_then(|tab| tab.git_last_committed.clone());

    let tab_key = fm.active_tab().chat_key().to_owned();
    let thread = fm.chat_threads.get(&tab_key);
    let repo_path = thread
        .and_then(|t| t.git_repo_path.clone())
        .or_else(|| fm.active_project_path());
    let probed = thread.is_some_and(|t| t.git_probed);
    let branch = thread.and_then(|t| t.git_branch.clone());
    let upstream = thread.and_then(|t| t.git_upstream.clone());
    let has_remote = thread.is_some_and(|t| t.git_has_remote);
    let ahead = thread.map(|t| t.git_ahead).unwrap_or(0);
    let behind = thread.map(|t| t.git_behind).unwrap_or(0);
    let changes: Vec<GitChangeEntry> = thread.map(|t| t.git_changes.clone()).unwrap_or_default();
    let recent_commits: Vec<GitCommitSummary> = thread
        .map(|t| t.git_recent_commits.clone())
        .unwrap_or_default();

    let Some(branch_name) = branch else {
        return div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(render_compact_top_bar(
                None,
                probed,
                busy_label.as_deref(),
                false,
                None,
                tree_mode,
                is_busy,
                palette,
                cx,
            ))
            .child(render_no_repo_or_loading(
                repo_path.as_deref(),
                probed,
                is_busy,
                palette,
                cx,
            ))
            .into_any_element();
    };

    let sync_step = compute_sync_next_step(
        has_remote,
        upstream.as_deref(),
        ahead,
        behind,
        changes.is_empty(),
    );
    let top_bar = render_compact_top_bar(
        Some(&branch_name),
        probed,
        busy_label.as_deref(),
        has_remote,
        Some(&sync_step),
        tree_mode,
        is_busy,
        palette,
        cx,
    );

    let staged_count = changes.iter().filter(|c| c.staged).count();
    let total_count = changes.len();
    let mut group_map: [Vec<usize>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for (idx, change) in changes.iter().enumerate() {
        let slot = match GitGroupKind::classify(change) {
            GitGroupKind::Conflicts => 0,
            GitGroupKind::Staged => 1,
            GitGroupKind::Changes => 2,
            GitGroupKind::Untracked => 3,
        };
        group_map[slot].push(idx);
    }

    let mut list_elements: Vec<AnyElement> = Vec::new();
    if changes.is_empty() {
        list_elements.push(render_clean_empty_state(
            upstream.as_deref(),
            &sync_step,
            is_busy,
            palette,
            cx,
        ));
    } else {
        for (slot, group_kind) in GitGroupKind::ALL.into_iter().enumerate() {
            let indices = &group_map[slot];
            if indices.is_empty() {
                continue;
            }
            let gkey = group_kind.key().to_owned();
            let is_open = !collapsed_groups.contains(&gkey);
            list_elements.push(render_change_group(
                repo_path.as_deref(),
                group_kind,
                &changes,
                indices,
                is_open,
                tree_mode,
                &collapsed_dirs,
                is_busy,
                palette,
                cx,
            ));
        }
    }

    let undo_bar = last_committed
        .as_ref()
        .map(|(oid, subject)| render_undo_bar(oid, subject, is_busy, palette, cx));

    let compose_card = render_compose_card(
        active_tab,
        &commit_msg,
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
        .child(
            div()
                .id("rp-git-changes-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .px(px(S_6))
                .py(px(S_4))
                .flex()
                .flex_col()
                .gap(px(S_2))
                .children(list_elements)
                .when_some(view.diff_view, |el, (fp, diff)| {
                    el.child(div().pt(px(S_6)).child(render_git_diff_preview(
                        fp,
                        diff,
                        fm.settings.git_diff_expanded,
                        palette,
                        cx,
                    )))
                })
                .child(render_history_drawer(
                    repo_path.as_deref(),
                    &recent_commits,
                    history_collapsed,
                    expanded_commit.as_deref(),
                    view.commit_files,
                    palette,
                    cx,
                )),
        )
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
        .px(px(S_8))
        .py(px(S_6))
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
                .h(px(26.0))
                .px(px(S_6))
                .rounded(px(R_8))
                .flex()
                .items_center()
                .gap(px(S_4))
                .cursor_pointer()
                .hover(|s| s.bg(palette.wash()))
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
                        .child(name.to_owned()),
                )
                .child(icon(LucideIcon::ChevronDown, 12.0, palette.text_subtle()))
                .when_some(status_text, |el, text| {
                    el.child(
                        div()
                            .flex_none()
                            .text_size(px(FS_11))
                            .text_color(palette.text_subtle())
                            .child(text.to_owned()),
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
                            .child(text.to_owned()),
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
                            .h(px(24.0))
                            .px(px(S_8))
                            .rounded(px(R_8))
                            .bg(if accent_sync {
                                palette.signal_wash()
                            } else {
                                palette.wash()
                            })
                            .flex()
                            .items_center()
                            .text_size(px(FS_11))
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
        .child(icon(LucideIcon::SquareCheck, 20.0, palette.success))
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
                    .h(px(28.0))
                    .px(px(S_12))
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

fn render_line_stat(add: usize, del: usize, palette: &FmPalette) -> AnyElement {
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

fn render_count_pill(count: usize, palette: &FmPalette) -> AnyElement {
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

#[allow(clippy::too_many_arguments)]
fn render_change_group(
    repo_path: Option<&str>,
    group: GitGroupKind,
    changes: &[GitChangeEntry],
    indices: &[usize],
    is_open: bool,
    tree_mode: bool,
    collapsed_dirs: &std::collections::HashSet<String>,
    is_busy: bool,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let gkey = group.key();
    let (add_total, del_total) = group_line_totals(changes, indices);
    let grp_id: SharedString = format!("rp-git-grp-{gkey}").into();
    let paths: Vec<String> = indices.iter().map(|&i| changes[i].path.clone()).collect();
    let discard_files: Vec<(String, bool)> = indices
        .iter()
        .map(|&i| (changes[i].path.clone(), changes[i].untracked))
        .collect();
    let repo_owned = repo_path.map(str::to_owned);
    let show_group_actions = group != GitGroupKind::Conflicts && !is_busy && repo_owned.is_some();

    let header = div()
        .id(SharedString::from(format!("rp-git-group-hd-{gkey}")))
        .group(grp_id.clone())
        .w_full()
        .h(px(26.0))
        .px(px(S_6))
        .rounded(px(R_8))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_6))
        .cursor_pointer()
        .hover(|s| s.bg(palette.wash()))
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(tab) = this.fm.right_panel.active_tab_mut() {
                if !tab.git_collapsed_groups.remove(gkey) {
                    tab.git_collapsed_groups.insert(gkey.to_owned());
                }
            }
            cx.notify();
        }))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S_4))
                .min_w_0()
                .child(icon(
                    if is_open {
                        LucideIcon::ChevronDown
                    } else {
                        LucideIcon::ChevronRight
                    },
                    12.0,
                    palette.text_subtle(),
                ))
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_muted())
                        .truncate()
                        .child(group.title()),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S_6))
                .child(
                    div()
                        .group_hover(grp_id.clone(), |s| s.hidden())
                        .child(render_line_stat(add_total, del_total, palette)),
                )
                .when(show_group_actions, |el| {
                    let repo_stage = repo_owned.clone().unwrap_or_default();
                    let repo_discard = repo_owned.clone().unwrap_or_default();
                    let paths_act = paths.clone();
                    let disc_act = discard_files.clone();
                    el.child(
                        div()
                            .hidden()
                            .group_hover(grp_id.clone(), |s| s.flex())
                            .items_center()
                            .gap(px(S_2))
                            .when(group != GitGroupKind::Staged, |row| {
                                let count = disc_act.len();
                                row.child(
                                    div()
                                        .id(SharedString::from(format!("rp-git-gdisc-{gkey}")))
                                        .size(px(20.0))
                                        .rounded(px(R_4))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_muted())
                                        .hover(|s| {
                                            s.bg(palette.wash_strong()).text_color(palette.danger)
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.fm.overlay = Some(FmOverlay::ConfirmGitAction {
                                                repo_path: repo_discard.clone(),
                                                title: format!("回滚 {count} 个文件的更改？"),
                                                detail: "已跟踪文件将恢复到上次提交，未跟踪文件将被删除。"
                                                    .to_owned(),
                                                confirm_label: "回滚".to_owned(),
                                                action: GitConfirmKind::DiscardGroup {
                                                    files: disc_act.clone(),
                                                },
                                            });
                                            cx.notify();
                                        }))
                                        .child("↺"),
                                )
                            })
                            .child(
                                div()
                                    .id(SharedString::from(format!("rp-git-gstage-{gkey}")))
                                    .size(px(20.0))
                                    .rounded(px(R_4))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .hover(|s| s.bg(palette.wash_strong()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        if group == GitGroupKind::Staged {
                                            this.spawn_git_unstage_paths(
                                                repo_stage.clone(),
                                                paths_act.clone(),
                                                cx,
                                            );
                                        } else {
                                            this.spawn_git_stage_paths(
                                                repo_stage.clone(),
                                                paths_act.clone(),
                                                cx,
                                            );
                                        }
                                    }))
                                    .child(icon(
                                        if group == GitGroupKind::Staged {
                                            LucideIcon::Minus
                                        } else {
                                            LucideIcon::Plus
                                        },
                                        12.0,
                                        palette.text_muted(),
                                    )),
                            ),
                    )
                })
                .child(render_count_pill(indices.len(), palette)),
        );

    let rows: Vec<AnyElement> = if is_open {
        build_group_rows(changes, indices, tree_mode, collapsed_dirs, gkey)
            .into_iter()
            .enumerate()
            .map(|(row_idx, row)| match row {
                GitTreeRow::Dir {
                    key,
                    label,
                    depth,
                    expanded,
                    file_indices,
                } => {
                    let dir_paths: Vec<String> = file_indices
                        .iter()
                        .map(|&i| changes[i].path.clone())
                        .collect();
                    let dir_id: SharedString = format!("rp-git-dir-{gkey}-{row_idx}").into();
                    let repo_dir = repo_owned.clone();
                    div()
                        .id(SharedString::from(format!("rp-git-drow-{gkey}-{row_idx}")))
                        .group(dir_id.clone())
                        .w_full()
                        .h(px(26.0))
                        .pl(px(14.0 + depth as f32 * 12.0))
                        .pr(px(S_6))
                        .rounded(px(R_8))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_6))
                        .cursor_pointer()
                        .hover(|s| s.bg(palette.wash()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(tab) = this.fm.right_panel.active_tab_mut() {
                                if !tab.git_collapsed_dirs.remove(&key) {
                                    tab.git_collapsed_dirs.insert(key.clone());
                                }
                            }
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(S_4))
                                .child(icon(
                                    if expanded {
                                        LucideIcon::ChevronDown
                                    } else {
                                        LucideIcon::ChevronRight
                                    },
                                    11.0,
                                    palette.text_subtle(),
                                ))
                                .child(icon(LucideIcon::Folder, 13.0, palette.text_subtle()))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_muted())
                                        .truncate()
                                        .child(label),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(S_4))
                                .when(show_group_actions && repo_dir.is_some(), |el| {
                                    let r = repo_dir.unwrap_or_default();
                                    let p = dir_paths.clone();
                                    el.child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "rp-git-dstage-{gkey}-{row_idx}"
                                            )))
                                            .hidden()
                                            .group_hover(dir_id.clone(), |s| s.flex())
                                            .size(px(20.0))
                                            .rounded(px(R_4))
                                            .items_center()
                                            .justify_center()
                                            .hover(|s| s.bg(palette.wash_strong()))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                if group == GitGroupKind::Staged {
                                                    this.spawn_git_unstage_paths(
                                                        r.clone(),
                                                        p.clone(),
                                                        cx,
                                                    );
                                                } else {
                                                    this.spawn_git_stage_paths(
                                                        r.clone(),
                                                        p.clone(),
                                                        cx,
                                                    );
                                                }
                                            }))
                                            .child(icon(
                                                if group == GitGroupKind::Staged {
                                                    LucideIcon::Minus
                                                } else {
                                                    LucideIcon::Plus
                                                },
                                                12.0,
                                                palette.text_muted(),
                                            )),
                                    )
                                })
                                .child(render_count_pill(file_indices.len(), palette)),
                        )
                        .into_any_element()
                }
                GitTreeRow::File {
                    index,
                    depth,
                    file_name,
                    parent_dir,
                } => render_git_change_row(
                    repo_path,
                    group,
                    &changes[index],
                    index,
                    depth,
                    &file_name,
                    &parent_dir,
                    is_busy,
                    palette,
                    cx,
                ),
            })
            .collect()
    } else {
        Vec::new()
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(1.0))
        .child(header)
        .children(rows)
        .into_any_element()
}

/// Winc 风格文件行：文件名（平铺时淡色附所在目录）、右端增删行数与着色状态字母，悬停时替换为行尾按钮。
#[allow(clippy::too_many_arguments)]
fn render_git_change_row(
    repo_path: Option<&str>,
    group: GitGroupKind,
    change: &GitChangeEntry,
    idx: usize,
    depth: usize,
    file_name: &str,
    parent_dir: &str,
    is_busy: bool,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let status_color = match change.short_code {
        'D' | 'U' => palette.danger,
        'A' => palette.diff_add_fg(),
        '?' => palette.text_subtle(),
        _ => palette.signal(),
    };
    let repo_owned = repo_path.map(str::to_owned);
    let full_path = match repo_path {
        Some(repo) if !repo.is_empty() => std::path::Path::new(repo)
            .join(&change.path)
            .to_string_lossy()
            .into_owned(),
        _ => change.path.clone(),
    };
    let row_id: SharedString = format!("rp-git-fgrp-{}-{idx}", group.key()).into();
    let (rp_clk, path_clk, staged_clk) = (repo_owned.clone(), change.path.clone(), change.staged);
    let menu_path = full_path;
    let menu_name = change.path.clone();
    let add = change.additions.unwrap_or(0);
    let del = change.deletions.unwrap_or(0);
    let has_stats = change.additions.is_some() || change.deletions.is_some();
    let can_act = group != GitGroupKind::Conflicts && !is_busy && repo_owned.is_some();

    div()
        .id(SharedString::from(format!(
            "rp-git-change-{}-{idx}",
            group.key()
        )))
        .group(row_id.clone())
        .w_full()
        .h(px(26.0))
        .pl(px(16.0 + depth as f32 * 16.0))
        .pr(px(S_6))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_6))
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
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(S_6))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(FS_12))
                        .text_color(palette.text())
                        .child(file_name.to_owned()),
                )
                .when(!parent_dir.is_empty(), |el| {
                    el.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(FS_11))
                            .text_color(palette.text_disabled())
                            .truncate()
                            .child(parent_dir.to_owned()),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S_6))
                .when(has_stats, |el| {
                    el.child(
                        div()
                            .group_hover(row_id.clone(), |s| s.hidden())
                            .child(render_line_stat(add, del, palette)),
                    )
                })
                .when(can_act, |el| {
                    let repo_stage = repo_owned.clone().unwrap_or_default();
                    let repo_disc = repo_owned.clone().unwrap_or_default();
                    let rel_stage = change.path.clone();
                    let rel_disc = change.path.clone();
                    let untracked = change.untracked;
                    el.child(
                        div()
                            .hidden()
                            .group_hover(row_id.clone(), |s| s.flex())
                            .items_center()
                            .gap(px(S_2))
                            .when(!change.staged, |r| {
                                let name_display = file_name.to_owned();
                                r.child(
                                    div()
                                        .id(SharedString::from(format!(
                                            "rp-git-fdisc-{}-{idx}",
                                            group.key()
                                        )))
                                        .size(px(20.0))
                                        .rounded(px(R_4))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_muted())
                                        .hover(|s| {
                                            s.bg(palette.wash_strong()).text_color(palette.danger)
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.fm.overlay = Some(FmOverlay::ConfirmGitAction {
                                                repo_path: repo_disc.clone(),
                                                title: format!("回滚「{name_display}」的更改？"),
                                                detail: if untracked {
                                                    "该未跟踪文件将被永久删除，无法恢复。"
                                                        .to_owned()
                                                } else {
                                                    "该文件未暂存的修改将恢复为上次提交内容。"
                                                        .to_owned()
                                                },
                                                confirm_label: "回滚".to_owned(),
                                                action: GitConfirmKind::DiscardFile {
                                                    rel_path: rel_disc.clone(),
                                                    untracked,
                                                },
                                            });
                                            cx.notify();
                                        }))
                                        .child("↺"),
                                )
                            })
                            .child(
                                div()
                                    .id(SharedString::from(format!(
                                        "rp-git-fstage-{}-{idx}",
                                        group.key()
                                    )))
                                    .size(px(20.0))
                                    .rounded(px(R_4))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .hover(|s| s.bg(palette.wash_strong()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        if group == GitGroupKind::Staged {
                                            this.spawn_git_unstage_paths(
                                                repo_stage.clone(),
                                                vec![rel_stage.clone()],
                                                cx,
                                            );
                                        } else {
                                            this.spawn_git_stage_paths(
                                                repo_stage.clone(),
                                                vec![rel_stage.clone()],
                                                cx,
                                            );
                                        }
                                    }))
                                    .child(icon(
                                        if group == GitGroupKind::Staged {
                                            LucideIcon::Minus
                                        } else {
                                            LucideIcon::Plus
                                        },
                                        12.0,
                                        palette.text_muted(),
                                    )),
                            ),
                    )
                })
                .child(
                    div()
                        .w(px(14.0))
                        .flex()
                        .justify_center()
                        .mono_font()
                        .text_size(px(FS_11))
                        .font_weight(FW_STRONG)
                        .text_color(status_color)
                        .child(change.short_code.to_string()),
                ),
        )
        .into_any_element()
}

fn render_undo_bar(
    oid: &str,
    subject: &str,
    is_busy: bool,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    div()
        .flex_none()
        .w_full()
        .px(px(S_12))
        .py(px(S_6))
        .border_t_1()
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
                .text_size(px(FS_11))
                .text_color(palette.text_muted())
                .truncate()
                .child(format!("已提交 {oid}：{subject}")),
        )
        .child(
            div()
                .id("rp-git-undo-commit")
                .flex_none()
                .px(px(S_6))
                .py(px(2.0))
                .rounded(px(R_4))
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
fn render_compose_card(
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
        .p(px(S_8))
        .border_t_1()
        .border_color(palette.line())
        .bg(palette.surface())
        .flex()
        .flex_col()
        .gap(px(S_6))
        .child(
            div()
                .id("rp-git-commit-input")
                .role(gpui::Role::TextInput)
                .aria_label("Git 提交信息")
                .relative()
                .w_full()
                .min_h(px(58.0))
                .max_h(px(120.0))
                .overflow_y_scroll()
                .px(px(S_8))
                .py(px(S_6))
                .rounded(px(R_8))
                .bg(palette.wash())
                .border_1()
                .border_color(if commit_focused {
                    palette.signal_line()
                } else {
                    palette.line()
                })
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
                        this.text_menu = Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                        cx.notify();
                    }),
                ),
        )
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
                                .rounded(px(3.0))
                                .border_1()
                                .border_color(if amend {
                                    palette.signal()
                                } else {
                                    palette.line_strong()
                                })
                                .bg(if amend {
                                    palette.signal()
                                } else {
                                    palette.clear().into()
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
                        .h(px(30.0))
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
                            el.cursor_pointer()
                                .hover(|s| s.opacity(0.9))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.spawn_git_commit(false, cx);
                                }))
                        })
                        .child(btn_label),
                )
                .when(has_remote, |el| {
                    el.child(
                        div()
                            .id("rp-git-commit-push-btn")
                            .flex_none()
                            .h(px(30.0))
                            .px(px(S_8))
                            .rounded(px(R_8))
                            .bg(palette.wash())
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
        )
        .into_any_element()
}

/// 默认折叠、点击展开时才按需懒加载的「提交历史」抽屉。
fn render_history_drawer(
    repo_path: Option<&str>,
    commits: &[GitCommitSummary],
    collapsed: bool,
    expanded_oid: Option<&str>,
    commit_files_cache: &HashMap<String, Vec<GitCommitFile>>,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let repo_owned = repo_path.map(str::to_owned);
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(S_2))
        .pt(px(S_6))
        .mt(px(S_4))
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
        .when(!collapsed, |el| {
            el.children(commits.iter().enumerate().map(|(idx, commit)| {
                let is_expanded = expanded_oid == Some(commit.oid.as_str());
                let oid_clk = commit.oid.clone();
                let repo_clk = repo_owned.clone();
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
                            .h(px(26.0))
                            .pl(px(14.0))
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
                                            .mono_font()
                                            .text_size(px(FS_11))
                                            .text_color(if commit.unpushed {
                                                palette.signal()
                                            } else {
                                                palette.text_disabled()
                                            })
                                            .child(commit.oid.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(px(FS_12))
                                            .text_color(palette.text())
                                            .truncate()
                                            .child(commit.subject.clone()),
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
                                            .child(commit.relative_time.clone()),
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
                        Some(files) => col.children(files.iter().enumerate().map(|(fi, file)| {
                            let repo_diff = repo_owned.clone();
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
                                        .child(file.path.clone()),
                                )
                                .child(render_line_stat(
                                    file.additions.unwrap_or(0),
                                    file.deletions.unwrap_or(0),
                                    palette,
                                ))
                        })),
                    })
            }))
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
