//! 设置页「存储 / 空间清理 / 已归档会话管理」渲染子模块（保持 `settings_page.rs` 精简低于 2000 行）。

use gpui::{div, prelude::*, px, AnyElement, Context, SharedString};

use arcpi_kit::components::{button, keycap, ButtonSize, ButtonVariant};
use arcpi_kit::icons::LucideIcon;
use arcpi_kit::theme::{FmPalette, FS_12, R_4, S_20, S_6};

use crate::fm_state::FmState;
use crate::settings_extras::format_bytes;
use crate::settings_page::{setting_row, setting_row_dyn, settings_group_card};
use crate::shell::ArcPiShell;

fn count_pill(text: SharedString, palette: &FmPalette) -> AnyElement {
    div()
        .h(px(22.0))
        .px(px(S_6))
        .rounded(px(R_4))
        .bg(palette.wash())
        .border_1()
        .border_color(palette.line())
        .flex()
        .items_center()
        .text_size(px(FS_12))
        .text_color(palette.text_muted())
        .child(text)
        .into_any_element()
}

pub(crate) fn render_storage_category(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let scan = fm.settings.storage_scan.as_ref();
    let cat_desc = |key: &str, fallback: &str| -> SharedString {
        if let Some(c) = scan.and_then(|s| s.categories.iter().find(|c| c.key == key)) {
            format!("{} 个文件 · {}", c.file_count, format_bytes(c.bytes)).into()
        } else {
            fallback.to_owned().into()
        }
    };

    let mut archived: Vec<(u64, u64, String, String)> = Vec::new();
    for p in &fm.host_projects {
        for s in &p.sessions {
            if s.archived {
                archived.push((p.id, s.id, p.name.clone(), s.title.clone()));
            }
        }
    }

    div()
        .flex()
        .flex_col()
        .gap(px(S_20))
        .child(settings_group_card(
            Some("本地存储"),
            vec![
                setting_row(
                    LucideIcon::HardDrive,
                    "数据库目录",
                    Some("%LOCALAPPDATA%\\ArcPi\\data\\arcpi.db · SQLite WAL"),
                    false,
                    palette,
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_6))
                        .child(
                            button(
                                "st-open-data",
                                "打开目录",
                                None,
                                ButtonVariant::Standard,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_app_folder_now("data", cx);
                            })),
                        )
                        .child(
                            button(
                                "st-copy-data",
                                "复制路径",
                                None,
                                ButtonVariant::Subtle,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.copy_app_path_now("data", cx);
                            })),
                        ),
                ),
                setting_row(
                    LucideIcon::RefreshCw,
                    "立即备份数据库",
                    Some("使用 VACUUM INTO 生成一致性快照到 %LOCALAPPDATA%\\ArcPi\\backups"),
                    false,
                    palette,
                    button(
                        "st-db-backup",
                        "立即备份",
                        None,
                        ButtonVariant::Standard,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.backup_database_now(cx);
                    })),
                ),
                setting_row(
                    LucideIcon::Shield,
                    "检查数据库完整性",
                    Some("执行 PRAGMA integrity_check 并回收 WAL 空间"),
                    false,
                    palette,
                    button(
                        "st-db-integrity",
                        "完整性检查",
                        None,
                        ButtonVariant::Standard,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.check_database_integrity_now(cx);
                    })),
                ),
            ],
            palette,
        ))
        .child(settings_group_card(
            Some("空间扫描与安全清理"),
            vec![
                setting_row(
                    LucideIcon::Search,
                    "扫描本地占用",
                    Some("仅统计可再生目录，SQLite 主库始终受保护不可清理"),
                    false,
                    palette,
                    button(
                        "st-storage-scan",
                        "重新扫描",
                        None,
                        ButtonVariant::Standard,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.scan_storage_now(cx);
                    })),
                ),
                setting_row(
                    LucideIcon::Shield,
                    "会话数据库（受保护）",
                    Some("包含全部历史对话与项目配置"),
                    false,
                    palette,
                    count_pill(cat_desc("data", "点击扫描查看"), palette),
                ),
                setting_row(
                    LucideIcon::Archive,
                    "旧备份快照（保留最新 3 份）",
                    Some("不会删除 settings-export.json"),
                    false,
                    palette,
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_6))
                        .child(count_pill(cat_desc("backups", "未扫描"), palette))
                        .child(
                            button(
                                "st-clean-backups",
                                "清理旧备份",
                                None,
                                ButtonVariant::Standard,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.clean_old_backups_now(cx);
                            })),
                        ),
                ),
                setting_row(
                    LucideIcon::Trash,
                    "历史轮转日志",
                    Some("保留当前活动的 arcpi.log"),
                    false,
                    palette,
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_6))
                        .child(count_pill(cat_desc("logs", "未扫描"), palette))
                        .child(
                            button(
                                "st-clean-logs",
                                "清理日志",
                                None,
                                ButtonVariant::Standard,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.clean_rotated_logs_now(cx);
                            })),
                        ),
                ),
            ],
            palette,
        ))
        .child(settings_group_card(
            Some("已归档会话管理"),
            if archived.is_empty() {
                vec![setting_row(
                    LucideIcon::Archive,
                    "暂无已归档会话",
                    Some("在左侧会话列表右键选择归档后，可在此一键恢复或删除"),
                    false,
                    palette,
                    keycap("0", palette),
                )]
            } else {
                archived
                    .into_iter()
                    .take(20)
                    .map(|(pid, sid, proj_name, title)| {
                        setting_row_dyn(
                            LucideIcon::Archive,
                            title.into(),
                            Some(proj_name.into()),
                            false,
                            palette,
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S_6))
                                .child(
                                    button(
                                        format!("st-unarch-{pid}-{sid}"),
                                        "恢复",
                                        None,
                                        ButtonVariant::Standard,
                                        ButtonSize::Small,
                                        palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.fm.toggle_session_archive(pid, sid);
                                            this.persist_ui_state_if_dirty();
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child({
                                    let armed =
                                        fm.settings.confirm_delete_archived == Some((pid, sid));
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_6))
                                        .when(armed, |el| {
                                            el.child(
                                                button(
                                                    format!("st-del-arch-cancel-{pid}-{sid}"),
                                                    "取消",
                                                    None,
                                                    ButtonVariant::Subtle,
                                                    ButtonSize::Small,
                                                    palette,
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.fm.settings.confirm_delete_archived = None;
                                                    cx.notify();
                                                })),
                                            )
                                        })
                                        .child(
                                            button(
                                                format!("st-del-arch-{pid}-{sid}"),
                                                if armed { "确认删除" } else { "删除" },
                                                None,
                                                if armed {
                                                    ButtonVariant::Danger
                                                } else {
                                                    ButtonVariant::QuietDanger
                                                },
                                                ButtonSize::Small,
                                                palette,
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    if this.fm.settings.confirm_delete_archived
                                                        != Some((pid, sid))
                                                    {
                                                        this.fm.settings.confirm_delete_archived =
                                                            Some((pid, sid));
                                                        cx.notify();
                                                        return;
                                                    }
                                                    this.fm.settings.confirm_delete_archived = None;
                                                    this.fm.delete_session(pid, sid);
                                                    this.persist_ui_state_if_dirty();
                                                    cx.notify();
                                                }),
                                            ),
                                        )
                                }),
                        )
                    })
                    .collect()
            },
            palette,
        ))
        .into_any_element()
}
