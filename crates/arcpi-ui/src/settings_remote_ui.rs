//! 设置页「远程控制 · Android 远程访问」卡片渲染（ADR-019 P1b）。

use gpui::{div, prelude::*, px, AnyElement, Context, SharedString};
use qrcode::{Color, QrCode};

use crate::components::{button, switch, switch_disabled, ButtonSize, ButtonVariant};
use crate::fm_state::{FmState, ToastNotice};
use crate::icons::LucideIcon;
use crate::settings_page::{setting_row_dyn, settings_group_card};
use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, FS_11, FS_12, S_16, S_20, S_6};

/// 设置页「远程控制」分类：Android 远程访问 + 本机 WSL 子系统。
pub(crate) fn render_remote_settings(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let remote = &fm.settings.remote;
    let status_desc = if !fm.settings.remote_enabled {
        "关闭状态；启用后桌面端启动端到端加密远程服务".to_owned()
    } else if remote.running {
        format!(
            "服务运行中 · 监听 {}",
            remote.listen_addr.as_deref().unwrap_or("—")
        )
    } else if let Some(error) = &remote.error {
        format!("启动失败：{error}")
    } else {
        "服务未运行".to_owned()
    };

    let lan_control = if fm.settings.remote_enabled {
        switch(
            "st-remote-lan",
            "允许局域网访问",
            fm.settings.remote_allow_lan,
            palette,
        )
        .on_click(cx.listener(|this, _, _, cx| this.toggle_remote_lan(cx)))
    } else {
        switch_disabled("st-remote-lan", "允许局域网访问", false, palette)
    };

    let pairing_desc = if let Some(link) = &remote.pairing_link {
        format!(
            "已生成一次性配对链接（5 分钟内有效）：{}",
            preview_link(link)
        )
    } else if remote.running {
        "生成一次性配对链接（arcpi://pair#…），供 Android 端扫码或粘贴完成配对".to_owned()
    } else {
        "启用远程访问后可生成一次性配对链接".to_owned()
    };

    let mut rows = vec![
        setting_row_dyn(
            LucideIcon::Radio,
            "启用 Android 远程访问".into(),
            Some(status_desc.into()),
            fm.settings.remote_enabled,
            palette,
            switch(
                "st-remote-enabled",
                "启用 Android 远程访问",
                fm.settings.remote_enabled,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_remote_access(cx))),
        ),
        setting_row_dyn(
            LucideIcon::Globe,
            "允许局域网访问".into(),
            Some(
                "关闭时仅监听 127.0.0.1（USB 调试 / 本机）；开启后监听局域网或虚拟网卡地址".into(),
            ),
            fm.settings.remote_allow_lan,
            palette,
            lan_control,
        ),
        setting_row_dyn(
            LucideIcon::RefreshCw,
            "配对 Android 设备".into(),
            Some(pairing_desc.into()),
            remote.pairing_link.is_some(),
            palette,
            button(
                "st-remote-issue-pairing",
                "生成配对链接",
                Some(LucideIcon::RefreshCw),
                ButtonVariant::Standard,
                ButtonSize::Small,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| this.issue_remote_pairing(cx))),
        ),
    ];

    if let Some(link) = remote.pairing_link.clone() {
        let link_for_copy = link.clone();
        let code = remote.pairing_code.clone().unwrap_or_default();
        let qr = qr_matrix(&link);
        rows.push(
            div()
                .w_full()
                .px(px(S_16))
                .py(px(10.0))
                .border_t_1()
                .border_color(palette.line())
                .flex()
                .flex_col()
                .items_center()
                .gap(px(S_6))
                .when_some(qr, |el, (width, modules)| {
                    el.child(render_qr_canvas(width, modules))
                })
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_muted())
                        .child(format!("配对链接（5 分钟内有效）· 短码（预留）：{code}")),
                )
                .child(
                    div()
                        .text_size(px(FS_11))
                        .text_color(palette.text_subtle())
                        .child(preview_link(&link_for_copy)),
                )
                .child(
                    button(
                        "st-remote-copy-pairing",
                        "复制配对链接",
                        Some(LucideIcon::Copy),
                        ButtonVariant::Standard,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                            link_for_copy.clone(),
                        ));
                        this.fm.toast = Some(ToastNotice {
                            message: "已复制配对链接".to_owned(),
                            can_undo: false,
                        });
                        cx.notify();
                    })),
                )
                .into_any_element(),
        );
    }

    if let Some(error) = remote.error.clone() {
        rows.push(
            div()
                .w_full()
                .px(px(S_16))
                .py(px(10.0))
                .border_t_1()
                .border_color(palette.line())
                .text_size(px(FS_12))
                .text_color(palette.danger)
                .child(error)
                .into_any_element(),
        );
    }

    let mut content = div()
        .flex()
        .flex_col()
        .gap(px(S_20))
        .child(settings_group_card(Some("Android 远程访问"), rows, palette));

    if !remote.pending_pairings.is_empty() {
        let pending_rows: Vec<AnyElement> = remote
            .pending_pairings
            .iter()
            .map(|request| {
                let reject_id = request.id.clone();
                let allow_id = request.id.clone();
                let control = div()
                    .flex()
                    .items_center()
                    .gap(px(S_6))
                    .child(
                        button(
                            format!("st-remote-reject-{}", request.id),
                            "拒绝",
                            Some(LucideIcon::X),
                            ButtonVariant::Standard,
                            ButtonSize::Small,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.confirm_remote_pairing(&reject_id, false, cx);
                        })),
                    )
                    .child(
                        button(
                            format!("st-remote-allow-{}", request.id),
                            "允许配对",
                            Some(LucideIcon::Shield),
                            ButtonVariant::Primary,
                            ButtonSize::Small,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.confirm_remote_pairing(&allow_id, true, cx);
                        })),
                    );
                setting_row_dyn(
                    LucideIcon::Shield,
                    SharedString::from(format!("设备请求配对：{}", request.device_name)),
                    Some(SharedString::from(format!(
                        "6 位校验码：{} · 请确认与手机端显示一致后允许",
                        request.verification_code
                    ))),
                    true,
                    palette,
                    control,
                )
            })
            .collect();
        content = content.child(settings_group_card(
            Some("待确认配对"),
            pending_rows,
            palette,
        ));
    }

    let mut device_rows: Vec<AnyElement> = Vec::new();
    if remote.devices.is_empty() {
        device_rows.push(
            div()
                .w_full()
                .px(px(S_16))
                .py(px(12.0))
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child("暂无已配对设备")
                .into_any_element(),
        );
    }
    for device in &remote.devices {
        let device_id = device.id.clone();
        device_rows.push(setting_row_dyn(
            LucideIcon::Radio,
            SharedString::from(device.name.clone()),
            Some(SharedString::from("已配对 · 可随时撤销")),
            false,
            palette,
            button(
                format!("st-remote-revoke-{}", device.id),
                "撤销",
                None,
                ButtonVariant::QuietDanger,
                ButtonSize::Small,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.revoke_remote_device(&device_id, cx);
            })),
        ));
    }
    content = content.child(settings_group_card(
        Some("已配对设备"),
        device_rows,
        palette,
    ));

    content
        .child(crate::settings_wsl_ui::render_wsl_settings(fm, palette, cx))
        .into_any_element()
}

