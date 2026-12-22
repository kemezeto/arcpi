use gpui::{div, prelude::*, px, rgb, rgba, AnyElement, Context, Rgba, SharedString};

use crate::components::{animated_chevron, icon};
use crate::fm_state::{ChangedFileEntry, DiffLineKind, FileChangeSet, ToastNotice};
use crate::icons::LucideIcon;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, UiFont as _, FS_12, FS_13, FS_14, FW_STRONG, R_12, R_4, R_8, R_FULL, S_12, S_2, S_4,
    S_6, S_8,
};

/// 单条文件修改卡片的实时弹簧展开进度快照（`0.0` 完全收起，`1.0` 完全展开）。
#[derive(Clone, Debug)]
pub struct ChangeAnimState {
    pub group_t: f32,
    pub file_ts: Vec<(u64, f32)>,
}

impl ChangeAnimState {
    pub fn file_t(&self, file_id: u64) -> f32 {
        self.file_ts
            .iter()
            .find(|(id, _)| *id == file_id)
            .map(|(_, t)| *t)
            .unwrap_or(0.0)
    }
}

/// 拆分路径为 `(目录前缀, 文件名)` 以便弱化目录、突出文件名。
pub(crate) fn split_dir_and_name(path: &str) -> (&str, &str) {
    match path.rfind(['/', '\\']) {
        Some(idx) => (&path[..=idx], &path[idx + 1..]),
        None => ("", path),
    }
}

fn file_chip_style(path: &str, palette: &FmPalette) -> (&'static str, Rgba, Rgba) {
    let lower = path.to_lowercase();
    let dark = palette.is_dark;
    if lower.ends_with(".css") || lower.ends_with(".scss") {
        (
            "CSS",
            if dark { rgb(0xa78bfa) } else { rgb(0x7c3aed) },
            if dark {
                rgba(0xa78bfa20)
            } else {
                rgba(0x7c3aed14)
            },
        )
    } else if lower.ends_with(".ts") || lower.ends_with(".tsx") {
        (
            "TS",
            if dark { rgb(0x60a5fa) } else { rgb(0x2563eb) },
            if dark {
                rgba(0x60a5fa20)
            } else {
                rgba(0x2563eb14)
            },
        )
    } else if lower.ends_with(".vue") {
        (
            "VUE",
            if dark { rgb(0x34d399) } else { rgb(0x059669) },
            if dark {
                rgba(0x34d39920)
            } else {
                rgba(0x05966914)
            },
        )
    } else if lower.ends_with(".rs") {
        ("RS", palette.signal(), palette.signal_wash())
    } else if lower.ends_with(".js") || lower.ends_with(".jsx") {
        (
            "JS",
            if dark { rgb(0xfbbf24) } else { rgb(0xd97706) },
            if dark {
                rgba(0xfbbf2420)
            } else {
                rgba(0xd9770614)
            },
        )
    } else {
        ("FILE", palette.text_muted(), palette.wash_strong())
    }
}

fn diff_stat_pills(add: usize, del: usize, palette: &FmPalette) -> impl IntoElement {
    let add_fg = if palette.is_dark {
        rgb(0x4ade80)
    } else {
        rgb(0x15803d)
    };
    let del_fg = if palette.is_dark {
        rgb(0xf87171)
    } else {
        rgb(0xb91c1c)
    };
    div()
        .ui_font()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S_4))
        .text_size(px(FS_12))
        .font_weight(FW_STRONG)
        .child(
            div()
                .px(px(5.0))
                .py(px(1.0))
                .rounded(px(R_4))
                .bg(rgba(0x22c55e1c))
                .text_color(add_fg)
                .child(format!("+{add}")),
        )
        .child(
            div()
                .px(px(5.0))
                .py(px(1.0))
                .rounded(px(R_4))
                .bg(rgba(0xef44441c))
                .text_color(del_fg)
                .child(format!("-{del}")),
        )
}

