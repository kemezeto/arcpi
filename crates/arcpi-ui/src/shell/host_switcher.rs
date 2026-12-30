//! 侧边栏顶部纯图标主机分段胶囊与精简下拉菜单（`全部图标 | 本机图标 | WSL图标 | ▾`）。

use super::*;
use crate::components::animated_pulse_dot;
use crate::host_registry::{
    build_host_nodes, format_host_connection_summary, HostConnectionStatus, HostFilter,
};
use crate::theme::FS_11;

impl ArcPiShell {
    /// 切换侧边栏当前主机过滤，并在首次选中某 WSL 发行版时按需懒探其 Agent CLI。
    pub(crate) fn select_sidebar_host_filter(
        &mut self,
        filter: HostFilter,
        cx: &mut Context<Self>,
    ) {
        self.fm.sidebar_host_filter = filter.clone();
        self.fm.overlay = None;
        self.fm.menu_anchor = None;
        match &filter {
            HostFilter::Local => {
                if let Some(sec) = self
                    .fm
                    .sidebar_sections
                    .iter_mut()
                    .find(|s| s.id == SidebarSectionId::ThisPc)
                {
                    sec.expanded = true;
                }
                self.fm.new_chat.host = HostKind::ThisPc;
            }
            HostFilter::WslDistro(distro) => {
                if let Some(sec) = self
                    .fm
                    .sidebar_sections
                    .iter_mut()
                    .find(|s| s.id == SidebarSectionId::Wsl)
                {
                    sec.expanded = true;
                }
                self.fm.wsl_selected_distro = Some(distro.clone());
                self.fm.new_chat.host = HostKind::Wsl;
                if !self.fm.wsl_agent_versions.contains_key(distro)
                    && !self.fm.wsl_probing_distros.contains(distro)
                {
                    self.probe_wsl_distro_agents(distro, cx);
                }
            }
            HostFilter::WslAll => {
                if let Some(sec) = self
                    .fm
                    .sidebar_sections
                    .iter_mut()
                    .find(|s| s.id == SidebarSectionId::Wsl)
                {
                    sec.expanded = true;
                }
                self.fm.new_chat.host = HostKind::Wsl;
            }
            HostFilter::All | HostFilter::Remote(_) => {}
        }
        cx.notify();
    }

    /// 侧边栏顶部极简纯图标分段胶囊：`[ 全部 | 本机 | WSL | ▾ ]`。
    pub(crate) fn render_sidebar_host_switcher(
        &self,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let nodes = build_host_nodes(&self.fm);
        let cur_filter = &self.fm.sidebar_host_filter;
        let menu_open = matches!(self.fm.overlay, Some(FmOverlay::SidebarHostMenu));

        let total_sessions: usize = nodes.iter().map(|n| n.session_count).sum();
        let total_running: usize = nodes.iter().map(|n| n.running_sessions).sum();
        let all_active = *cur_filter == HostFilter::All;
        let all_tip = if total_running > 0 {
            format!("全部主机 · {total_sessions} 个会话 · {total_running} 运行中")
        } else {
            format!("全部主机 · {total_sessions} 个会话")
        };

        let local_node = nodes.iter().find(|n| n.host_kind == HostKind::ThisPc);
        let local_active = *cur_filter == HostFilter::Local;
        let local_running = local_node.is_some_and(|n| n.running_sessions > 0);
        let local_tip = local_node
            .map(|n| format!("本机 · {}", format_host_connection_summary(n)))
            .unwrap_or_else(|| "本机 · 本地直连".to_owned());

        let wsl_accelerated = crate::host_registry::online_local_wsl_hostd_id(&self.fm).is_some();
        let wsl_nodes: Vec<_> = nodes
            .iter()
            .filter(|n| n.host_kind == HostKind::Wsl)
            .collect();
        let wsl_active = matches!(cur_filter, HostFilter::WslAll | HostFilter::WslDistro(_));
        let wsl_running = wsl_nodes.iter().any(|n| n.running_sessions > 0);
        let wsl_sessions: usize = wsl_nodes.iter().map(|n| n.session_count).sum();
        let wsl_filter = self
            .fm
            .wsl_selected_distro
            .as_deref()
            .and_then(|sel| {
                wsl_nodes
                    .iter()
                    .find(|n| {
                        n.wsl_distro
                            .as_deref()
                            .is_some_and(|d| d.eq_ignore_ascii_case(sel))
                    })
                    .map(|n| n.filter.clone())
            })
            .or_else(|| wsl_nodes.first().map(|n| n.filter.clone()))
            .unwrap_or(HostFilter::WslAll);
        let accel_suffix = if wsl_accelerated {
            " · 守护进程已加速"
        } else {
            ""
        };
        let wsl_tip = if wsl_running {
            format!("WSL · WSL 2 · {wsl_sessions} 个会话 · 有运行中任务{accel_suffix}")
        } else {
            format!("WSL · WSL 2 · {wsl_sessions} 个会话{accel_suffix}")
        };

        let seg_btn = |id: &'static str, active: bool| {
            div()
                .id(id)
                .relative()
                .flex_1()
                .h_full()
                .rounded(px(6.0))
                .flex()
                .items_center()
                .justify_center()
                .bg(if active {
                    palette.segment_thumb()
                } else {
                    palette.clear().into()
                })
                .cursor_pointer()
                .when(!active, |el| el.hover(|s| s.bg(palette.wash())))
        };