fn qr_matrix(link: &str) -> Option<(usize, Vec<bool>)> {
    let code = QrCode::new(link.as_bytes()).ok()?;
    let width = code.width();
    let modules = code
        .to_colors()
        .into_iter()
        .map(|color| matches!(color, Color::Dark))
        .collect();
    Some((width, modules))
}

fn render_qr_canvas(width: usize, modules: Vec<bool>) -> AnyElement {
    gpui::canvas(
        |_bounds, _window, _cx| (),
        move |bounds, (), window, _cx| {
            let side = f32::from(bounds.size.width).min(f32::from(bounds.size.height));
            if side <= 0.0 {
                return;
            }
            let left = f32::from(bounds.origin.x) + (f32::from(bounds.size.width) - side) / 2.0;
            let top = f32::from(bounds.origin.y) + (f32::from(bounds.size.height) - side) / 2.0;
            let total_cells = (width + 8) as f32;
            let cell = side / total_cells;
            window.paint_quad(gpui::fill(
                gpui::Bounds::new(
                    gpui::point(px(left), px(top)),
                    gpui::size(px(side), px(side)),
                ),
                gpui::rgb(0xffffff),
            ));
            for (index, dark) in modules.iter().enumerate() {
                if !*dark {
                    continue;
                }
                let row = index / width;
                let col = index % width;
                let x = left + cell * (col + 4) as f32;
                let y = top + cell * (row + 4) as f32;
                window.paint_quad(gpui::fill(
                    gpui::Bounds::new(gpui::point(px(x), px(y)), gpui::size(px(cell), px(cell))),
                    gpui::rgb(0x000000),
                ));
            }
        },
    )
    .w(px(200.0))
    .h(px(200.0))
    .into_any_element()
}

fn preview_link(link: &str) -> String {
    let preview: String = link.chars().take(48).collect();
    if link.chars().count() > 48 {
        format!("{preview}…")
    } else {
        preview
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_matrix_encodes_pairing_link() {
        let link = "arcpi://pair#eyJ2ZXJzaW9uIjoxfQ";
        let (width, modules) = qr_matrix(link).expect("qr matrix");
        assert!(width >= 21);
        assert_eq!(modules.len(), width * width);
        assert!(modules.iter().any(|dark| *dark));
        assert!(modules.iter().any(|dark| !*dark));
        assert_eq!(preview_link("short"), "short");
        let long_link = format!("arcpi://pair#{}", "A".repeat(64));
        let preview = preview_link(&long_link);
        assert!(preview.ends_with('…'));
        assert!(preview.chars().count() <= 49);
    }
}
