use gpui::{canvas, div, img, prelude::*, px, AnyElement, Context, SharedString, Window};

use crate::components::blinking_caret;
use crate::components::{
    button, card, icon, icon_button, keycap, segment_item, segmented_track, switch,
    switch_disabled, ButtonSize, ButtonVariant, IconButtonSize,
};
use crate::fm_state::{FmState, SettingsCategory, TabStripPlace};
use crate::icons::LucideIcon;
use crate::input::render_field_text_content;
use crate::shell::ArcPiShell;
use crate::theme::{
    ArkeTheme, FmPalette, FS_11, FS_12, FS_13, FS_14, FS_15, FS_24, FW_STRONG, H_ROW_SIDE,
    PAPER_GAP, R_4, R_8, R_PAPER, R_ROW, S_12, S_16, S_2, S_20, S_24, S_4, S_6, S_8,
};

pub fn category_icon(cat: SettingsCategory) -> LucideIcon {
    match cat {
        SettingsCategory::General => LucideIcon::Settings,
        SettingsCategory::Appearance => LucideIcon::Palette,
        SettingsCategory::Chat => LucideIcon::MessageSquare,
        SettingsCategory::Notifications => LucideIcon::Bell,
        SettingsCategory::Shortcuts => LucideIcon::Keyboard,
        SettingsCategory::Account => LucideIcon::User,
        SettingsCategory::Browser => LucideIcon::Globe,
        SettingsCategory::Remote => LucideIcon::Radio,
        SettingsCategory::Agents => LucideIcon::Cpu,
        SettingsCategory::ModelApi => LucideIcon::KeyRound,
        SettingsCategory::Memory => LucideIcon::Brain,
        SettingsCategory::Bots => LucideIcon::Bot,
        SettingsCategory::DevTools => LucideIcon::Wrench,
        SettingsCategory::Permissions => LucideIcon::Shield,
        SettingsCategory::Usage => LucideIcon::ChartColumn,
        SettingsCategory::Storage => LucideIcon::HardDrive,
        SettingsCategory::Updates => LucideIcon::RefreshCw,
        SettingsCategory::About => LucideIcon::Info,
    }
}

