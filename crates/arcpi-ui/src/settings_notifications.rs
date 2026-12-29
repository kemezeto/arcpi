//! 设置页「通知」分类视图（审批、完成、错误提醒与通知测试）。

use gpui::{prelude::*, AnyElement, Context};

use crate::components::{button, ButtonSize, ButtonVariant};
use crate::fm_state::FmState;
use crate::icons::LucideIcon;
use crate::settings_page::switch;
use crate::settings_page::{setting_row, settings_group_card};
use crate::shell::ArcPiShell;
use crate::theme::FmPalette;

pub(crate) fn render_notifications_settings(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    settings_group_card(
        Some("提醒策略"),
        vec![
            setting_row(
                LucideIcon::Bell,
                "审批请求提醒",
                Some("后台会话等待人工确认工具调用时发送系统通知与应用内提示"),
                !fm.settings.notify_on_approval,
                palette,
                switch(
                    "st-notify-apr",
                    "审批请求提醒",
                    fm.settings.notify_on_approval,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.fm.settings.notify_on_approval = !this.fm.settings.notify_on_approval;
                    cx.notify();
                })),
            ),
            setting_row(
                LucideIcon::Bell,
                "任务完成提醒",
                Some("后台会话完成回复时发送系统通知与应用内提示"),
                !fm.settings.notify_on_complete,
                palette,
                switch(
                    "st-notify-done",
                    "任务完成提醒",
                    fm.settings.notify_on_complete,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.fm.settings.notify_on_complete = !this.fm.settings.notify_on_complete;
                    cx.notify();
                })),
            ),
            setting_row(
                LucideIcon::Info,
                "异常与错误提醒",
                Some("会话进程意外退出或协议出错时发送系统通知"),
                !fm.settings.ext.notify_on_error,
                palette,
                switch(
                    "st-notify-err",
                    "异常与错误提醒",
                    fm.settings.ext.notify_on_error,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.fm.settings.ext.notify_on_error = !this.fm.settings.ext.notify_on_error;
                    cx.notify();
                })),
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
    .into_any_element()
}