        let switcher_probe = self.sidebar_probe("sidebar-host-switcher");
        let switcher_probe_draw = switcher_probe.clone();

        div()
            .id("sidebar-host-switcher")
            .relative()
            .w_full()
            .h(px(28.0))
            .mb(px(S_6))
            .p(px(2.0))
            .rounded(px(R_8))
            .bg(palette.segment_track())
            .border_1()
            .border_color(palette.line())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.0))
            .child(Self::sidebar_probe_canvas(switcher_probe_draw))
            .child(
                seg_btn("host-seg-all", all_active)
                    .tooltip(move |_w, cx| {
                        crate::components::tooltip_view(cx, all_tip.clone(), palette)
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.select_sidebar_host_filter(HostFilter::All, cx);
                    }))
                    .child(icon(
                        LucideIcon::LayoutGrid,
                        13.0,
                        if all_active {
                            palette.text()
                        } else {
                            palette.text_muted()
                        },
                    )),
            )
            .child(
                seg_btn("host-seg-local", local_active)
                    .tooltip(move |_w, cx| {
                        crate::components::tooltip_view(cx, local_tip.clone(), palette)
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.select_sidebar_host_filter(HostFilter::Local, cx);
                    }))
                    .child(arcpi_kit::components::os_icon(
                        arcpi_kit::OsBrandIcon::Windows,
                        13.0,
                    ))
                    .when(local_running, |el| {
                        el.child(div().absolute().top(px(3.0)).right(px(6.0)).child(
                            animated_pulse_dot("host-seg-run-local", 4.5, palette.success),
                        ))
                    }),
            )
            .child(
                seg_btn("host-seg-wsl", wsl_active)
                    .tooltip(move |_w, cx| {
                        crate::components::tooltip_view(cx, wsl_tip.clone(), palette)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_sidebar_host_filter(wsl_filter.clone(), cx);
                    }))
                    .child(arcpi_kit::components::os_icon(
                        arcpi_kit::OsBrandIcon::Linux,
                        13.0,
                    ))
                    .when(wsl_running, |el| {
                        el.child(
                            div()
                                .absolute()
                                .top(px(3.0))
                                .right(px(6.0))
                                .child(animated_pulse_dot(
                                    "host-seg-run-wsl",
                                    4.5,
                                    palette.success,
                                )),
                        )
                    }),
            )
            .child(
                div()
                    .id("host-seg-more")
                    .w(px(24.0))
                    .h_full()
                    .flex_none()
                    .rounded(px(6.0))
                    .bg(if menu_open {
                        palette.segment_thumb()
                    } else {
                        palette.clear().into()
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.wash_strong()))
                    .tooltip(move |_w, cx| {
                        crate::components::tooltip_view(cx, "主机列表与远程管理", palette)
                    })
                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                        cx.stop_propagation();
                        if matches!(this.fm.overlay, Some(FmOverlay::SidebarHostMenu)) {
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                        } else {
                            // 抵消 clamp_menu_pos 的 (+4, +10) 偏移，使弹窗左对齐且紧贴分段条下方 4px。
                            let anchor = match switcher_probe.get() {
                                Some(rect) => (rect[0] - 4.0, rect[1] + rect[3] - 6.0),
                                None => {
                                    let pos = ev.position();
                                    (S_12 - 4.0, f32::from(pos.y) + 6.0)
                                }
                            };
                            this.fm.menu_anchor = Some(anchor);
                            this.fm.overlay = Some(FmOverlay::SidebarHostMenu);
                        }
                        cx.notify();
                    }))
                    .child(icon(LucideIcon::ChevronDown, 11.0, palette.text_subtle())),
            )
            .into_any_element()
    }

    /// 精简版主机下拉菜单：每台主机单行显示图标、名称、状态点与会话数量。
    pub(crate) fn render_sidebar_host_menu(
        &self,
        palette: &FmPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let nodes = build_host_nodes(&self.fm);
        let cur_filter = &self.fm.sidebar_host_filter;
        let total_sessions: usize = nodes.iter().map(|n| n.session_count).sum();
        let all_selected = *cur_filter == HostFilter::All;

        let mut menu = menu_surface(248.0, palette);

        menu = menu.child(
            div()
                .id("host-menu-all")
                .w_full()
                .px(px(S_8))
                .py(px(6.0))
                .rounded(px(R_8))
                .bg(if all_selected {
                    palette.selection()
                } else {
                    palette.clear().into()
                })
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_8))
                .cursor_pointer()
                .hover(|s| s.bg(palette.wash_strong()))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.select_sidebar_host_filter(HostFilter::All, cx);
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .min_w_0()
                        .child(icon(LucideIcon::LayoutGrid, 14.0, palette.text_muted()))
                        .child(
                            div()
                                .text_size(px(FS_13))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child("全部主机"),
                        )
                        .child(
                            div()
                                .text_size(px(FS_11))
                                .text_color(palette.text_subtle())
                                .child(format!("{total_sessions} 个会话")),
                        ),
                ),
        );

        menu = menu.child(div().h(px(1.0)).mx(px(S_6)).my(px(S_4)).bg(palette.line()));

        for node in nodes {
            let selected = *cur_filter == node.filter;
            let filter_for_click = node.filter.clone();
            let count_label = format!("{} 个会话", node.session_count);
            let status_dot = match node.status {
                HostConnectionStatus::Online => div()
                    .size(px(6.0))
                    .flex_none()
                    .rounded_full()
                    .bg(palette.success)
                    .into_any_element(),
                HostConnectionStatus::Connecting => {
                    animated_pulse_dot(format!("host-menu-dot-{}", node.id), 6.0, palette.warning)
                        .into_any_element()
                }
                HostConnectionStatus::Offline => div()
                    .size(px(6.0))
                    .flex_none()
                    .rounded_full()
                    .bg(palette.text_disabled())
                    .into_any_element(),
            };
            menu = menu.child(
                div()
                    .id(SharedString::from(format!("host-menu-{}", node.id)))
                    .w_full()
                    .px(px(S_8))
                    .py(px(6.0))
                    .rounded(px(R_8))
                    .bg(if selected {
                        palette.selection()
                    } else {
                        palette.clear().into()
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(S_6))
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.wash_strong()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_sidebar_host_filter(filter_for_click.clone(), cx);
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(S_6))
                            .child(match node.brand {
                                Some(os) => {
                                    arcpi_kit::components::os_icon(os, 14.0).into_any_element()
                                }
                                None => icon(LucideIcon::Globe, 13.0, palette.text_muted())
                                    .into_any_element(),
                            })
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(FS_13))
                                    .font_weight(FW_STRONG)
                                    .text_color(palette.text())
                                    .child(node.label),
                            )
                            .child(status_dot)
                            .child(
                                div()
                                    .flex_none()
                                    .whitespace_nowrap()
                                    .text_size(px(FS_11))
                                    .text_color(palette.text_subtle())
                                    .child(count_label),
                            ),
                    ),
            );
        }

        menu = menu.child(div().h(px(1.0)).mx(px(S_6)).my(px(S_4)).bg(palette.line()));
        menu = menu.child(
            div()
                .id("host-menu-manage-remote")
                .w_full()
                .px(px(S_8))
                .py(px(6.0))
                .rounded(px(R_8))
                .flex()
                .items_center()
                .gap(px(S_8))
                .text_size(px(FS_12))
                .text_color(palette.text_muted())
                .cursor_pointer()
                .hover(|s| s.bg(palette.wash_strong()).text_color(palette.text()))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.fm.settings.active = crate::fm_state::SettingsCategory::Remote;
                    this.fm.open_settings_page();
                    cx.notify();
                }))
                .child(icon(LucideIcon::Globe, 13.0, palette.text_muted()))
                .child("远程主机 · 前往设置管理"),
        );

        menu.into_any_element()
    }
}