/// 完整设置页面（1:1 复刻 Arke 设置页截图：左侧 3 组导航 + 右侧卡片详情，含修改项左侧橙色指示条）。
pub fn render_settings_page(
    fm: &FmState,
    usage_state: &crate::usage_dashboard::UsageDashboardState,
    theme: ArkeTheme,
    glide: (f32, f32, f32),
    window: &Window,
    palette: FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> impl IntoElement {
    let groups: Vec<Vec<SettingsCategory>> = fm
        .settings
        .filtered_groups()
        .into_iter()
        .map(|g| {
            g.into_iter()
                .filter(|c| !c.is_placeholder())
                .collect::<Vec<_>>()
        })
        .filter(|g| !g.is_empty())
        .collect();
    let active_cat = if groups.iter().flatten().any(|c| *c == fm.settings.active) {
        fm.settings.active
    } else {
        groups
            .first()
            .and_then(|g| g.first())
            .copied()
            .unwrap_or(fm.settings.active)
    };
    let hover_bg = palette.wash();
    let text_hi = palette.text();
    let show_nav_search = fm.settings.tab_strip_place == TabStripPlace::TitleBar;
    let search_active = fm.settings.search_focused;
    let (glide_y, glide_h, glide_a) = glide;
    // 绝对定位滑块以滚动容器内边缘（padding 外沿）为原点：
    // 首个分组行顶部 = 容器 padding-top(8) + 搜索框(30) + 下边距(6) + flex gap(2)。
    let nav_search_offset = if show_nav_search {
        S_8 + 30.0 + S_6 + S_2
    } else {
        S_8
    };
    let mut flat_nav_top = nav_search_offset;
    fm.settings.search.prepare_layout(13.0);
    let search_layout_paint = fm.settings.search.layout_cell();

    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .pr(px(PAPER_GAP))
        .pb(px(PAPER_GAP))
        .child(
            div()
                .size_full()
                .rounded(px(R_PAPER))
                .bg(palette.surface())
                .border_1()
                .border_color(palette.line())
                .overflow_hidden()
                .flex()
                // 左侧设置分类导航栏（直接落在统一 paper/surface 上，仅右侧 1px hairline 分割，对齐 Arke settings_panel.rs）
                .child(
                    div()
                        .id("settings-nav-scroll")
                        .relative()
                        .w(px(208.0))
                        .h_full()
                        .flex_none()
                        .overflow_y_scroll()
                        .p(px(S_8))
                        .border_r_1()
                        .border_color(palette.line())
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                            if !*hovered {
                                this.settings_glide.clear();
                                cx.notify();
                            }
                        }))
                        .child(crate::glide_fill::render_glide_fill_layer(
                            glide_y, glide_h, glide_a, S_8, hover_bg,
                        ))
                        .when(show_nav_search, |el| {
                            let search_empty = fm.settings.search.value.is_empty();
                            el.child(
                                div()
                                    .id("settings-nav-search")
                                    .role(gpui::Role::TextInput)
                                    .aria_label("设置搜索")
                                    .relative()
                                    .h(px(30.0))
                                    .mb(px(S_6))
                                    .px(px(S_8))
                                    .rounded(px(R_8))
                                    .bg(palette.wash())
                                    .border_1()
                                    .border_color(if search_active {
                                        palette.signal_line()
                                    } else {
                                        palette.line()
                                    })
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .gap(px(S_6))
                                    .cursor_pointer()
                                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                                        if *hovered {
                                            this.settings_glide.clear();
                                            cx.notify();
                                        }
                                    }))
                                    .on_mouse_down(
                                        gpui::MouseButton::Left,
                                        cx.listener(
                                            move |this, ev: &gpui::MouseDownEvent, window, cx| {
                                                this.fm.settings.search_focused = true;
                                                this.fm.search_focused = false;
                                                this.fm.overlay = None;
                                                this.text_menu = None;
                                                let byte = this
                                                    .fm
                                                    .settings
                                                    .search
                                                    .byte_at_point(
                                                        window,
                                                        f32::from(ev.position.x),
                                                        f32::from(ev.position.y),
                                                    )
                                                    .unwrap_or(this.fm.settings.search.value.len());
                                                if ev.click_count >= 3 {
                                                    this.fm.settings.search.select_all();
                                                } else if ev.click_count == 2 {
                                                    this.fm
                                                        .settings
                                                        .search
                                                        .select_word_at_byte(byte);
                                                } else {
                                                    this.fm
                                                        .settings
                                                        .search
                                                        .set_caret_byte(byte, ev.modifiers.shift);
                                                }
                                                this.fm.settings.search.dragging = true;
                                                cx.notify();
                                            },
                                        ),
                                    )
                                    .on_mouse_down(
                                        gpui::MouseButton::Right,
                                        cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            this.fm.settings.search_focused = true;
                                            this.fm.search_focused = false;
                                            this.text_menu = Some((
                                                f32::from(ev.position.x),
                                                f32::from(ev.position.y),
                                            ));
                                            cx.notify();
                                        }),
                                    )
                                    .child(
                                        canvas(
                                            move |bounds, _w, _cx| {
                                                let l = f32::from(bounds.origin.x) + 24.0;
                                                let t = f32::from(bounds.origin.y);
                                                let w =
                                                    (f32::from(bounds.size.width) - 32.0).max(0.0);
                                                let h = f32::from(bounds.size.height);
                                                let mut info =
                                                    search_layout_paint.get().unwrap_or_default();
                                                info.left = l;
                                                info.top = t;
                                                info.width = w;
                                                info.height = h;
                                                search_layout_paint.set(Some(info));
                                            },
                                            |_bounds, (), _w, _cx| {},
                                        )
                                        .absolute()
                                        .top_0()
                                        .left_0()
                                        .size_full(),
                                    )
                                    .child(icon(LucideIcon::Search, 13.0, palette.text_subtle()))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .when(search_empty, |d| {
                                                d.flex()
                                                    .items_center()
                                                    .gap(px(1.0))
                                                    .when(search_active, |d| {
                                                        d.child(blinking_caret(
                                                            "settings-caret-empty",
                                                            14.0,
                                                            palette.signal(),
                                                        ))
                                                    })
                                                    .child(
                                                        div()
                                                            .text_size(px(FS_13))
                                                            .text_color(palette.text_subtle())
                                                            .child("查找设置"),
                                                    )
                                            })
                                            .when(!search_empty, |d| {
                                                d.child(render_field_text_content(
                                                    &fm.settings.search,
                                                    &palette,
                                                    search_active,
                                                    "settings-caret",
                                                    14.0,
                                                    13.0,
                                                    window,
                                                ))
                                            }),
                                    ),
                            )
                        })
                        .when(groups.is_empty(), |el| {
                            let row_hits = crate::settings_extras::search_settings_rows(
                                &fm.settings.search.value,
                            );
                            if row_hits.is_empty() {
                                el.child(
                                    div()
                                        .p(px(S_12))
                                        .text_size(px(FS_13))
                                        .text_color(palette.text_subtle())
                                        .child("未找到匹配的设置项"),
                                )
                            } else {
                                el.child(div().flex().flex_col().gap(px(S_4)).children(
                                    row_hits.into_iter().take(12).map(|(cat, label)| {
                                        div()
                                            .id(SharedString::from(format!(
                                                "settings-hit-{}-{label}",
                                                cat.label()
                                            )))
                                            .px(px(S_8))
                                            .py(px(S_6))
                                            .rounded(px(R_ROW))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(palette.wash()))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.fm.settings.active = cat;
                                                if cat == SettingsCategory::Storage
                                                    && this.fm.settings.storage_scan.is_none()
                                                {
                                                    this.scan_storage_now(cx);
                                                }
                                                cx.notify();
                                            }))
                                            .flex()
                                            .flex_col()
                                            .gap(px(1.0))
                                            .child(
                                                div()
                                                    .text_size(px(FS_13))
                                                    .text_color(palette.text())
                                                    .truncate()
                                                    .child(label),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(FS_12))
                                                    .text_color(palette.text_subtle())
                                                    .child(cat.label()),
                                            )
                                    }),
                                ))
                            }
                        })
                        .children(groups.into_iter().enumerate().map(|(gi, group)| {
                            if gi > 0 {
                                flat_nav_top += 11.0; // 分组线 1px + my(4)*2 + gap(2)
                            }
                            let group_rows: Vec<(SettingsCategory, f32)> = group
                                .into_iter()
                                .map(|cat| {
                                    let top = flat_nav_top;
                                    flat_nav_top += H_ROW_SIDE + S_2;
                                    (cat, top)
                                })
                                .collect();
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(S_2))
                                .when(gi > 0, |el| {
                                    el.child(
                                        div()
                                            .flex_none()
                                            .h(px(1.0))
                                            .mx(px(S_12))
                                            .my(px(S_4))
                                            .bg(palette.line()),
                                    )
                                })
                                .children(group_rows.into_iter().map(|(cat, row_top)| {
                                    let is_active = cat == active_cat;
                                    let glide_key = format!("settings-cat-{}", cat.label());
                                    div()
                                        .id(SharedString::from(glide_key.clone()))
                                        .role(gpui::Role::Button)
                                        .aria_label(cat.label())
                                        .aria_selected(is_active)
                                        .h(px(H_ROW_SIDE))
                                        .px(px(S_8))
                                        .rounded(px(R_ROW))
                                        .flex()
                                        .flex_none()
                                        .items_center()
                                        .gap(px(S_8))
                                        .bg(if is_active {
                                            palette.selection()
                                        } else {
                                            palette.clear().into()
                                        })
                                        .text_size(px(FS_14))
                                        .text_color(if is_active {
                                            palette.text()
                                        } else {
                                            palette.text_muted()
                                        })
                                        .cursor_pointer()
                                        .on_hover(cx.listener(
                                            move |this, hovered: &bool, _, cx| {
                                                if *hovered {
                                                    if is_active {
                                                        this.settings_glide.clear();
                                                    } else {
                                                        this.settings_glide.point_at(
                                                            glide_key.clone(),
                                                            row_top,
                                                            H_ROW_SIDE,
                                                        );
                                                    }
                                                    cx.notify();
                                                }
                                            },
                                        ))
                                        .when(!is_active, |el| {
                                            el.hover(move |s| s.text_color(text_hi))
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.fm.settings.active = cat;
                                            this.fm.settings.confirm_reset_all = false;
                                            this.fm.settings.confirm_delete_archived = None;
                                            if cat == SettingsCategory::Storage
                                                && this.fm.settings.storage_scan.is_none()
                                            {
                                                this.scan_storage_now(cx);
                                            }
                                            cx.notify();
                                        }))
                                        .child(
                                            div()
                                                .w(px(20.0))
                                                .flex()
                                                .flex_none()
                                                .items_center()
                                                .justify_center()
                                                .child(icon(
                                                    category_icon(cat),
                                                    15.0,
                                                    if is_active {
                                                        palette.text()
                                                    } else {
                                                        palette.text_subtle()
                                                    },
                                                )),
                                        )
                                        .child(cat.label())
                                }))
                        })),
                )
                // 右侧设置详情内容区（max_w 1000px 水平居中，对称 32px 内边距，对齐 Arke settings_panel.rs）
                .child(
                    div()
                        .id("settings-detail-scroll")
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .overflow_y_scroll()
                        .child(
                            div()
                                .w_full()
                                .px(px(32.0))
                                .pt(px(S_24))
                                .pb(px(32.0))
                                .flex()
                                .justify_center()
                                .child(
                                    div()
                                        .w_full()
                                        .max_w(px(1000.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(S_16))
                                        .child(render_page_header(fm, active_cat, &palette, cx))
                                        .child(render_category_body(
                                            fm,
                                            usage_state,
                                            active_cat,
                                            theme,
                                            &palette,
                                            cx,
                                        )),
                                ),
                        ),
                ),
        )
}

