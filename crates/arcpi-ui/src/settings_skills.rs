//! 设置页「拓展 · Skills」子标签视图（参考 Kettu）。

use arcpi_contract::{DiscoveredSkill, ManagedSkill};
use gpui::{div, prelude::*, px, AnyElement, Context, SharedString};
use gpui_component::tag::Tag;
use gpui_component::Sizable as _;

use crate::components::{button, ButtonSize, ButtonVariant};
use crate::extensions_state::cycle_target_scope;
use crate::fm_state::FmState;
use crate::icons::LucideIcon;
use crate::settings_page::{setting_row_dyn, settings_group_card, switch};
use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, FS_12, FS_13, FS_14, S_12, S_16, S_2, S_20, S_6, S_8};

pub(crate) fn render_skills_tab(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let overview = &fm.settings.extensions.skills;
    let confirm_delete = &fm.settings.extensions.confirm_delete;

    // 1. 受管同步到 Agent CLI 卡片
    let sync_rows: Vec<AnyElement> = overview
        .sync_statuses
        .iter()
        .map(|st| {
            let agent = st.agent;
            let enabled = st.enabled;
            let mut desc = st.target_dir.clone();
            if enabled {
                desc.push_str(&format!(" · 已同步 {} 项", st.synced_names.len()));
            }
            if !st.skipped_conflicts.is_empty() {
                desc.push_str(&format!(
                    " · 已跳过冲突：{}",
                    st.skipped_conflicts.join("、")
                ));
            }
            if let Some(err) = &st.last_error {
                desc.push_str(&format!(" · 失败：{err}"));
            }
            setting_row_dyn(
                LucideIcon::FolderCode,
                agent.label().into(),
                Some(desc.into()),
                enabled,
                palette,
                switch(
                    format!("ext-skill-sync-{}", agent.as_key()),
                    format!("同步 Skills 到 {}", agent.label()),
                    enabled,
                    palette,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_agent_skill_sync(agent, !enabled, cx);
                })),
            )
        })
        .collect();

    // 2. 托管 Skills 操作栏与列表
    let toolbar = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_8))
        .child(
            div()
                .text_size(px(FS_13))
                .text_color(palette.text_muted())
                .child(format!("已托管 {} 个 Skill", overview.skills.len())),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S_8))
                .child(
                    button(
                        "ext-skill-import-dir",
                        "从文件夹导入",
                        Some(LucideIcon::FolderInput),
                        ButtonVariant::Standard,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.pick_and_import_skill_dir(cx);
                    })),
                )
                .child(
                    button(
                        "ext-skill-new",
                        "新建 Skill",
                        Some(LucideIcon::Plus),
                        ButtonVariant::Primary,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_new_skill_modal(cx);
                    })),
                ),
        );

    let managed_rows: Vec<AnyElement> = if overview.skills.is_empty() {
        vec![div()
            .w_full()
            .px(px(S_16))
            .py(px(S_16))
            .text_size(px(FS_13))
            .text_color(palette.text_subtle())
            .child("尚未添加托管 Skill，可点击「新建 Skill」、「从文件夹导入」或从下方外部目录一键导入。")
            .into_any_element()]
    } else {
        overview
            .skills
            .iter()
            .map(|skill| {
                let armed = confirm_delete.as_ref() == Some(&(false, skill.id.clone()));
                render_managed_skill_row(skill, armed, palette, cx)
            })
            .collect()
    };

    // 3. 本机其他位置发现卡片
    let discovered_rows: Vec<AnyElement> = if overview.discovered.is_empty() {
        vec![div()
            .w_full()
            .px(px(S_16))
            .py(px(S_16))
            .text_size(px(FS_13))
            .text_color(palette.text_subtle())
            .child("未在 Claude / Codex / Pi 自有目录检测到外部 Skill。")
            .into_any_element()]
    } else {
        overview
            .discovered
            .iter()
            .enumerate()
            .map(|(idx, item)| render_discovered_skill_row(idx, item, palette, cx))
            .collect()
    };

    div()
        .flex()
        .flex_col()
        .gap(px(S_20))
        .child(settings_group_card(
            Some("受管同步到 Agent CLI（优先目录软链，降级受管标记副本，绝不覆盖用户自有目录）"),
            sync_rows,
            palette,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(toolbar)
                .child(settings_group_card(None, managed_rows, palette)),
        )
        .child(settings_group_card(
            Some("本机其他位置发现（只读扫描，可预览或一键导入托管库）"),
            discovered_rows,
            palette,
        ))
        .when(!overview.discovery_warnings.is_empty(), |el| {
            let warn_text = overview.discovery_warnings.join(" · ");
            el.child(
                div()
                    .text_size(px(FS_12))
                    .text_color(palette.warning)
                    .child(format!("扫描提示：{warn_text}")),
            )
        })
        .into_any_element()
}

