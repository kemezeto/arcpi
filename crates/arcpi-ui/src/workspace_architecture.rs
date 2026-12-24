//! 工作区「架构」视图：展示只读项目结构、清单、依赖与语言分布。

use gpui::{div, prelude::*, px, AnyElement, SharedString, Window};

use crate::code_architecture::{ArchitectureOverview, ManifestInfo, ModuleSummary};
use crate::components::{button, card, icon, ButtonSize, ButtonVariant};
use crate::fm_state::format_file_size;
use crate::icons::LucideIcon;
use crate::theme::{
    FmPalette, UiFont as _, FS_12, FS_13, FS_14, FS_15, FS_24, FW_STRONG, R_8, S_12, S_16, S_2,
    S_20, S_24, S_4, S_6, S_8,
};

fn section_title(title: impl Into<SharedString>, palette: &FmPalette) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(S_6))
        .text_size(px(FS_15))
        .font_weight(FW_STRONG)
        .text_color(palette.text())
        .child(title.into())
}

fn stat_chip(label: &'static str, value: String, palette: &FmPalette) -> AnyElement {
    div()
        .px(px(S_8))
        .py(px(S_6))
        .rounded(px(R_8))
        .bg(palette.wash())
        .border_1()
        .border_color(palette.line())
        .flex()
        .flex_col()
        .gap(px(S_2))
        .child(
            div()
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child(label),
        )
        .child(
            div()
                .text_size(px(FS_14))
                .font_weight(FW_STRONG)
                .text_color(palette.text())
                .child(value),
        )
        .into_any_element()
}

fn manifest_card(info: &ManifestInfo, palette: &FmPalette) -> AnyElement {
    let mut body = card(palette)
        .p(px(S_12))
        .flex()
        .flex_col()
        .gap(px(S_6))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_8))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_6))
                        .child(icon(LucideIcon::FileText, 15.0, palette.text_muted()))
                        .child(
                            div()
                                .text_size(px(FS_14))
                                .text_color(palette.text())
                                .child(info.file.clone()),
                        ),
                )
                .child(
                    div()
                        .px(px(S_6))
                        .py(px(S_2))
                        .rounded(px(R_8))
                        .bg(palette.wash())
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child(info.kind.clone()),
                ),
        );
    if let Some(name) = &info.name {
        body = body.child(
            div()
                .text_size(px(FS_12))
                .text_color(palette.text_muted())
                .child(format!("名称：{name}")),
        );
    }
    if !info.members.is_empty() {
        body = body.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(S_4))
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child(format!("工作区成员（{}）：", info.members.len())),
                )
                .children(info.members.iter().map(|m| {
                    div()
                        .px(px(S_6))
                        .py(px(S_2))
                        .rounded(px(R_8))
                        .bg(palette.wash())
                        .mono_font()
                        .text_size(px(FS_12))
                        .text_color(palette.text_muted())
                        .child(m.clone())
                })),
        );
    }
    if !info.dependencies.is_empty() {
        let shown: Vec<&String> = info.dependencies.iter().take(12).collect();
        body = body.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(S_4))
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child(format!("依赖（{}）：", info.dependencies.len())),
                )
                .children(shown.into_iter().map(|d| {
                    div()
                        .px(px(S_6))
                        .py(px(S_2))
                        .rounded(px(R_8))
                        .bg(palette.card())
                        .border_1()
                        .border_color(palette.line())
                        .text_size(px(FS_12))
                        .text_color(palette.text_muted())
                        .child(d.clone())
                }))
                .when(info.dependencies.len() > 12, |el| {
                    el.child(
                        div()
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child(format!("+{}", info.dependencies.len() - 12)),
                    )
                }),
        );
    }
    body.into_any_element()
}

fn module_card(
    module: &ModuleSummary,
    palette: &FmPalette,
    on_navigate: impl Fn(String, &mut Window, &mut gpui::App) + 'static + Clone,
) -> AnyElement {
    let nav = on_navigate.clone();
    let target = module.full_path.clone();
    let langs = module
        .languages
        .iter()
        .take(3)
        .map(|(name, count)| format!("{name} {count}"))
        .collect::<Vec<_>>()
        .join(" · ");
    card(palette)
        .id(SharedString::from(format!(
            "arch-module-{}",
            module.rel_path
        )))
        .w(px(220.0))
        .p(px(S_12))
        .flex()
        .flex_col()
        .gap(px(S_4))
        .cursor_pointer()
        .hover(|s| s.bg(palette.wash()))
        .on_click(move |_, w, cx| nav(target.clone(), w, cx))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S_6))
                .child(icon(LucideIcon::FolderCode, 15.0, palette.fav_desktop))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(FS_14))
                        .text_color(palette.text())
                        .truncate()
                        .child(module.name.clone()),
                ),
        )
        .child(
            div()
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child(format!(
                    "{} 个文件 · {}",
                    module.file_count,
                    format_file_size(module.total_bytes)
                )),
        )
        .when(!langs.is_empty(), |el| {
            el.child(
                div()
                    .text_size(px(FS_12))
                    .text_color(palette.text_subtle())
                    .truncate()
                    .child(langs),
            )
        })
        .into_any_element()
}