fn render_page_header(
    fm: &FmState,
    cat: SettingsCategory,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> impl IntoElement {
    let mod_count = match cat {
        SettingsCategory::General => fm.settings.general_modified_count(),
        SettingsCategory::Appearance => fm.settings.appearance_modified_count(),
        SettingsCategory::Chat => fm.settings.chat_modified_count(),
        SettingsCategory::Notifications => fm.settings.notifications_modified_count(),
        SettingsCategory::DevTools => fm.settings.devtools_modified_count(),
        _ => 0,
    };
    let reset_label = if mod_count > 0 {
        format!("重置此页（{mod_count} 项已更改）")
    } else {
        "重置此页".to_owned()
    };

    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(FS_24))
                .font_weight(FW_STRONG)
                .text_color(palette.text())
                .child(cat.label()),
        )
        .child(
            button(
                "settings-reset-page",
                reset_label,
                Some(LucideIcon::Undo2),
                ButtonVariant::Subtle,
                ButtonSize::Small,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.fm.settings.reset_category(cat);
                if cat == SettingsCategory::Remote {
                    this.remote_apply_preferences(cx);
                } else {
                    cx.notify();
                }
            })),
        )
}

fn render_category_body(
    fm: &FmState,
    usage_state: &crate::usage_dashboard::UsageDashboardState,
    cat: SettingsCategory,
    theme: ArkeTheme,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    match cat {
        SettingsCategory::General => div()
            .flex()
            .flex_col()
            .gap(px(S_20))
            .child(settings_group_card(
                None,
                vec![setting_row(
                    LucideIcon::Globe,
                    "语言",
                    None,
                    false,
                    palette,
                    div()
                        .h(px(32.0))
                        .min_w(px(148.0))
                        .px(px(S_12))
                        .rounded(px(8.0))
                        .bg(palette.card())
                        .border_1()
                        .border_color(palette.line_strong())
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_8))
                        .text_size(px(FS_13))
                        .text_color(palette.text())
                        .child("跟随系统")
                        .child(icon(LucideIcon::ChevronDown, 13.0, palette.text_subtle())),
                )],
                palette,
            ))
            .child(settings_group_card(
                Some("启动与后台"),
                vec![
                    setting_row(
                        LucideIcon::Cpu,
                        "登录 Windows 时启动",
                        Some("写入当前用户开机启动项；可通过右侧开关随时移除"),
                        fm.settings.launch_on_startup,
                        palette,
                        switch("st-startup", "登录 Windows 时启动", fm.settings.launch_on_startup, palette).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.fm.settings.launch_on_startup =
                                    !this.fm.settings.launch_on_startup;
                                cx.notify();
                            }),
                        ),
                    ),
                    setting_row(
                        LucideIcon::Bell,
                        "在通知区域显示图标",
                        None,
                        !fm.settings.show_tray_icon,
                        palette,
                        switch("st-tray", "在通知区域显示图标", fm.settings.show_tray_icon, palette).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.fm.settings.show_tray_icon = !this.fm.settings.show_tray_icon;
                                cx.notify();
                            }),
                        ),
                    ),
                    setting_row(
                        LucideIcon::Shield,
                        "关闭窗口后继续在后台运行",
                        Some("关闭按钮/Alt+F4 时最小化到后台，并可从托盘菜单退出"),
                        !fm.settings.keep_running_in_bg,
                        palette,
                        switch("st-bg", "关闭窗口后继续在后台运行", fm.settings.keep_running_in_bg, palette).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.fm.settings.keep_running_in_bg =
                                    !this.fm.settings.keep_running_in_bg;
                                cx.notify();
                            }),
                        ),
                    ),
                    setting_row(
                        LucideIcon::RefreshCw,
                        "启动时恢复上次会话",
                        Some("重新打开 ArcPi 时自动定位到退出前的对话"),
                        !fm.settings.ext.restore_last_session,
                        palette,
                        switch(
                            "st-restore-last",
                            "启动时恢复上次会话",
                            fm.settings.ext.restore_last_session,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.settings.ext.restore_last_session =
                                !this.fm.settings.ext.restore_last_session;
                            cx.notify();
                        })),
                    ),
                    setting_row(
                        LucideIcon::Info,
                        "运行中退出前确认",
                        Some("存在活跃 Agent 会话时，退出前提示确认防止误断"),
                        !fm.settings.ext.confirm_quit_while_running,
                        palette,
                        switch(
                            "st-confirm-quit",
                            "运行中退出前确认",
                            fm.settings.ext.confirm_quit_while_running,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.settings.ext.confirm_quit_while_running =
                                !this.fm.settings.ext.confirm_quit_while_running;
                            cx.notify();
                        })),
                    ),
                ],
                palette,
            ))
            .child(settings_group_card(
                Some("设置数据"),
                vec![
                    setting_row(
                        LucideIcon::RefreshCw,
                        "备份设置",
                        Some("导出/导入 %LOCALAPPDATA%\\ArcPi\\backups\\settings-export.json（不含密钥）"),
                        false,
                        palette,
                        div()
                            .flex()
                            .items_center()
                            .gap(px(S_6))
                            .child(
                                button(
                                    "st-export-settings",
                                    "导出",
                                    None,
                                    ButtonVariant::Standard,
                                    ButtonSize::Small,
                                    palette,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.export_settings_now(cx);
                                })),
                            )
                            .child(
                                button(
                                    "st-import-settings",
                                    "导入",
                                    None,
                                    ButtonVariant::Standard,
                                    ButtonSize::Small,
                                    palette,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.import_settings_now(cx);
                                })),
                            ),
                    ),
                    setting_row(
                        LucideIcon::Undo2,
                        "全部重置为默认值",
                        Some(if fm.settings.confirm_reset_all {
                            "再次点击确认重置全部已接入分类的偏好"
                        } else {
                            "恢复全部已接入分类的默认偏好"
                        }),
                        false,
                        palette,
                        div()
                            .flex()
                            .items_center()
                            .gap(px(S_6))
                            .when(fm.settings.confirm_reset_all, |el| {
                                el.child(
                                    button(
                                        "st-reset-all-cancel",
                                        "取消",
                                        None,
                                        ButtonVariant::Subtle,
                                        ButtonSize::Small,
                                        palette,
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.fm.settings.confirm_reset_all = false;
                                        cx.notify();
                                    })),
                                )
                            })
                            .child(
                                button(
                                    "st-reset-all",
                                    if fm.settings.confirm_reset_all {
                                        "确认重置"
                                    } else {
                                        "全部重置"
                                    },
                                    None,
                                    if fm.settings.confirm_reset_all {
                                        ButtonVariant::Danger
                                    } else {
                                        ButtonVariant::Standard
                                    },
                                    ButtonSize::Small,
                                    palette,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if !this.fm.settings.confirm_reset_all {
                                        this.fm.settings.confirm_reset_all = true;
                                        cx.notify();
                                        return;
                                    }
                                    this.fm.settings.confirm_reset_all = false;
                                    this.fm.settings.reset_all();
                                    this.sync_platform_settings();
                                    this.remote_apply_preferences(cx);
                                    this.fm.toast = Some(crate::fm_state::ToastNotice {
                                        message: "已将全部已接入设置恢复为默认值".to_owned(),
                                        can_undo: false,
                                    });
                                    cx.notify();
                                })),
                            ),
                    ),
                ],
                palette,
            ))
            .into_any_element(),
        SettingsCategory::Appearance => div()
            .flex()
            .flex_col()
            .gap(px(S_20))
            .child(settings_group_card(
                Some("主题与显示"),
                vec![
                    setting_row(
                        LucideIcon::Palette,
                        "界面主题",
                        Some("Arke 三套配色方案（Dark / Gray / Light）"),
                        false,
                        palette,
                        segmented_track(palette).children(ArkeTheme::ALL.into_iter().map(|t| {
                            segment_item(
                                format!("theme-opt-{}", t.label()),
                                match t {
                                    ArkeTheme::Light => Some(LucideIcon::Sun),
                                    _ => Some(LucideIcon::Moon),
                                },
                                Some(t.label()),
                                theme == t,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.set_arke_theme_pub(t, cx);
                                },
                            ))
                        })),
                    ),
                    setting_row(
                        LucideIcon::Columns2,
                        "标签栏位置",
                        Some("控制已打开的对话与设置页标签栏显示在标题栏还是独立一行"),
                        fm.settings.tab_strip_place != TabStripPlace::default(),
                        palette,
                        render_tab_strip_layout_choices(
                            "st-tab-place",
                            fm.settings.tab_strip_place,
                            palette,
                            cx,
                        ),
                    ),
                    setting_row(
                        LucideIcon::FileText,
                        "显示隐藏项目",
                        Some("快捷键 Ctrl+H 随时切换"),
                        fm.show_hidden,
                        palette,
                        switch("st-hidden", "显示隐藏项目", fm.show_hidden, palette).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.fm.show_hidden = !this.fm.show_hidden;
                                cx.notify();
                            },
                        )),
                    ),
                    setting_row(
                        LucideIcon::RefreshCw,
                        "减少动画",
                        Some("关闭面板弹簧、淡入与脉冲动画，适合低配设备或远程桌面"),
                        fm.settings.reduce_motion,
                        palette,
                        switch("st-reduce-motion", "减少动画", fm.settings.reduce_motion, palette).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.fm.settings.reduce_motion = !this.fm.settings.reduce_motion;
                                cx.notify();
                            }),
                        ),
                    ),
                    setting_row(
                        LucideIcon::Columns2,
                        "对话内容宽度",
                        Some("控制会话正文阅读区域的最大列宽"),
                        fm.settings.ext.conversation_width
                            != crate::settings_extras::ConversationWidth::default(),
                        palette,
                        segmented_track(palette).children(
                            crate::settings_extras::ConversationWidth::ALL.into_iter().map(
                                |mode| {
                                    let selected = fm.settings.ext.conversation_width == mode;
                                    segment_item(
                                        format!("st-chat-width-{}", mode.key()),
                                        None,
                                        Some(mode.label()),
                                        selected,
                                        palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.fm.settings.ext.conversation_width = mode;
                                            cx.notify();
                                        },
                                    ))
                                },
                            ),
                        ),
                    ),
                    setting_row(
                        LucideIcon::FileText,
                        "正文与代码字号",
                        Some("调节会话消息与代码块的显示密度"),
                        fm.settings.ext.font_scale
                            != crate::settings_extras::FontScalePreset::default(),
                        palette,
                        segmented_track(palette).children(
                            crate::settings_extras::FontScalePreset::ALL.into_iter().map(|preset| {
                                let selected = fm.settings.ext.font_scale == preset;
                                segment_item(
                                    format!("st-font-scale-{}", preset.key()),
                                    None,
                                    Some(preset.label()),
                                    selected,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.fm.settings.ext.font_scale = preset;
                                        cx.notify();
                                    },
                                ))
                            }),
                        ),
                    ),
                    setting_row(
                        LucideIcon::List,
                        "代码块自动换行",
                        Some("开启后长代码行自动折行，避免横向滚动"),
                        fm.settings.ext.code_block_wrap,
                        palette,
                        switch("st-code-wrap", "代码块自动换行", fm.settings.ext.code_block_wrap, palette).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.fm.settings.ext.code_block_wrap =
                                    !this.fm.settings.ext.code_block_wrap;
                                cx.notify();
                            }),
                        ),
                    ),
                    setting_row(
                        LucideIcon::ChevronUp,
                        "超长代码块默认折叠",
                        Some("超过阈值的代码输出默认收起，减少长对话滚动负担"),
                        !fm.settings.ext.code_block_collapse,
                        palette,
                        switch(
                            "st-code-collapse",
                            "超长代码块默认折叠",
                            fm.settings.ext.code_block_collapse,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.settings.ext.code_block_collapse =
                                !this.fm.settings.ext.code_block_collapse;
                            cx.notify();
                        })),
                    ),
                ],
                palette,
            ))
            .child(settings_group_card(
                Some("侧栏区块（显示 / 隐藏 / 上下重排）"),
                fm.sidebar_sections
                    .iter()
                    .enumerate()
                    .map(|(i, sec)| {
                        setting_row(
                            LucideIcon::PanelLeft,
                            sec.id.label(),
                            None,
                            !sec.visible,
                            palette,
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S_4))
                                .child(
                                    icon_button(
                                        format!("sec-up-{i}"),
                                        LucideIcon::ChevronUp,
                                        IconButtonSize::Compact,
                                        false,
                                        true,
                                        palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.fm.move_sidebar_section(i, -1);
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    icon_button(
                                        format!("sec-dn-{i}"),
                                        LucideIcon::ChevronDown,
                                        IconButtonSize::Compact,
                                        false,
                                        true,
                                        palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.fm.move_sidebar_section(i, 1);
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    switch(
                                        format!("sec-vis-{i}"),
                                        format!("侧栏区块：{}", sec.id.label()),
                                        sec.visible,
                                        palette,
                                    )
                                    .on_click(
                                        cx.listener(move |this, _, _, cx| {
                                            if let Some(s) = this.fm.sidebar_sections.get_mut(i) {
                                                s.visible = !s.visible;
                                            }
                                            cx.notify();
                                        }),
                                    ),
                                ),
                        )
                    })
                    .collect(),
                palette,
            ))
            .into_any_element(),
        SettingsCategory::Chat => div()
            .flex()
            .flex_col()
            .gap(px(S_20))
            .child(settings_group_card(
                Some("消息与流式渲染"),
                vec![
                    setting_row(
                        LucideIcon::MessageSquare,
                        "流式渲染 Markdown",
                        Some("Agent 输出时实时排版代码块与列表"),
                        !fm.settings.stream_markdown,
                        palette,
                        switch("st-stream-md", "流式渲染 Markdown", fm.settings.stream_markdown, palette).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.fm.settings.stream_markdown = !this.fm.settings.stream_markdown;
                                cx.notify();
                            }),
                        ),
                    ),
                    setting_row(
                        LucideIcon::Keyboard,
                        "Enter 直接发送消息",
                        Some("关闭后使用 Ctrl+Enter 发送，Enter 换行"),
                        !fm.settings.enter_to_send,
                        palette,
                        switch("st-enter-send", "Enter 直接发送消息", fm.settings.enter_to_send, palette).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.fm.settings.enter_to_send = !this.fm.settings.enter_to_send;
                                cx.notify();
                            }),
                        ),
                    ),
                    setting_row(
                        LucideIcon::ArrowUp,
                        "运行中发送行为",
                        Some("Agent 正在生成时再次发送消息的处理策略"),
                        fm.settings.ext.running_send_mode
                            != crate::settings_extras::RunningSendMode::default(),
                        palette,
                        segmented_track(palette).children(
                            crate::settings_extras::RunningSendMode::ALL.into_iter().map(|mode| {
                                let selected = fm.settings.ext.running_send_mode == mode;
                                segment_item(
                                    format!("st-run-send-{}", mode.key()),
                                    None,
                                    Some(mode.label()),
                                    selected,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.fm.settings.ext.running_send_mode = mode;
                                        cx.notify();
                                    },
                                ))
                            }),
                        ),
                    ),
                    setting_row(
                        LucideIcon::Undo2,
                        "停止生成时恢复草稿",
                        Some("取消或中断请求时把未完成的提示词放回输入框"),
                        !fm.settings.ext.restore_prompt_on_cancel,
                        palette,
                        switch(
                            "st-restore-prompt",
                            "停止生成时恢复草稿",
                            fm.settings.ext.restore_prompt_on_cancel,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.settings.ext.restore_prompt_on_cancel =
                                !this.fm.settings.ext.restore_prompt_on_cancel;
                            cx.notify();
                        })),
                    ),
                    setting_row(
                        LucideIcon::MessageSquare,
                        "建议下一条消息（Tab 填入）",
                        Some("回合结束后在空输入框中显示下一条消息建议，按 Tab 一键填入（Claude Code 原生支持）"),
                        !fm.settings.ext.prompt_suggestions,
                        palette,
                        switch(
                            "st-prompt-suggestions",
                            "建议下一条消息",
                            fm.settings.ext.prompt_suggestions,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.settings.ext.prompt_suggestions =
                                !this.fm.settings.ext.prompt_suggestions;
                            cx.notify();
                        })),
                    ),
                ],
                palette,
            ))
            .child(settings_group_card(
                Some("执行过程与计量显示"),
                vec![
                    setting_row(
                        LucideIcon::Brain,
                        "执行过程默认展开",
                        Some("新会话或历史回放中执行步骤卡片的初始展开状态"),
                        fm.settings.ext.trace_expand_mode
                            != crate::settings_extras::TraceExpandMode::default(),
                        palette,
                        segmented_track(palette).children(
                            crate::settings_extras::TraceExpandMode::ALL.into_iter().map(|mode| {
                                let selected = fm.settings.ext.trace_expand_mode == mode;
                                segment_item(
                                    format!("st-trace-expand-{}", mode.key()),
                                    None,
                                    Some(mode.label()),
                                    selected,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.fm.settings.ext.trace_expand_mode = mode;
                                        cx.notify();
                                    },
                                ))
                            }),
                        ),
                    ),
                    setting_row(
                        LucideIcon::ChevronUp,
                        "回合结束后自动折叠过程",
                        Some("回复完成后自动收起执行过程卡片，聚焦最终正文"),
                        fm.settings.ext.auto_collapse_after_turn,
                        palette,
                        switch(
                            "st-auto-collapse-trace",
                            "回合结束后自动折叠过程",
                            fm.settings.ext.auto_collapse_after_turn,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.settings.ext.auto_collapse_after_turn =
                                !this.fm.settings.ext.auto_collapse_after_turn;
                            cx.notify();
                        })),
                    ),
                    setting_row(
                        LucideIcon::ChartColumn,
                        "显示输出速度指示",
                        Some("在会话输入框底栏展示 tok/s 速度统计与弹窗入口"),
                        !fm.settings.ext.show_speed_indicator,
                        palette,
                        switch(
                            "st-show-speed",
                            "显示输出速度指示",
                            fm.settings.ext.show_speed_indicator,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.settings.ext.show_speed_indicator =
                                !this.fm.settings.ext.show_speed_indicator;
                            cx.notify();
                        })),
                    ),
                    setting_row(
                        LucideIcon::Info,
                        "显示上下文占用指示",
                        Some("在会话输入框底栏展示上下文占比环形指标与明细入口"),
                        !fm.settings.ext.show_context_indicator,
                        palette,
                        switch(
                            "st-show-context",
                            "显示上下文占用指示",
                            fm.settings.ext.show_context_indicator,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.settings.ext.show_context_indicator =
                                !this.fm.settings.ext.show_context_indicator;
                            cx.notify();
                        })),
                    ),
                ],
                palette,
            ))
            .into_any_element(),
        SettingsCategory::Notifications => settings_group_card(
            Some("提醒策略"),
            vec![
                setting_row(
                    LucideIcon::Bell,
                    "审批请求提醒",
                    Some("后台会话等待人工确认工具调用时发送系统通知与应用内提示"),
                    !fm.settings.notify_on_approval,
                    palette,
                    switch("st-notify-apr", "审批请求提醒", fm.settings.notify_on_approval, palette).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.fm.settings.notify_on_approval =
                                !this.fm.settings.notify_on_approval;
                            cx.notify();
                        }),
                    ),
                ),
                setting_row(
                    LucideIcon::Bell,
                    "任务完成提醒",
                    Some("后台会话完成回复时发送系统通知与应用内提示"),
                    !fm.settings.notify_on_complete,
                    palette,
                    switch("st-notify-done", "任务完成提醒", fm.settings.notify_on_complete, palette).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.fm.settings.notify_on_complete =
                                !this.fm.settings.notify_on_complete;
                            cx.notify();
                        }),
                    ),
                ),
                setting_row(
                    LucideIcon::Info,
                    "异常与错误提醒",
                    Some("会话进程意外退出或协议出错时发送系统通知"),
                    !fm.settings.ext.notify_on_error,
                    palette,
                    switch("st-notify-err", "异常与错误提醒", fm.settings.ext.notify_on_error, palette).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.fm.settings.ext.notify_on_error =
                                !this.fm.settings.ext.notify_on_error;
                            cx.notify();
                        }),
                    ),
                ),
                setting_row(
                    LucideIcon::Radio,
                    "测试通知通道",
                    Some("立即发送一条测试通知，验证 Windows 系统提醒是否正常"),
                    false,
                    palette,
                    button(
                        "st-notify-test",
                        "发送测试通知",
                        None,
                        ButtonVariant::Standard,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.send_test_notification_now(cx);
                    })),
                ),
            ],
            palette,
        )
        .into_any_element(),
        SettingsCategory::Shortcuts => settings_group_card(
            Some("全局快捷键"),
            vec![
                shortcut_row("聚焦搜索 / 查找设置", "Ctrl+F", palette),
                shortcut_row("前往位置 / 命令面板", "Ctrl+T", palette),
                shortcut_row("命令面板（直接搜索命令）", "Ctrl+Shift+P", palette),
                shortcut_row("折叠 / 展开左侧导航栏", "Ctrl+B", palette),
                shortcut_row("显示 / 隐藏隐藏项", "Ctrl+H", palette),
                shortcut_row("聚焦分屏第 1~4 栏", "Ctrl+1~4", palette),
                shortcut_row("分屏广播到全部会话", "Ctrl+Enter", palette),
                shortcut_row("刷新当前文件工作区", "F5", palette),
                shortcut_row("撤销上一操作", "Ctrl+Z", palette),
                shortcut_row("快速预览选中项", "Space", palette),
                shortcut_row("关闭浮层 / 退出输入", "Esc", palette),
            ],
            palette,
        )
        .into_any_element(),
        SettingsCategory::Permissions => settings_group_card(
            Some("默认安全策略"),
            vec![
                setting_row(
                    LucideIcon::Shield,
                    "默认审批模式",
                    Some("所有 Agent 新建配置默认 Manual 人工确认，严禁默认跳过审批"),
                    false,
                    palette,
                    keycap("Manual", palette),
                ),
                setting_row(
                    LucideIcon::KeyRound,
                    "密钥与凭据脱敏",
                    Some("禁止读取、持久化或打印任何 API Key / Token 明文"),
                    false,
                    palette,
                    keycap("已强制启用", palette),
                ),
            ],
            palette,
        )
        .into_any_element(),
        SettingsCategory::About => div()
            .flex()
            .flex_col()
            .gap(px(S_20))
            .child(
                card(palette)
                    .p(px(S_20))
                    .flex()
                    .items_center()
                    .gap(px(S_16))
                    .child(img("brand/arcpi-mark.svg").w(px(40.0)).h(px(40.0)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(S_4))
                            .child(
                                div()
                                    .text_size(px(FS_15))
                                    .font_weight(FW_STRONG)
                                    .text_color(palette.text())
                                    .child("ArcPi 工作台"),
                            )
                            .child(
                                div()
                                    .text_size(px(FS_13))
                                    .text_color(palette.text_subtle())
                                    .child("版本 0.1.0 · Rust + GPUI · Windows x64 · AGPL-3.0"),
                            ),
                    ),
            )
            .child(settings_group_card(
                Some("组件信息"),
                vec![
                    setting_row(
                        LucideIcon::Palette,
                        "图标资源",
                        Some("按需嵌入 56 个 theSVG 圆角填充 + 3 个 Lucide 回退 + 2 个 OS 品牌标 + 3 个 Agent 矢量标"),
                        false,
                        palette,
                        keycap("CC BY 4.0 / ISC", palette),
                    ),
                    setting_row(
                        LucideIcon::HardDrive,
                        "数据引擎",
                        Some("SQLite bundled（WAL 模式，本地单文件）"),
                        false,
                        palette,
                        keycap("rusqlite 0.32", palette),
                    ),
                ],
                palette,
            ))
            .into_any_element(),
        SettingsCategory::Browser => settings_group_card(
            Some("浏览器集成"),
            vec![setting_row(
                LucideIcon::Globe,
                "使用系统默认浏览器打开链接",
                Some("右侧网页标签通过系统浏览器打开 http/https 链接；关闭后禁止外部打开"),
                false,
                palette,
                switch(
                    "st-browser-external",
                    "使用系统默认浏览器打开链接",
                    fm.settings.browser_open_external,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.fm.settings.browser_open_external =
                        !this.fm.settings.browser_open_external;
                    cx.notify();
                })),
            )],
            palette,
        )
        .into_any_element(),
        SettingsCategory::Remote => crate::settings_remote_ui::render_remote_settings(fm, palette, cx),
        SettingsCategory::Agents => div()
            .flex()
            .flex_col()
            .gap(px(S_20))
            .child(settings_group_card(
                Some("已支持的编码 Agent"),
                [
                    ("Claude Code", "stream-json 结构化协议 · 默认 Manual 审批"),
                    ("Codex", "app-server --stdio JSON-RPC 2.0"),
                    ("Pi", "--mode rpc JSONL 协议"),
                ]
                .into_iter()
                .map(|(name, desc)| {
                    div()
                        .w_full()
                        .min_h(px(64.0))
                        .px(px(S_16))
                        .py(px(S_12))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_16))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S_12))
                                .child(crate::components::agent_icon(name, 18.0, palette))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(S_2))
                                        .child(
                                            div()
                                                .text_size(px(FS_14))
                                                .text_color(palette.text())
                                                .child(name),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(FS_12))
                                                .text_color(palette.text_subtle())
                                                .child(desc),
                                        ),
                                ),
                        )
                        .child(keycap("CLI", palette))
                        .into_any_element()
                })
                .collect(),
                palette,
            ))
            .child(profiles_card(fm, palette, cx))
            .into_any_element(),
        SettingsCategory::ModelApi => info_module_card(
            "模型与 API 配置",
            vec![(
                LucideIcon::KeyRound,
                "环境变量与外部 CLI 鉴权",
                "ArcPi 不保存明文 API Key，复用各 Agent CLI 原生登录态",
                keycap("安全", palette).into_any_element(),
            )],
            palette,
        ),
        SettingsCategory::Memory => settings_group_card(
            Some("上下文与记忆"),
            vec![setting_row(
                LucideIcon::Brain,
                "跨会话项目记忆（未接入）",
                Some("跨会话记忆尚未实现；当前会话上下文由各 Agent CLI 自身管理，开关暂不可用"),
                false,
                palette,
                switch_disabled(
                    "st-mem",
                    "跨会话项目记忆",
                    fm.settings.remember_memory_across_sessions,
                    palette,
                ),
            )],
            palette,
        )
        .into_any_element(),
        SettingsCategory::Bots => info_module_card(
            "本机 Bots",
            vec![(
                LucideIcon::Bot,
                "独立 Bot 入口",
                "侧栏 bot 节点保留为独立本机机器人工作区",
                keycap("待接入", palette).into_any_element(),
            )],
            palette,
        ),
        SettingsCategory::DevTools => div()
            .flex()
            .flex_col()
            .gap(px(S_20))
            .child(settings_group_card(
                Some("终端与 Git"),
                vec![
                    setting_row(
                        LucideIcon::Terminal,
                        "右侧终端 Shell",
                        Some("默认 PowerShell（优先 pwsh）；Ctrl+= / Ctrl+- / Ctrl+0 调整字号"),
                        fm.settings.terminal_shell != "powershell",
                        palette,
                        segmented_track(palette).children(
                            [("cmd", "cmd"), ("powershell", "PowerShell"), ("pwsh", "pwsh 7")]
                                .map(|(value, label)| {
                                    let selected = fm.settings.terminal_shell == value;
                                    segment_item(
                                        format!("st-term-shell-{value}"),
                                        None,
                                        Some(label),
                                        selected,
                                        palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.fm.settings.terminal_shell = value.to_owned();
                                            cx.notify();
                                        },
                                    ))
                                }),
                        ),
                    ),
                    setting_row(
                        LucideIcon::GitFork,
                        "新会话默认工作区",
                        Some("在 Git 仓库中发起新对话时默认所在的工作目录策略"),
                        fm.settings.ext.new_session_workspace
                            != crate::settings_extras::NewSessionWorkspace::default(),
                        palette,
                        segmented_track(palette).children(
                            crate::settings_extras::NewSessionWorkspace::ALL.into_iter().map(
                                |mode| {
                                    let selected = fm.settings.ext.new_session_workspace == mode;
                                    segment_item(
                                        format!("st-new-ws-{}", mode.key()),
                                        None,
                                        Some(mode.label()),
                                        selected,
                                        palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.fm.settings.ext.new_session_workspace = mode;
                                            cx.notify();
                                        },
                                    ))
                                },
                            ),
                        ),
                    ),
                    setting_row_dyn(
                        LucideIcon::GitFork,
                        "系统 Git CLI 状态".into(),
                        Some(
                            fm.settings
                                .git_cli_status
                                .as_deref()
                                .unwrap_or("尚未检测；点击右侧按钮探测本机 git 版本")
                                .to_owned()
                                .into(),
                        ),
                        false,
                        palette,
                        button(
                            "st-git-probe",
                            "检测 Git",
                            None,
                            ButtonVariant::Standard,
                            ButtonSize::Small,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.probe_git_version_now(cx);
                        })),
                    ),
                ],
                palette,
            ))
            .child(settings_group_card(
                Some("诊断"),
                vec![setting_row(
                    LucideIcon::Wrench,
                    "结构化 JSON 日志",
                    Some("写入 %LOCALAPPDATA%\\ArcPi\\logs\\arcpi.log（5MB 轮转，可通过 RUST_LOG 调整）"),
                    false,
                    palette,
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_6))
                        .child(
                            button(
                                "st-open-logs",
                                "打开目录",
                                None,
                                ButtonVariant::Standard,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_app_folder_now("logs", cx);
                            })),
                        )
                        .child(
                            button(
                                "st-copy-logs",
                                "复制路径",
                                None,
                                ButtonVariant::Subtle,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.copy_app_path_now("logs", cx);
                            })),
                        ),
                )],
                palette,
            ))
            .into_any_element(),
        SettingsCategory::Account => info_module_card(
            "本地账号",
            vec![(
                LucideIcon::User,
                "离线优先模式",
                "当前为 Windows 本地专注工作台，无需云端账号登录",
                keycap("本地", palette).into_any_element(),
            )],
            palette,
        ),
        SettingsCategory::Usage => {
            crate::usage_dashboard::render_usage_dashboard(fm, usage_state, palette, false, cx)
        }
        SettingsCategory::Storage => {
            crate::settings_storage_ui::render_storage_category(fm, palette, cx)
        }
        SettingsCategory::Updates => settings_group_card(
            Some("版本更新"),
            vec![setting_row(
                LucideIcon::Info,
                "当前版本",
                Some("当前为本地手动发布模式：重新运行安装包或新版 Release 可直接覆盖升级"),
                false,
                palette,
                keycap("v0.1.0", palette),
            )],
            palette,
        )
        .into_any_element(),
    }
}

