//! 参考 Kettu `host-folder-dialog.tsx` 的应用内 WSL 目录浏览器。
//! 通过 `wsl.exe` 直接读取发行版内目录（不调用 Windows 原生文件夹对话框）。

use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight, SharedString};

use crate::components::{button, icon, icon_button, ButtonSize, ButtonVariant, IconButtonSize};
use crate::fm_state::{FmOverlay, HostKind};
use crate::icons::LucideIcon;
use crate::input::TextFieldState;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, UiFont as _, FS_12, FS_13, FS_15, FW_STRONG, R_12, R_8, S_12, S_20, S_4, S_6, S_8,
};

/// WSL 目录浏览弹窗状态（独立于 `FmState` 核心字段，便于保持 `fm_state.rs` 精简）。
#[derive(Debug, Clone, Default)]
pub struct WslBrowserState {
    pub path: String,
    pub entries: Vec<arcpi_contract::WslDirEntry>,
    pub selected: Option<String>,
    pub loading: bool,
    pub error: Option<String>,
    pub loaded_distro: Option<String>,
}

impl ArcPiShell {
    /// 异步加载指定发行版与 POSIX 路径下的子目录列表。
    pub(crate) fn browse_wsl_dir(
        &mut self,
        distro: String,
        posix_path: String,
        cx: &mut Context<Self>,
    ) {
        self.fm.wsl_selected_distro = Some(distro.clone());
        self.fm.wsl_browser.loading = true;
        self.fm.wsl_browser.error = None;
        self.fm.wsl_browser.selected = None;
        self.fm.wsl_browser.loaded_distro = Some(distro.clone());
        self.runtime.list_wsl_dirs_async(&distro, &posix_path);
        cx.notify();
    }

    /// 消费后台返回的 WSL 目录列表结果，并同步路径输入框。
    pub(crate) fn apply_wsl_dir_result(
        &mut self,
        res: arcpi_contract::AppResult<arcpi_contract::WslDirListing>,
    ) {
        self.fm.wsl_browser.loading = false;
        match res {
            Ok(listing) => {
                self.fm.wsl_browser.path = listing.path.clone();
                self.fm.wsl_browser.entries = listing.entries;
                self.fm.wsl_browser.selected = None;
                self.fm.wsl_browser.error = None;
                self.fm.wsl_browser.loaded_distro = Some(listing.distro);
                if let Some(FmOverlay::AddProjectModal {
                    host: HostKind::Wsl,
                    input,
                }) = self.fm.overlay.as_mut()
                {
                    input.value = listing.path;
                    input.focus_end();
                }
            }
            Err(err) => {
                self.fm.wsl_browser.error = Some(err.message);
            }
        }
    }

    /// 拼接当前浏览目录与选中子目录，返回待打开的 POSIX 目标路径。
    pub(crate) fn current_wsl_target_path(&self, typed: &str) -> String {
        if let Some(sel) = self.fm.wsl_browser.selected.as_deref() {
            let base = self.fm.wsl_browser.path.trim_end_matches('/');
            if base.is_empty() {
                format!("/{sel}")
            } else {
                format!("{base}/{sel}")
            }
        } else if !typed.trim().is_empty() {
            typed.trim().to_owned()
        } else {
            self.fm.wsl_browser.path.clone()
        }
    }
}