/// 渲染只读项目架构视图。
#[allow(clippy::too_many_arguments)]
pub fn render_architecture_view(
    id_prefix: &str,
    overview: &ArchitectureOverview,
    active_tab: usize,
    palette: &FmPalette,
    on_navigate: impl Fn(String, &mut Window, &mut gpui::App) + 'static + Clone,
    on_open_file: impl Fn(String, &mut Window, &mut gpui::App) + 'static + Clone,
    on_open_details: impl Fn(&mut Window, &mut gpui::App) + 'static + Clone,
    on_tab: impl Fn(usize, &mut Window, &mut gpui::App) + 'static + Clone,
) -> AnyElement {
    let details = on_open_details.clone();
    let nav_for_modules = on_navigate.clone();
    let total_lang_files: usize = overview.languages.iter().map(|(_, c, _)| *c).sum();
    let max_lang_bytes = overview
        .languages
        .first()
        .map(|(_, _, b)| *b)
        .unwrap_or(1)
        .max(1);
    let stat_chips = div()
        .flex()
        .flex_wrap()
        .gap(px(S_8))
        .child(stat_chip(
            "文件总数",
            overview.total_files.to_string(),
            palette,
        ))
        .child(stat_chip(
            "总大小",
            format_file_size(overview.total_bytes),
            palette,
        ))
        .child(stat_chip(
            "模块 / 目录",
            overview.modules.len().to_string(),
            palette,
        ))
        .child(stat_chip(
            "语言种类",
            overview.languages.len().to_string(),
            palette,
        ));

    let tab_titles = [
        format!("概览 · {}", overview.modules.len()),
        format!(
            "清单与依赖 · {}",
            overview.manifests.len() + overview.dependencies.len()
        ),
        format!("入口文件 · {}", overview.entries.len()),
    ];
    let tabs: Vec<AnyElement> = tab_titles
        .into_iter()
        .enumerate()
        .map(|(idx, title)| {
            let on_tab = on_tab.clone();
            let selected = idx == active_tab;
            div()
                .id(SharedString::from(format!("{id_prefix}-arch-tab-{idx}")))
                .px(px(S_8))
                .py(px(S_4))
                .rounded(px(R_8))
                .bg(if selected {
                    palette.wash_strong()
                } else {
                    palette.clear().into()
                })
                .text_size(px(FS_12))
                .text_color(if selected {
                    palette.text()
                } else {
                    palette.text_muted()
                })
                .cursor_pointer()
                .hover(|s| s.text_color(palette.text()))
                .on_click(move |_, w, cx| on_tab(idx, w, cx))
                .child(title)
                .into_any_element()
        })
        .collect();

    let mut root = div()
        .id(SharedString::from(format!(
            "{id_prefix}-architecture-scroll"
        )))
        .flex_1()
        .min_h_0()
        .w_full()
        .px(px(S_24))
        .py(px(S_20))
        .flex()
        .flex_col()
        .gap(px(S_16))
        .overflow_y_scroll()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_8))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(S_4))
                        .child(
                            div()
                                .text_size(px(FS_24))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child(format!("架构 · {}", overview.root_name)),
                        )
                        .child(
                            div()
                                .mono_font()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .child(overview.root.clone()),
                        ),
                )
                .child(
                    button(
                        format!("{id_prefix}-arch-details"),
                        "文件列表",
                        Some(LucideIcon::List),
                        ButtonVariant::Quiet,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(move |_, w, cx| details(w, cx)),
                ),
        )
        .child(stat_chips)
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(S_4))
                .children(tabs),
        )
        .when(overview.truncated, |el| {
            el.child(
                div()
                    .px(px(S_8))
                    .py(px(S_6))
                    .rounded(px(R_8))
                    .bg(palette.wash())
                    .text_size(px(FS_12))
                    .text_color(palette.text_subtle())
                    .child("项目较大，仅统计前 4000 个文件 / 部分依赖"),
            )
        });

    if overview.total_files == 0 && overview.manifests.is_empty() {
        return root
            .child(
                div()
                    .text_size(px(FS_13))
                    .text_color(palette.text_subtle())
                    .child("未能读取或分析此目录的项目结构"),
            )
            .into_any_element();
    }

    if active_tab == 1 && !overview.manifests.is_empty() {
        root = root.child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(section_title(
                    format!("项目清单（{}）", overview.manifests.len()),
                    palette,
                ))
                .children(
                    overview
                        .manifests
                        .iter()
                        .take(8)
                        .map(|m| manifest_card(m, palette)),
                ),
        );
    }

    if active_tab == 0 && !overview.languages.is_empty() {
        let lang_rows: Vec<AnyElement> = overview
            .languages
            .iter()
            .take(12)
            .map(|(name, count, bytes)| {
                let ratio = (*bytes as f32 / max_lang_bytes as f32).clamp(0.0, 1.0);
                div()
                    .flex()
                    .items_center()
                    .gap(px(S_8))
                    .child(
                        div()
                            .w(px(90.0))
                            .flex_none()
                            .text_size(px(FS_12))
                            .text_color(palette.text())
                            .child(name.clone()),
                    )
                    .child(
                        div()
                            .w(px(180.0))
                            .h(px(8.0))
                            .flex_none()
                            .rounded(px(R_8))
                            .bg(palette.wash())
                            .child(
                                div()
                                    .w(px((180.0 * ratio).max(4.0)))
                                    .h_full()
                                    .rounded(px(R_8))
                                    .bg(palette.signal()),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child(format!("{count} 个文件 · {}", format_file_size(*bytes))),
                    )
                    .into_any_element()
            })
            .collect();
        root = root.child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(section_title(
                    format!("语言分布（{total_lang_files} 个文件）"),
                    palette,
                ))
                .child(
                    card(palette)
                        .p(px(S_12))
                        .flex()
                        .flex_col()
                        .gap(px(S_6))
                        .children(lang_rows),
                ),
        );
    }

    if active_tab == 0 && !overview.modules.is_empty() {
        let modules: Vec<AnyElement> = overview
            .modules
            .iter()
            .map(|m| module_card(m, palette, nav_for_modules.clone()))
            .collect();
        root = root.child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(section_title(
                    format!("模块与目录（{}）", overview.modules.len()),
                    palette,
                ))
                .child(div().flex().flex_wrap().gap(px(S_8)).children(modules)),
        );
    }

    if active_tab == 1 && !overview.dependencies.is_empty() {
        let deps: Vec<AnyElement> = overview
            .dependencies
            .iter()
            .take(48)
            .map(|dep| {
                div()
                    .px(px(S_8))
                    .py(px(S_2))
                    .rounded(px(R_8))
                    .bg(palette.card())
                    .border_1()
                    .border_color(palette.line())
                    .text_size(px(FS_12))
                    .text_color(palette.text_muted())
                    .child(dep.clone())
                    .into_any_element()
            })
            .collect();
        root = root.child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(section_title(
                    format!("依赖清单（{}）", overview.dependencies.len()),
                    palette,
                ))
                .child(div().flex().flex_wrap().gap(px(S_4)).children(deps)),
        );
    }

    if active_tab == 2 && !overview.entries.is_empty() {
        let rows: Vec<AnyElement> = overview
            .entries
            .iter()
            .map(|entry| {
                let open_file = on_open_file.clone();
                let target = entry.full_path.clone();
                div()
                    .id(SharedString::from(format!(
                        "{id_prefix}-arch-entry-{}",
                        entry.rel_path
                    )))
                    .px(px(S_8))
                    .py(px(S_8))
                    .rounded(px(R_8))
                    .bg(palette.card())
                    .border_1()
                    .border_color(palette.line())
                    .flex()
                    .items_center()
                    .gap(px(S_8))
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.wash()))
                    .on_click(move |_, w, cx| open_file(target.clone(), w, cx))
                    .child(icon(LucideIcon::FileText, 14.0, palette.text_muted()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(FS_13))
                            .text_color(palette.text())
                            .truncate()
                            .child(entry.rel_path.clone()),
                    )
                    .child(
                        div()
                            .px(px(S_6))
                            .py(px(S_2))
                            .rounded(px(R_8))
                            .bg(palette.wash())
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child(entry.kind.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child(entry.size_label.clone()),
                    )
                    .into_any_element()
            })
            .collect();
        root = root.child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_6))
                .child(section_title("入口与配置文件", palette))
                .children(rows),
        );
    }

    if active_tab == 1 && overview.manifests.is_empty() && overview.dependencies.is_empty() {
        root = root.child(
            div()
                .text_size(px(FS_13))
                .text_color(palette.text_subtle())
                .child("未发现 Cargo.toml / package.json / pyproject.toml 清单或依赖信息"),
        );
    }
    if active_tab == 2 && overview.entries.is_empty() {
        root = root.child(
            div()
                .text_size(px(FS_13))
                .text_color(palette.text_subtle())
                .child("未发现常见入口或配置文件"),
        );
    }
    root.into_any_element()
}