fn info_module_card(
    heading: &'static str,
    rows: Vec<(LucideIcon, &'static str, &'static str, AnyElement)>,
    palette: &FmPalette,
) -> AnyElement {
    settings_group_card(
        Some(heading),
        rows.into_iter()
            .map(|(glyph, title, desc, trail)| {
                setting_row(glyph, title, Some(desc), false, palette, trail)
            })
            .collect(),
        palette,
    )
    .into_any_element()
}

/// 展示并管理自 SQLite `agent_profiles` 恢复的真实 Agent 模板（新增 / 编辑 / 检测 / 删除）。
fn profiles_card(fm: &FmState, palette: &FmPalette, cx: &mut Context<ArcPiShell>) -> AnyElement {
    use arcpi_contract::AgentKind;

    let active_wsl_distro = fm
        .active_project_path()
        .and_then(|path| arcpi_contract::wsl_target_for_path(&path))
        .map(|(distro, _)| distro);
    let probing_all = fm.probing_all_profiles;

    let rows: Vec<AnyElement> = fm
        .profiles
        .iter()
        .map(|profile| {
            let kind_label = match profile.kind {
                AgentKind::Claude => "Claude Code",
                AgentKind::Codex => "Codex",
                AgentKind::Pi => "Pi",
            };
            let missing_version = profile.detected_version.is_none();
            let version = profile
                .detected_version
                .clone()
                .unwrap_or_else(|| "未检测版本".to_owned());
            let desc = format!(
                "{kind_label} · 可执行文件：{} · 权限：{} · {version}",
                profile.executable,
                profile.permission_mode.as_str()
            );
            let probe_id = profile.id.clone();
            let probing = fm.probing_profile.as_ref() == Some(&profile.id)
                || fm.probing_batch_ids.contains(&profile.id);
            let install_kind = profile.kind;
            let install_id = profile.id.clone();
            let install_wsl = active_wsl_distro.clone();
            let edit_for_click = profile.clone();
            let delete_id = profile.id.clone();
            div()
                .relative()
                .w_full()
                .min_h(px(64.0))
                .px(px(S_16))
                .py(px(S_12))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_16))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_12))
                        .child(crate::components::agent_icon(
                            profile.kind.display_label(),
                            18.0,
                            palette,
                        ))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(S_2))
                                .child(
                                    div()
                                        .text_size(px(FS_14))
                                        .text_color(palette.text())
                                        .child(profile.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .child(desc),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_6))
                        .when(missing_version, |el| {
                            el.child(
                                button(
                                    format!("profile-install-{}", profile.id.as_str()),
                                    "安装",
                                    Some(LucideIcon::Terminal),
                                    ButtonVariant::Primary,
                                    ButtonSize::Small,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.open_agent_install_guide(
                                            install_kind,
                                            Some(install_id.clone()),
                                            install_wsl.clone(),
                                            cx,
                                        );
                                    },
                                )),
                            )
                        })
                        .child(
                            button(
                                format!("profile-probe-{}", profile.id.as_str()),
                                if probing { "检测中…" } else { "检测" },
                                None,
                                ButtonVariant::Standard,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.probe_profile(probe_id.clone(), cx);
                                },
                            )),
                        )
                        .child(
                            button(
                                format!("profile-edit-{}", profile.id.as_str()),
                                "编辑",
                                None,
                                ButtonVariant::Standard,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.fm.open_profile_editor(Some(&edit_for_click));
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            button(
                                format!("profile-del-{}", profile.id.as_str()),
                                "删除",
                                None,
                                ButtonVariant::QuietDanger,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.delete_profile_persisted(delete_id.clone(), cx);
                                },
                            )),
                        ),
                )
                .into_any_element()
        })
        .collect();
    div()
        .flex()
        .flex_col()
        .gap(px(S_8))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(S_6))
                .child(
                    button(
                        "profile-probe-all",
                        if probing_all {
                            "检测中…"
                        } else {
                            "全部检测"
                        },
                        Some(LucideIcon::RefreshCw),
                        ButtonVariant::Standard,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        if !this.fm.probing_all_profiles {
                            this.probe_all_profiles(cx);
                        }
                    })),
                )
                .child(
                    button(
                        "profile-add",
                        "新增模板",
                        Some(LucideIcon::Plus),
                        ButtonVariant::Standard,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.open_profile_editor(None);
                        cx.notify();
                    })),
                ),
        )
        .child(settings_group_card(
            Some("已配置的 Agent 模板"),
            rows,
            palette,
        ))
        .into_any_element()
}