pub(crate) fn render_wsl_folder_dialog(
    shell: &ArcPiShell,
    input: &TextFieldState,
    palette: &FmPalette,
    window: &gpui::Window,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let distros = shell.fm.wsl_distros.clone();
    let distros_loading = shell.fm.wsl_distros_loading;
    let distros_error = shell.fm.wsl_distros_error.clone();
    let selected_distro = shell.fm.wsl_selected_distro.clone();
    let browser = &shell.fm.wsl_browser;
    let cur_path = if browser.path.is_empty() {
        "~".to_owned()
    } else {
        browser.path.clone()
    };
    let crumbs = arcpi_contract::wsl_posix_crumbs(&cur_path);
    let parent_path = arcpi_contract::wsl_posix_parent(&cur_path);

    let distro_bar = div()
        .flex()
        .flex_col()
        .gap(px(S_6))
        .when(distros_loading && distros.is_empty(), |el| {
            el.child(
                div()
                    .text_size(px(FS_12))
                    .text_color(palette.text_muted())
                    .child("正在探测本机 WSL 发行版…"),
            )
        })
        .when_some(distros_error, |el, msg| {
            el.child(
                div()
                    .text_size(px(FS_12))
                    .text_color(palette.danger)
                    .child(msg),
            )
        })
        .when(!distros.is_empty(), |el| {
            el.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(S_6))
                    .children(distros.into_iter().map(|d| {
                        let active = selected_distro.as_deref() == Some(d.name.as_str());
                        let name_click = d.name.clone();
                        let dot_color = match d.state {
                            arcpi_contract::WslDistroState::Running => palette.success,
                            arcpi_contract::WslDistroState::Installing => palette.warning,
                            _ => palette.text_disabled(),
                        };
                        let meta = if d.is_default {
                            format!("WSL{} · 默认", d.version)
                        } else {
                            format!("WSL{}", d.version)
                        };
                        div()
                            .id(SharedString::from(format!("wsl-br-distro-{}", d.name)))
                            .px(px(S_12))
                            .py(px(S_6))
                            .rounded(px(R_8))
                            .border_1()
                            .border_color(if active {
                                palette.signal_line()
                            } else {
                                palette.line()
                            })
                            .bg(if active {
                                palette.signal_wash()
                            } else {
                                palette.wash()
                            })
                            .flex()
                            .items_center()
                            .gap(px(S_6))
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.wash_strong()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.browse_wsl_dir(name_click.clone(), "~".to_owned(), cx);
                            }))
                            .child(div().size(px(6.0)).rounded_full().bg(dot_color))
                            .child(
                                div()
                                    .text_size(px(FS_13))
                                    .font_weight(if active {
                                        FW_STRONG
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(palette.text())
                                    .child(d.name),
                            )
                            .child(
                                div()
                                    .text_size(px(FS_12))
                                    .text_color(palette.text_subtle())
                                    .child(meta),
                            )
                    })),
            )
        });

    let active_distro_for_nav = selected_distro.clone();
    let active_distro_for_home = selected_distro.clone();
    let active_distro_for_root = selected_distro.clone();
    let active_distro_for_refresh = selected_distro.clone();
    let refresh_path = cur_path.clone();

    let nav_bar = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_8))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S_4))
                .child(
                    icon_button(
                        "wsl-br-up",
                        LucideIcon::ArrowUp,
                        IconButtonSize::Compact,
                        parent_path.is_some(),
                        false,
                        palette,
                    )
                    .when_some(
                        parent_path.zip(active_distro_for_nav),
                        |el, (parent, distro)| {
                            el.on_click(cx.listener(move |this, _, _, cx| {
                                this.browse_wsl_dir(distro.clone(), parent.clone(), cx);
                            }))
                        },
                    ),
                )
                .child(
                    button(
                        "wsl-br-home",
                        "主目录",
                        Some(LucideIcon::House),
                        ButtonVariant::Standard,
                        ButtonSize::Small,
                        palette,
                    )
                    .when_some(active_distro_for_home, |el, distro| {
                        el.on_click(cx.listener(move |this, _, _, cx| {
                            this.browse_wsl_dir(distro.clone(), "~".to_owned(), cx);
                        }))
                    }),
                )
                .child(
                    button(
                        "wsl-br-root",
                        "/",
                        Some(LucideIcon::HardDrive),
                        ButtonVariant::Standard,
                        ButtonSize::Small,
                        palette,
                    )
                    .when_some(active_distro_for_root, |el, distro| {
                        el.on_click(cx.listener(move |this, _, _, cx| {
                            this.browse_wsl_dir(distro.clone(), "/".to_owned(), cx);
                        }))
                    }),
                ),
        )
        .child(
            icon_button(
                "wsl-br-reload",
                LucideIcon::RefreshCw,
                IconButtonSize::Compact,
                selected_distro.is_some() && !browser.loading,
                false,
                palette,
            )
            .when_some(active_distro_for_refresh, |el, distro| {
                el.on_click(cx.listener(move |this, _, _, cx| {
                    this.browse_wsl_dir(distro.clone(), refresh_path.clone(), cx);
                }))
            }),
        );

    let crumb_bar = div()
        .w_full()
        .px(px(S_8))
        .py(px(S_6))
        .rounded(px(R_8))
        .bg(palette.wash())
        .border_1()
        .border_color(palette.line())
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(S_4))
        .children(crumbs.into_iter().enumerate().map(|(i, (label, path))| {
            let distro_opt = selected_distro.clone();
            div()
                .flex()
                .items_center()
                .gap(px(S_4))
                .when(i > 0, |e| {
                    e.child(
                        div()
                            .text_size(px(FS_12))
                            .text_color(palette.text_disabled())
                            .child("/"),
                    )
                })
                .child(
                    div()
                        .id(SharedString::from(format!("wsl-crumb-{i}")))
                        .px(px(4.0))
                        .py(px(1.0))
                        .rounded(px(4.0))
                        .mono_font()
                        .text_size(px(FS_12))
                        .text_color(palette.text_muted())
                        .cursor_pointer()
                        .hover(|s| s.bg(palette.wash_strong()).text_color(palette.text()))
                        .when_some(distro_opt, |el, distro| {
                            el.on_click(cx.listener(move |this, _, _, cx| {
                                this.browse_wsl_dir(distro.clone(), path.clone(), cx);
                            }))
                        })
                        .child(label),
                )
        }));

    let folder_list = div()
        .id("wsl-br-list")
        .w_full()
        .h(px(240.0))
        .overflow_y_scroll()
        .rounded(px(R_8))
        .border_1()
        .border_color(palette.line())
        .bg(palette.surface())
        .p(px(S_4))
        .flex()
        .flex_col()
        .gap(px(2.0))
        .when(browser.loading, |el| {
            el.child(
                div()
                    .w_full()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(FS_13))
                    .text_color(palette.text_subtle())
                    .child("正在读取 WSL 目录…"),
            )
        })
        .when(!browser.loading && browser.error.is_some(), |el| {
            let msg = browser.error.clone().unwrap_or_default();
            el.child(
                div()
                    .p(px(S_12))
                    .text_size(px(FS_12))
                    .text_color(palette.danger)
                    .child(msg),
            )
        })
        .when(
            !browser.loading && browser.error.is_none() && browser.entries.is_empty(),
            |el| {
                el.child(
                    div()
                        .w_full()
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(FS_13))
                        .text_color(palette.text_subtle())
                        .child(if selected_distro.is_none() {
                            "请先选择或刷新 WSL 发行版"
                        } else {
                            "此目录下没有子文件夹"
                        }),
                )
            },
        )
        .when(!browser.loading && browser.error.is_none(), |el| {
            let entries = browser.entries.clone();
            let base = cur_path.trim_end_matches('/').to_owned();
            let selected_name = browser.selected.clone();
            el.children(entries.into_iter().enumerate().map(|(idx, entry)| {
                let is_sel = selected_name.as_deref() == Some(entry.name.as_str());
                let name_sel = entry.name.clone();
                let name_enter = entry.name.clone();
                let full_child = if base.is_empty() {
                    format!("/{}", entry.name)
                } else {
                    format!("{base}/{}", entry.name)
                };
                let distro_enter = selected_distro.clone();
                div()
                    .id(SharedString::from(format!("wsl-dir-{idx}")))
                    .w_full()
                    .px(px(S_8))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .bg(if is_sel {
                        palette.signal_wash()
                    } else {
                        gpui::rgba(0x00000000)
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(S_8))
                    .cursor_pointer()
                    .hover(|s| {
                        s.bg(if is_sel {
                            palette.signal_wash()
                        } else {
                            palette.wash()
                        })
                    })
                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                        if ev.click_count() >= 2 {
                            if let Some(d) = distro_enter.clone() {
                                this.browse_wsl_dir(d, full_child.clone(), cx);
                            }
                        } else {
                            this.fm.wsl_browser.selected = Some(name_sel.clone());
                            cx.notify();
                        }
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(S_8))
                            .child(icon(
                                LucideIcon::Folder,
                                14.0,
                                if entry.is_git_repo {
                                    palette.signal()
                                } else {
                                    palette.text_muted()
                                },
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(FS_13))
                                    .text_color(palette.text())
                                    .truncate()
                                    .child(name_enter),
                            ),
                    )
                    .when(entry.is_git_repo, |row| {
                        row.child(
                            div()
                                .flex_none()
                                .px(px(6.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(palette.wash())
                                .text_size(px(11.0))
                                .text_color(palette.text_subtle())
                                .child("git"),
                        )
                    })
            }))
        });

    let target_preview = {
        let target = shell.current_wsl_target_path(&input.value);
        let mapped =
            arcpi_contract::normalize_wsl_project_input(&target, selected_distro.as_deref());
        format!("将打开：{mapped}")
    };

    div()
        .w(px(560.0))
        .rounded(px(R_12))
        .bg(palette.overlay())
        .border_1()
        .border_color(palette.line_strong())
        .shadow_lg()
        .p(px(S_20))
        .flex()
        .flex_col()
        .gap(px(S_12))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_8))
                .child(
                    div()
                        .text_size(px(FS_15))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child("打开 WSL 项目文件夹"),
                )
                .child(
                    button(
                        "ap-wsl-refresh",
                        if distros_loading {
                            "探测中…"
                        } else {
                            "刷新发行版"
                        },
                        Some(LucideIcon::RefreshCw),
                        ButtonVariant::Standard,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.refresh_wsl_distros(cx);
                    })),
                ),
        )
        .child(distro_bar)
        .child(nav_bar)
        .child(crumb_bar)
        .child(folder_list)
        .child(input.render_box("WSL 文件夹路径输入框", palette, true, window, cx))
        .child(
            div()
                .mono_font()
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .truncate()
                .child(target_preview),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_8))
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child("单击选中 · 双击进入子目录 · 回车跳转路径"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .child(
                            button(
                                "ap-cancel",
                                "取消",
                                None,
                                ButtonVariant::Standard,
                                ButtonSize::Regular,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.overlay = None;
                                cx.notify();
                            })),
                        )
                        .child(
                            button(
                                "ap-ok",
                                "打开此文件夹",
                                None,
                                ButtonVariant::Primary,
                                ButtonSize::Regular,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(FmOverlay::AddProjectModal { host, input }) =
                                    this.fm.overlay.take()
                                {
                                    let raw = this.current_wsl_target_path(&input.value);
                                    let resolved = arcpi_contract::normalize_wsl_project_input(
                                        &raw,
                                        this.fm.wsl_selected_distro.as_deref(),
                                    );
                                    this.add_project_persisted(host, resolved);
                                    cx.notify();
                                }
                            })),
                        ),
                ),
        )
        .into_any_element()
}