fn render_diff_drawer(
    file: &ChangedFileEntry,
    file_t: f32,
    palette: &FmPalette,
) -> impl IntoElement {
    let del_bg = if palette.is_dark {
        rgba(0xef44441a)
    } else {
        rgba(0xfee2e2b0)
    };
    let add_bg = if palette.is_dark {
        rgba(0x22c55e1a)
    } else {
        rgba(0xdcfce7b0)
    };
    let add_num = if palette.is_dark {
        rgb(0x4ade80)
    } else {
        rgb(0x16a34a)
    };
    let del_num = if palette.is_dark {
        rgb(0xf87171)
    } else {
        rgb(0xdc2626)
    };

    let note_lines = usize::from(file.note.is_some());
    let est_h = (file.lines.len() as f32 * 23.0) + (note_lines as f32 * 22.0) + 12.0;
    let clamped_t = file_t.clamp(0.0, 1.0);

    div()
        .w_full()
        .overflow_hidden()
        .max_h(px((est_h * clamped_t).max(0.0)))
        .opacity(clamped_t)
        .child(
            div()
                .w_full()
                .border_t_1()
                .border_color(palette.line())
                .py(px(S_4))
                .flex()
                .flex_col()
                .children(file.lines.iter().map(|(ln, text, kind)| {
                    let (bg, num_color, sign) = match kind {
                        DiffLineKind::Removed => (del_bg, del_num, "-"),
                        DiffLineKind::Added => (add_bg, add_num, "+"),
                        DiffLineKind::Context => (rgba(0x00000000), palette.text_subtle(), " "),
                    };
                    div()
                        .w_full()
                        .bg(bg)
                        .flex()
                        .items_stretch()
                        .child(
                            div()
                                .w(px(34.0))
                                .flex_none()
                                .pr(px(6.0))
                                .py(px(2.0))
                                .mono_font()
                                .text_size(px(FS_12))
                                .text_color(num_color)
                                .flex()
                                .justify_end()
                                .child(ln.map(|n| n.to_string()).unwrap_or_default()),
                        )
                        .child(
                            div()
                                .w(px(14.0))
                                .flex_none()
                                .py(px(2.0))
                                .mono_font()
                                .text_size(px(FS_12))
                                .text_color(num_color)
                                .child(sign),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .pr(px(S_12))
                                .py(px(2.0))
                                .mono_font()
                                .text_size(px(FS_13))
                                .text_color(palette.text())
                                .truncate()
                                .child(text.clone()),
                        )
                }))
                .when_some(file.note.as_ref(), |el, note| {
                    el.child(
                        div()
                            .w_full()
                            .pl(px(48.0))
                            .pr(px(S_12))
                            .py(px(3.0))
                            .mono_font()
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child(note.clone()),
                    )
                }),
        )
}