fn shortcut_row(label: &'static str, key: &'static str, palette: &FmPalette) -> AnyElement {
    setting_row(
        LucideIcon::Keyboard,
        label,
        None,
        false,
        palette,
        keycap(key, palette),
    )
}

pub(crate) fn settings_group_card(
    heading: Option<&'static str>,
    rows: Vec<AnyElement>,
    palette: &FmPalette,
) -> impl IntoElement {
    let total = rows.len();
    div()
        .flex()
        .flex_col()
        .gap(px(S_8))
        .when_some(heading, |el, h| {
            el.child(
                div()
                    .text_size(px(FS_13))
                    .font_weight(FW_STRONG)
                    .text_color(palette.text_muted())
                    .child(h),
            )
        })
        .child(card(palette).overflow_hidden().flex().flex_col().children(
            rows.into_iter().enumerate().map(|(i, row)| {
                div()
                    .flex()
                    .flex_col()
                    .when(i > 0 && i < total, |el| {
                        el.child(div().h(px(1.0)).w_full().bg(palette.line()))
                    })
                    .child(row)
            }),
        ))
}

/// 单条 Arke 设置行（支持静态字符串委托至 `setting_row_dyn`）。
pub(crate) fn setting_row(
    glyph: LucideIcon,
    title: &'static str,
    desc: Option<&'static str>,
    modified: bool,
    palette: &FmPalette,
    control: impl IntoElement,
) -> AnyElement {
    setting_row_dyn(
        glyph,
        title.into(),
        desc.map(Into::into),
        modified,
        palette,
        control,
    )
}

