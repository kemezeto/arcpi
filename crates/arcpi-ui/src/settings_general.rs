//! 设置页「通用」分类视图（启动、后台、悬浮球与设置数据操作）。

use gpui::{div, prelude::*, px, AnyElement, Context};

use crate::components::{button, icon, ButtonSize, ButtonVariant};
use crate::fm_state::FmState;
use crate::icons::LucideIcon;
use crate::settings_page::switch;
use crate::settings_page::{setting_row, settings_group_card};
use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, FS_13, S_12, S_20, S_6, S_8};

pub(crate) fn render_general_settings(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    div()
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
                    switch(
                        "st-startup",
                        "登录 Windows 时启动",
                        fm.settings.launch_on_startup,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.settings.launch_on_startup =
                            !this.fm.settings.launch_on_startup;
                        cx.notify();
                    })),
                ),
                setting_row(
                    LucideIcon::Bell,
                    "在通知区域显示图标",
                    None,
                    !fm.settings.show_tray_icon,
                    palette,
                    switch(
                        "st-tray",
                        "在通知区域显示图标",
                        fm.settings.show_tray_icon,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.settings.show_tray_icon = !this.fm.settings.show_tray_icon;
                        cx.notify();
                    })),
                ),
                setting_row(
                    LucideIcon::Shield,
                    "关闭窗口后继续在后台运行",
                    Some("关闭按钮/Alt+F4 时最小化到后台，并可从托盘菜单退出"),
                    !fm.settings.keep_running_in_bg,
                    palette,
                    switch(
                        "st-bg",
                        "关闭窗口后继续在后台运行",
                        fm.settings.keep_running_in_bg,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.settings.keep_running_in_bg =
                            !this.fm.settings.keep_running_in_bg;
                        cx.notify();
                    })),
                ),
                setting_row(
                    LucideIcon::Star,
                    "最小化时显示桌面悬浮球",
                    Some("最小化主窗口后在桌面右下角显示 ArcPi Logo；后台对话完成时播放提示动画"),
                    !fm.settings.show_floating_ball,
                    palette,
                    switch(
                        "st-floating-ball",
                        "最小化时显示桌面悬浮球",
                        fm.settings.show_floating_ball,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.settings.show_floating_ball =
                            !this.fm.settings.show_floating_ball;
                        cx.notify();
                    })),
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
        .into_any_element()
}