/// 助手输出末尾的三级可展开文件修改区（样式严格对齐 `trace_view.rs`，展开/收回由 `SpringValue` 双向驱动）。
pub fn render_file_changes_card(
    tab_key: &str,
    msg_idx: usize,
    set: &FileChangeSet,
    anim: &ChangeAnimState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let total_add = set.total_additions();
    let total_del = set.total_deletions();
    let file_count = set.files.len();
    let group_t = anim.group_t.clamp(0.0, 1.0);
    let expanded = group_t > 0.005;

    let mut est_l2_h: f32 = 52.0;
    for f in &set.files {
        est_l2_h += 38.0 + 4.0;
        let ft = anim.file_t(f.id).clamp(0.0, 1.0);
        if ft > 0.005 {
            let note_lines = usize::from(f.note.is_some());
            let f_h = (f.lines.len() as f32 * 23.0) + (note_lines as f32 * 22.0) + 16.0;
            est_l2_h += f_h * ft;
        }
    }

    let key_toggle = tab_key.to_owned();
    let key_toggle_bottom = tab_key.to_owned();
    let key_revert = tab_key.to_owned();
    let key_view = tab_key.to_owned();

    let count_accent = if palette.is_dark {
        rgb(0x34d399)
    } else {
        rgb(0x059669)
    };
    let count_tint = if palette.is_dark {
        rgba(0x34d39920)
    } else {
        rgba(0x05966914)
    };

    div()
        .w_full()
        .mt(px(S_6))
        .rounded(px(R_12))
        .bg(palette.card())
        .border_1()
        .border_color(palette.line())
        .flex()
        .flex_col()
        // L1：汇总标题条（与 `trace_view` 顶部条 1:1 对齐）
        .child(
            div()
                .w_full()
                .px(px(S_12))
                .py(px(9.0))
                .when(expanded, |el| el.rounded_t(px(R_12)))
                .when(!expanded, |el| el.rounded(px(R_12)))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_8))
                .child(
                    div()
                        .id(SharedString::from(format!("chg-header-{msg_idx}")))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(S_6))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.toggle_change_set(&key_toggle, msg_idx);
                            cx.notify();
                        }))
                        .child(animated_chevron(group_t, 14.0, palette.text_subtle()))
                        .child(
                            div()
                                .text_size(px(FS_14))
                                .font_weight(FW_STRONG)
                                .text_color(if set.reverted {
                                    palette.text_subtle()
                                } else {
                                    palette.text()
                                })
                                .child(if set.reverted {
                                    "已撤销改动"
                                } else {
                                    "文件改动"
                                }),
                        )
                        // 与 `trace_view::render_stat_pill` 完全一致的计数胶囊
                        .child(
                            div()
                                .h(px(22.0))
                                .px(px(7.0))
                                .rounded(px(R_FULL))
                                .bg(count_tint)
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(S_4))
                                .text_size(px(FS_12))
                                .text_color(count_accent)
                                .child(div().size(px(5.0)).rounded(px(R_FULL)).bg(count_accent))
                                .child(format!("{file_count} 个文件")),
                        )
                        .child(diff_stat_pills(total_add, total_del, palette)),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(S_4))
                        .child(
                            div()
                                .id(SharedString::from(format!("chg-revert-{msg_idx}")))
                                .h(px(24.0))
                                .px(px(S_8))
                                .rounded(px(R_8))
                                .flex()
                                .items_center()
                                .text_size(px(FS_12))
                                .text_color(palette.text_muted())
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.wash()).text_color(palette.text()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.fm.toggle_revert_change_set(&key_revert, msg_idx);
                                    this.fm.toast = Some(ToastNotice {
                                        message: "Mock：已切换文件更改撤销状态".to_owned(),
                                        can_undo: false,
                                    });
                                    cx.notify();
                                }))
                                .child(if set.reverted {
                                    "恢复更改"
                                } else {
                                    "撤销更改"
                                }),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("chg-view-{msg_idx}")))
                                .h(px(24.0))
                                .px(px(S_8))
                                .rounded(px(R_8))
                                .flex()
                                .items_center()
                                .text_size(px(FS_12))
                                .text_color(palette.text_muted())
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.wash()).text_color(palette.text()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.fm.expand_all_changed_files(&key_view, msg_idx);
                                    cx.notify();
                                }))
                                .child("查看"),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("chg-pr-{msg_idx}")))
                                .h(px(24.0))
                                .px(px(9.0))
                                .rounded(px(R_8))
                                .bg(palette.signal_wash())
                                .border_1()
                                .border_color(palette.signal_line())
                                .flex()
                                .items_center()
                                .text_size(px(FS_12))
                                .font_weight(FW_STRONG)
                                .text_color(palette.signal())
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.signal()).text_color(palette.on_accent))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.fm.toast = Some(ToastNotice {
                                        message:
                                            "Mock：提交并创建 PR 流程将在接入真实 Git 操作后开放"
                                                .to_owned(),
                                        can_undo: false,
                                    });
                                    cx.notify();
                                }))
                                .child("提交并创建 PR"),
                        ),
                ),
        )
        // L2：文件列表（双向弹簧高度 + 透明度，与 `trace_view` 步骤容器风格一致）
        .when(expanded, |el| {
            el.child(
                div()
                    .w_full()
                    .overflow_hidden()
                    .max_h(px((est_l2_h * group_t).max(0.0)))
                    .opacity(group_t)
                    .child(
                        div()
                            .w_full()
                            .border_t_1()
                            .border_color(palette.line())
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .w_full()
                                    .px(px(10.0))
                                    .py(px(S_8))
                                    .flex()
                                    .flex_col()
                                    .gap(px(S_2))
                                    .children(set.files.iter().map(|file| {
                                        let ft = anim.file_t(file.id).clamp(0.0, 1.0);
                                        let show_diff = ft > 0.005;
                                        let (dir_part, name_part) = split_dir_and_name(&file.path);
                                        let (ext_label, chip_fg, chip_bg) =
                                            file_chip_style(&file.path, palette);
                                        let fid = file.id;
                                        let key_file = tab_key.to_owned();
                                        let row_group: SharedString =
                                            format!("arcpi-cfile-{msg_idx}-{fid}").into();

                                        // 单一统一容器：原条就地展开，与 `trace_view::step_container` 1:1 对齐
                                        div()
                                            .w_full()
                                            .rounded(px(R_8))
                                            .when(show_diff, |c| {
                                                c.bg(palette.wash())
                                                    .border_1()
                                                    .border_color(palette.line())
                                            })
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "chg-file-{msg_idx}-{fid}"
                                                    )))
                                                    .group(row_group.clone())
                                                    .w_full()
                                                    .min_h(px(34.0))
                                                    .px(px(S_8))
                                                    .py(px(5.0))
                                                    .when(!show_diff, |r| {
                                                        r.rounded(px(R_8))
                                                            .hover(|s| s.bg(palette.wash()))
                                                    })
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap(px(S_12))
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.fm.toggle_changed_file(
                                                            &key_file, msg_idx, fid,
                                                        );
                                                        cx.notify();
                                                    }))
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(S_8))
                                                            .overflow_hidden()
                                                            // 与 `trace_view::render_step_icon_chip` 完全一致的 22×22 柔和圆角芯片
                                                            .child(
                                                                div()
                                                                    .size(px(22.0))
                                                                    .rounded(px(R_4 + 2.0))
                                                                    .bg(chip_bg)
                                                                    .flex()
                                                                    .flex_none()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .child(icon(
                                                                        LucideIcon::FileText,
                                                                        12.0,
                                                                        chip_fg,
                                                                    )),
                                                            )
                                                            .child(
                                                                div()
                                                                    .w(px(32.0))
                                                                    .flex_none()
                                                                    .mono_font()
                                                                    .text_size(px(FS_12))
                                                                    .font_weight(FW_STRONG)
                                                                    .text_color(chip_fg)
                                                                    .child(ext_label),
                                                            )
                                                            .child(
                                                                div()
                                                                    .flex()
                                                                    .flex_1()
                                                                    .min_w_0()
                                                                    .items_center()
                                                                    .mono_font()
                                                                    .text_size(px(FS_13))
                                                                    .truncate()
                                                                    .child(
                                                                        div()
                                                                            .text_color(
                                                                                palette
                                                                                    .text_subtle(),
                                                                            )
                                                                            .child(
                                                                                dir_part.to_owned(),
                                                                            ),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .font_weight(FW_STRONG)
                                                                            .text_color(
                                                                                palette.text(),
                                                                            )
                                                                            .child(
                                                                                name_part
                                                                                    .to_owned(),
                                                                            ),
                                                                    ),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_none()
                                                            .items_center()
                                                            .gap(px(S_6))
                                                            .child(diff_stat_pills(
                                                                file.additions,
                                                                file.deletions,
                                                                palette,
                                                            ))
                                                            .child(
                                                                div()
                                                                    .when(!show_diff, |d| {
                                                                        d.invisible().group_hover(
                                                                            row_group,
                                                                            |s| s.visible(),
                                                                        )
                                                                    })
                                                                    .child(animated_chevron(
                                                                        ft,
                                                                        12.0,
                                                                        palette.text_subtle(),
                                                                    )),
                                                            ),
                                                    ),
                                            )
                                            .when(show_diff, |d| {
                                                d.child(render_diff_drawer(file, ft, palette))
                                            })
                                    })),
                            )
                            // 与 `trace_view` 底部「收起执行过程」条 1:1 对齐
                            .child(
                                div()
                                    .id(SharedString::from(format!("chg-collapse-{msg_idx}")))
                                    .w_full()
                                    .px(px(S_12))
                                    .py(px(7.0))
                                    .border_t_1()
                                    .border_color(palette.line())
                                    .rounded_b(px(R_12))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(S_4))
                                    .text_size(px(FS_12))
                                    .text_color(palette.text_subtle())
                                    .cursor_pointer()
                                    .hover(|s| s.bg(palette.wash()).text_color(palette.text()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.fm.toggle_change_set(&key_toggle_bottom, msg_idx);
                                        cx.notify();
                                    }))
                                    .child(icon(LucideIcon::ChevronUp, 12.0, palette.text_subtle()))
                                    .child(format!("收起文件改动 · 共 {file_count} 个文件")),
                            ),
                    ),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_dir_and_name_handles_nested_and_bare_paths() {
        assert_eq!(
            split_dir_and_name("wms-mobile/src/styles/base.css"),
            ("wms-mobile/src/styles/", "base.css")
        );
        assert_eq!(
            split_dir_and_name("crates\\arcpi-ui\\lib.rs"),
            ("crates\\arcpi-ui\\", "lib.rs")
        );
        assert_eq!(split_dir_and_name("README.md"), ("", "README.md"));
    }
}