/// 单条 Arke 设置行（支持动态文本标题与描述，`min_h = 64px`、固定 `20px` 图标列、`modified` 左侧 3px 暖橙竖条）。
pub(crate) fn setting_row_dyn(
    glyph: LucideIcon,
    title: SharedString,
    desc: Option<SharedString>,
    modified: bool,
    palette: &FmPalette,
    control: impl IntoElement,
) -> AnyElement {
    div()
        .relative()
        .w_full()
        .min_h(px(64.0))
        .px(px(S_16))
        .py(px(S_12))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_16))
        .when(modified, |el| {
            el.child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(px(3.0))
                    .bg(palette.signal()),
            )
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(S_12))
                .child(
                    div()
                        .w(px(20.0))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .child(icon(glyph, 16.0, palette.text_subtle())),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .child(
                            div()
                                .text_size(px(FS_14))
                                .text_color(palette.text())
                                .child(title),
                        )
                        .when_some(desc, |el, d| {
                            el.child(
                                div()
                                    .text_size(px(FS_12))
                                    .text_color(palette.text_subtle())
                                    .child(d),
                            )
                        }),
                ),
        )
        .child(div().flex_none().child(control))
        .into_any_element()
}

/// 缩略窗口布局预览选择器（参考 Arke 编辑布局模式：标题栏 / 独立一行）。
pub(crate) fn render_tab_strip_layout_choices(
    id_prefix: &'static str,
    current: TabStripPlace,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S_8))
        .children(TabStripPlace::ALL.into_iter().map(|place| {
            let selected = place == current;
            let bar_color = if selected {
                palette.signal()
            } else {
                palette.text_subtle()
            };
            let mini_tab = || div().w(px(16.0)).h(px(5.0)).rounded(px(2.0)).bg(bar_color);
            let preview_row = |with_tabs: bool| {
                div()
                    .w_full()
                    .h(px(10.0))
                    .px(px(4.0))
                    .border_b_1()
                    .border_color(palette.line())
                    .flex()
                    .items_center()
                    .gap(px(3.0))
                    .when(with_tabs, |el| el.child(mini_tab()).child(mini_tab()))
            };
            let miniature = div()
                .w(px(72.0))
                .h(px(42.0))
                .rounded(px(R_4))
                .border_1()
                .border_color(if selected {
                    palette.signal_line()
                } else {
                    palette.line_strong()
                })
                .bg(palette.card())
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(preview_row(place == TabStripPlace::TitleBar))
                .when(place == TabStripPlace::OwnRow, |el| {
                    el.child(preview_row(true))
                })
                .child(
                    div()
                        .flex_1()
                        .w_full()
                        .p(px(4.0))
                        .flex()
                        .gap(px(3.0))
                        .child(
                            div()
                                .w(px(14.0))
                                .h_full()
                                .rounded(px(2.0))
                                .bg(palette.wash_strong()),
                        )
                        .child(div().flex_1().h_full().rounded(px(2.0)).bg(palette.wash())),
                );

            div()
                .id(SharedString::from(format!("{id_prefix}-{}", place.label())))
                .p(px(S_6))
                .rounded(px(R_8))
                .border_1()
                .border_color(if selected {
                    palette.signal()
                } else {
                    palette.clear().into()
                })
                .when(selected, |el| el.bg(palette.signal_wash()))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(S_4))
                .cursor_pointer()
                .hover(|s| s.bg(palette.wash_strong()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.fm.set_tab_strip_place(place);
                    cx.notify();
                }))
                .child(miniature)
                .child(
                    div()
                        .text_size(px(FS_11))
                        .text_color(if selected {
                            palette.text()
                        } else {
                            palette.text_muted()
                        })
                        .child(place.label()),
                )
        }))
}
