//! Git 侧栏单行虚拟滚动渲染分发器（从 `git_panel_ext.rs` 拆出）。

use std::rc::Rc;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, SharedString};

use crate::components::icon;
use crate::fm_state::{FmOverlay, GitConfirmKind};
use crate::git_panel_tree::{GitFlatRow, GitGroupKind};
use crate::icons::LucideIcon;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, UiFont as _, FS_11, FS_12, FS_13, FW_STRONG, R_4, R_8, S_2, S_4, S_6,
};

use super::{render_count_pill, render_line_stat};

/// 单行虚拟滚动渲染分发器（接入 `right_panel_glide` 滑块高亮与行尾操作同步渐显）。
pub(super) fn render_flat_row(
    (repo_path, active_diff_path): (Option<&SharedString>, Option<&str>),
    row: &GitFlatRow,
    row_idx: usize,
    is_busy: bool,
    glide_ctx: (
        (f32, f32, f32),
        crate::shell::SidebarRectProbe,
        crate::shell::SidebarRectProbe,
    ),
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let (glide, probe, root) = glide_ctx;
    let act_op = match (probe.get(), root.get()) {
        (Some(r), Some(rt)) => crate::glide_fill::glide_row_action_opacity(
            glide.0,
            glide.1,
            glide.2,
            r[1] - rt[1],
            r[3],
        ),
        _ => 0.0,
    };
    let probe_draw = probe.clone();
    let probe_hov = probe;
    let root_hov = root;
    let glide_key = format!("rp-git-{row_idx}");
    match row {
        GitFlatRow::GroupHeader {
            group,
            expanded,
            add_total,
            del_total,
            count,
            paths,
            discard_files,
        } => {
            let group = *group;
            let gkey = group.key();
            let show_actions = group != GitGroupKind::Conflicts && !is_busy && repo_path.is_some();
            let dot_color = match group {
                GitGroupKind::Conflicts => palette.danger,
                GitGroupKind::Staged => palette.diff_add_fg(),
                GitGroupKind::Changes => palette.signal(),
                GitGroupKind::Untracked => palette.text_disabled(),
            };
            div()
                .id(SharedString::from(format!("rp-git-group-hd-{gkey}")))
                .relative()
                .child(ArcPiShell::right_panel_probe_canvas(probe_draw))
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if *hovered {
                        if let (Some(r), Some(rt)) = (probe_hov.get(), root_hov.get()) {
                            this.right_panel_glide.point_at(glide_key.clone(), r[1] - rt[1], r[3]);
                        }
                        cx.notify();
                    }
                }))
                .w_full()
                .h(px(28.0))
                .px(px(S_6))
                .rounded(px(R_8))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_6))
                .cursor_pointer()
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
                        .gap(px(S_6))
                        .min_w_0()
                        .child(icon(
                            if *expanded {
                                LucideIcon::ChevronDown
                            } else {
                                LucideIcon::ChevronRight
                            },
                            12.0,
                            palette.text_subtle(),
                        ))
                        .child(div().flex_none().size(px(6.0)).rounded_full().bg(dot_color))
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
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
                                .relative()
                                .flex()
                                .items_center()
                                .justify_end()
                                .min_w(px(44.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .when(show_actions, |el| el.opacity(1.0 - act_op))
                                        .child(render_line_stat(*add_total, *del_total, palette)),
                                )
                                .when(show_actions, |el| {
                                    let repo_stage =
                                        repo_path.map(|s| s.to_string()).unwrap_or_default();
                                    let repo_discard = repo_stage.clone();
                                    let paths_act = Rc::clone(paths);
                                    let disc_act = Rc::clone(discard_files);
                                    el.child(
                                        div()
                                            .absolute()
                                            .right_0()
                                            .flex()
                                            .items_center()
                                            .gap(px(S_2))
                                            .when(act_op <= 0.01, |d| d.invisible())
                                            .when(act_op > 0.01, |d| d.opacity(act_op))
                                            .when(group != GitGroupKind::Staged, |row| {
                                                let cnt = disc_act.len();
                                                row.child(
                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "rp-git-gdisc-{gkey}"
                                                        )))
                                                        .size(px(20.0))
                                                        .rounded(px(R_4))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .text_size(px(FS_12))
                                                        .text_color(palette.text_muted())
                                                        .hover(|s| {
                                                            s.bg(palette.wash_strong())
                                                                .text_color(palette.danger)
                                                        })
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                cx.stop_propagation();
                                                                this.fm.overlay = Some(
                                                                    FmOverlay::ConfirmGitAction {
                                                                        repo_path: repo_discard
                                                                            .clone(),
                                                                        title: format!(
                                                                            "回滚 {cnt} 个文件的更改？"
                                                                        ),
                                                                        detail: "已跟踪文件将恢复到上次提交，未跟踪文件将被删除。"
                                                                            .to_owned(),
                                                                        confirm_label: "回滚"
                                                                            .to_owned(),
                                                                        action:
                                                                            GitConfirmKind::DiscardGroup {
                                                                                files: disc_act
                                                                                    .to_vec(),
                                                                            },
                                                                    },
                                                                );
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child("↺"),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "rp-git-gstage-{gkey}"
                                                    )))
                                                    .size(px(20.0))
                                                    .rounded(px(R_4))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .text_size(px(FS_13))
                                                    .text_color(palette.text_muted())
                                                    .hover(|s| {
                                                        s.bg(palette.wash_strong())
                                                            .text_color(palette.text())
                                                    })
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            cx.stop_propagation();
                                                            if group == GitGroupKind::Staged {
                                                                this.spawn_git_unstage_paths(
                                                                    repo_stage.clone(),
                                                                    paths_act.to_vec(),
                                                                    cx,
                                                                );
                                                            } else {
                                                                this.spawn_git_stage_paths(
                                                                    repo_stage.clone(),
                                                                    paths_act.to_vec(),
                                                                    cx,
                                                                );
                                                            }
                                                        },
                                                    ))
                                                    .child(if group == GitGroupKind::Staged {
                                                        "−"
                                                    } else {
                                                        "+"
                                                    }),
                                            ),
                                    )
                                }),
                        )
                        .child(render_count_pill(*count, palette)),
                )
                .into_any_element()
        }
        GitFlatRow::DirHeader {
            group,
            key,
            label,
            depth,
            expanded,
            count,
            paths,
        } => {
            let group = *group;
            let gkey = group.key();
            let key_toggle = key.to_string();
            let show_actions = group != GitGroupKind::Conflicts && !is_busy && repo_path.is_some();
            div()
                .id(SharedString::from(format!("rp-git-drow-{gkey}-{row_idx}")))
                .relative()
                .child(ArcPiShell::right_panel_probe_canvas(probe_draw))
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if *hovered {
                        if let (Some(r), Some(rt)) = (probe_hov.get(), root_hov.get()) {
                            this.right_panel_glide
                                .point_at(glide_key.clone(), r[1] - rt[1], r[3]);
                        }
                        cx.notify();
                    }
                }))
                .w_full()
                .h(px(28.0))
                .pl(px(14.0 + *depth as f32 * 12.0))
                .pr(px(S_6))
                .rounded(px(R_8))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_6))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(tab) = this.fm.right_panel.active_tab_mut() {
                        if !tab.git_collapsed_dirs.remove(&key_toggle) {
                            tab.git_collapsed_dirs.insert(key_toggle.clone());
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
                            if *expanded {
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
                                .child(label.clone()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(S_4))
                        .when(show_actions, |el| {
                            let r = repo_path.map(|s| s.to_string()).unwrap_or_default();
                            let p = Rc::clone(paths);
                            el.child(
                                div()
                                    .id(SharedString::from(format!(
                                        "rp-git-dstage-{gkey}-{row_idx}"
                                    )))
                                    .flex()
                                    .when(act_op <= 0.01, |d| d.invisible())
                                    .when(act_op > 0.01, |d| d.opacity(act_op))
                                    .size(px(20.0))
                                    .rounded(px(R_4))
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(FS_13))
                                    .text_color(palette.text_muted())
                                    .hover(|s| {
                                        s.bg(palette.wash_strong()).text_color(palette.text())
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        if group == GitGroupKind::Staged {
                                            this.spawn_git_unstage_paths(r.clone(), p.to_vec(), cx);
                                        } else {
                                            this.spawn_git_stage_paths(r.clone(), p.to_vec(), cx);
                                        }
                                    }))
                                    .child(if group == GitGroupKind::Staged {
                                        "−"
                                    } else {
                                        "+"
                                    }),
                            )
                        })
                        .child(render_count_pill(*count, palette)),
                )
                .into_any_element()
        }
        GitFlatRow::FileRow {
            group,
            index,
            depth,
            file_name,
            parent_dir,
            rel_path,
            staged,
            untracked,
            additions,
            deletions,
            short_code,
        } => {
            let group = *group;
            let idx = *index;
            let staged = *staged;
            let untracked = *untracked;
            let (status_color, status_bg) = match short_code.as_ref() {
                "D" | "U" => (palette.danger, palette.danger.alpha(0.14)),
                "A" => (palette.diff_add_fg(), palette.diff_add_fg().alpha(0.14)),
                "?" => (palette.text_subtle(), palette.wash_strong()),
                _ => (palette.signal(), palette.signal_wash()),
            };
            let rp_clk = repo_path.map(|s| s.to_string());
            let path_clk = rel_path.to_string();
            let menu_path = match repo_path {
                Some(repo) if !repo.is_empty() => std::path::Path::new(repo.as_ref())
                    .join(rel_path.as_ref())
                    .to_string_lossy()
                    .into_owned(),
                _ => rel_path.to_string(),
            };
            let menu_name = rel_path.to_string();
            let add = additions.unwrap_or(0);
            let del = deletions.unwrap_or(0);
            let has_stats = additions.is_some() || deletions.is_some();
            let can_act = group != GitGroupKind::Conflicts && !is_busy && repo_path.is_some();

            let is_active_diff = active_diff_path == Some(rel_path.as_ref());
            div()
                .id(SharedString::from(format!("rp-git-change-{}-{idx}", group.key())))
                .relative()
                .when(is_active_diff, |el| el.bg(palette.wash()))
                .child(ArcPiShell::right_panel_probe_canvas(probe_draw))
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if *hovered {
                        if let (Some(r), Some(rt)) = (probe_hov.get(), root_hov.get()) {
                            this.right_panel_glide.point_at(glide_key.clone(), r[1] - rt[1], r[3]);
                        }
                        cx.notify();
                    }
                }))
                .w_full()
                .h(px(28.0))
                .pl(px(16.0 + *depth as f32 * 16.0))
                .pr(px(S_6))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_6))
                .rounded(px(R_8))
                .cursor_pointer()
                .when(*depth > 0, |el| {
                    el.child(
                        div()
                            .absolute()
                            .left(px(18.0))
                            .top_0()
                            .bottom_0()
                            .w(px(1.0))
                            .bg(palette.line()),
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(ref repo) = rp_clk {
                        this.open_git_file_diff(repo.clone(), path_clk.clone(), staged, cx);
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
                                .child(file_name.clone()),
                        )
                        .when(!parent_dir.is_empty(), |el| {
                            el.child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(FS_11))
                                    .text_color(palette.text_disabled())
                                    .truncate()
                                    .child(parent_dir.clone()),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(S_6))
                        .child(
                            div()
                                .relative()
                                .flex()
                                .items_center()
                                .justify_end()
                                .min_w(px(44.0))
                                .when(has_stats, |el| {
                                    el.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .when(can_act, |d| d.opacity(1.0 - act_op))
                                            .child(render_line_stat(add, del, palette)),
                                    )
                                })
                                .when(can_act, |el| {
                                    let repo_stage =
                                        repo_path.map(|s| s.to_string()).unwrap_or_default();
                                    let repo_disc = repo_stage.clone();
                                    let rel_stage = rel_path.to_string();
                                    let rel_disc = rel_stage.clone();
                                    let name_display = file_name.to_string();
                                    el.child(
                                        div()
                                            .absolute()
                                            .right_0()
                                            .flex()
                                            .items_center()
                                            .gap(px(S_2))
                                            .when(act_op <= 0.01, |d| d.invisible())
                                            .when(act_op > 0.01, |d| d.opacity(act_op))
                                            .when(!staged, |r| {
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
                                                            s.bg(palette.wash_strong())
                                                                .text_color(palette.danger)
                                                        })
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                cx.stop_propagation();
                                                                this.fm.overlay = Some(
                                                                    FmOverlay::ConfirmGitAction {
                                                                        repo_path: repo_disc
                                                                            .clone(),
                                                                        title: format!(
                                                                            "回滚「{name_display}」的更改？"
                                                                        ),
                                                                        detail: if untracked {
                                                                            "该未跟踪文件将被永久删除，无法恢复。"
                                                                                .to_owned()
                                                                        } else {
                                                                            "该文件未暂存的修改将恢复为上次提交内容。"
                                                                                .to_owned()
                                                                        },
                                                                        confirm_label: "回滚"
                                                                            .to_owned(),
                                                                        action:
                                                                            GitConfirmKind::DiscardFile {
                                                                                rel_path: rel_disc
                                                                                    .clone(),
                                                                                untracked,
                                                                            },
                                                                    },
                                                                );
                                                                cx.notify();
                                                            },
                                                        ))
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
                                                    .text_size(px(FS_13))
                                                    .text_color(palette.text_muted())
                                                    .hover(|s| {
                                                        s.bg(palette.wash_strong())
                                                            .text_color(palette.text())
                                                    })
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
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
                                                        },
                                                    ))
                                                    .child(if group == GitGroupKind::Staged {
                                                        "−"
                                                    } else {
                                                        "+"
                                                    }),
                                            ),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex_none()
                                .size(px(18.0))
                                .rounded(px(5.0))
                                .bg(status_bg)
                                .flex()
                                .items_center()
                                .justify_center()
                                .mono_font()
                                .text_size(px(10.5))
                                .font_weight(FW_STRONG)
                                .text_color(status_color)
                                .child(short_code.clone()),
                        ),
                )
                .into_any_element()
        }
    }
}