fn render_managed_skill_row(
    skill: &ManagedSkill,
    armed_delete: bool,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let id_toggle = skill.id.clone();
    let id_scope = skill.id.clone();
    let id_del = skill.id.clone();
    let md_path = skill.skill_md_path.clone();
    let next_scope = cycle_target_scope(&skill.scope);
    let enabled = skill.enabled;

    let mut meta = Vec::new();
    if !skill.description.is_empty() {
        meta.push(skill.description.clone());
    }
    meta.push(format!("{} 个文件", skill.file_count));
    if !skill.allowed_tools.is_empty() {
        meta.push(format!("工具：{}", skill.allowed_tools.join(", ")));
    }
    let detail = meta.join(" · ");

    div()
        .w_full()
        .min_h(px(64.0))
        .px(px(S_16))
        .py(px(S_12))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_12))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(S_2))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_6))
                        .child(
                            div()
                                .text_size(px(FS_14))
                                .text_color(palette.text())
                                .child(skill.name.clone()),
                        )
                        .when_some(skill.source_label.clone(), |el, src| {
                            el.child(Tag::secondary().xsmall().child(src))
                        }),
                )
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .truncate()
                        .child(detail),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S_6))
                .child(
                    button(
                        SharedString::from(format!("ext-skill-scope-{}", skill.id)),
                        skill.scope.summary_label(),
                        None,
                        ButtonVariant::Subtle,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.update_managed_skill_scope(&id_scope, next_scope.clone(), cx);
                    })),
                )
                .child(
                    button(
                        SharedString::from(format!("ext-skill-preview-{}", skill.id)),
                        "预览/编辑",
                        Some(LucideIcon::FileText),
                        ButtonVariant::Standard,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_right_panel_file_preview(md_path.clone(), cx);
                    })),
                )
                .child(
                    button(
                        SharedString::from(format!("ext-skill-del-{}", skill.id)),
                        if armed_delete {
                            "确认删除"
                        } else {
                            "删除"
                        },
                        Some(LucideIcon::Trash),
                        if armed_delete {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Subtle
                        },
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if armed_delete {
                            this.delete_managed_skill_by_id(&id_del, cx);
                        } else {
                            this.fm.settings.extensions.confirm_delete =
                                Some((false, id_del.clone()));
                            cx.notify();
                        }
                    })),
                )
                .child(
                    switch(
                        format!("ext-skill-on-{}", skill.id),
                        format!("启用 Skill {}", skill.name),
                        enabled,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_managed_skill_enabled(&id_toggle, !enabled, cx);
                    })),
                ),
        )
        .into_any_element()
}

fn render_discovered_skill_row(
    idx: usize,
    item: &DiscoveredSkill,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let md_path = item.skill_md_path.clone();
    let dir_path = item.skill_dir.clone();
    let source_app = item.source_app.clone();
    div()
        .w_full()
        .min_h(px(58.0))
        .px(px(S_16))
        .py(px(S_12))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_12))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(S_2))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_6))
                        .child(
                            div()
                                .text_size(px(FS_14))
                                .text_color(palette.text())
                                .child(item.name.clone()),
                        )
                        .child(Tag::secondary().xsmall().child(item.source_app.clone())),
                )
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .truncate()
                        .child(if item.description.is_empty() {
                            item.skill_dir.clone()
                        } else {
                            item.description.clone()
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S_6))
                .child(
                    button(
                        SharedString::from(format!("ext-skill-disc-preview-{idx}")),
                        "预览",
                        Some(LucideIcon::FileText),
                        ButtonVariant::Subtle,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_right_panel_file_preview(md_path.clone(), cx);
                    })),
                )
                .child(if item.already_managed {
                    Tag::secondary().xsmall().child("已托管").into_any_element()
                } else {
                    button(
                        SharedString::from(format!("ext-skill-disc-import-{idx}")),
                        "导入",
                        Some(LucideIcon::Plus),
                        ButtonVariant::Standard,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.import_discovered_skill_dir(&dir_path, &source_app, cx);
                    }))
                    .into_any_element()
                }),
        )
        .into_any_element()
}
