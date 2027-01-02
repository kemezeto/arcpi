//! 设置页「远程控制 · 远程访问（手机网页 / Android）」卡片渲染（ADR-019）。

use gpui::{div, prelude::*, px, AnyElement, Context, SharedString};
use gpui_component::alert::Alert;
use gpui_component::switch::Switch;
use gpui_component::tag::Tag;
use gpui_component::{Disableable as _, Sizable as _};
use qrcode::{Color, QrCode};

use crate::components::{button, ButtonSize, ButtonVariant};
use crate::fm_state::{FmState, ToastNotice};
use crate::icons::LucideIcon;
use crate::settings_page::{setting_row_dyn, settings_group_card};
use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, UiFont as _, FS_11, FS_12, R_8, R_FULL, S_12, S_16, S_20, S_6, S_8};

/// 设置页「远程控制」分类：Android 远程访问 + 本机 WSL 子系统。
pub(crate) fn render_remote_settings(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let remote = &fm.settings.remote;
    let status_desc: Option<SharedString> = if !fm.settings.remote_enabled {
        None
    } else if remote.running {
        Some(
            format!(
                "服务运行中 · 监听 {}",
                remote.listen_addr.as_deref().unwrap_or("—")
            )
            .into(),
        )
    } else if let Some(error) = &remote.error {
        Some(format!("启动失败：{error}").into())
    } else {
        Some("服务未运行".into())
    };

    let lan_control = Switch::new("st-remote-lan")
        .small()
        .checked(fm.settings.remote_allow_lan)
        .disabled(!fm.settings.remote_enabled)
        .accessibility_label("允许局域网访问")
        .on_click(cx.listener(|this, _checked: &bool, _, cx| this.toggle_remote_lan(cx)));

    let web_url = remote
        .pairing_link
        .as_deref()
        .and_then(|link| derive_web_pairing_url(link, remote.listen_addr.as_deref()));

    let pairing_desc: Option<SharedString> = web_url
        .as_ref()
        .map(|url| format!("扫码或打开网页即用（5 分钟内有效）：{}", preview_link(url)).into());

    let cur_port = fm.settings.remote_port;
    let dec_port = cur_port.saturating_sub(1);
    let inc_port = cur_port.saturating_add(1);
    let port_presets: &[(u16, &str)] = &[
        (4567, "4567 默认"),
        (8443, "8443"),
        (9567, "9567"),
        (14567, "14567"),
    ];
    let port_controls = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(S_6))
        .children(port_presets.iter().map(|&(port, label)| {
            let active = cur_port == port;
            let wash = palette.wash();
            let text_hi = palette.text();
            div()
                .id(SharedString::from(format!("st-remote-port-{port}")))
                .h(px(24.0))
                .px(px(S_8))
                .rounded(px(R_8))
                .border_1()
                .border_color(if active {
                    palette.here_line()
                } else {
                    palette.line()
                })
                .bg(if active {
                    palette.here_fill()
                } else {
                    palette.card()
                })
                .flex()
                .items_center()
                .ui_font()
                .text_size(px(FS_11))
                .text_color(if active {
                    palette.text()
                } else {
                    palette.text_muted()
                })
                .cursor_pointer()
                .when(!active, |el| {
                    el.hover(move |s| s.bg(wash).text_color(text_hi))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_remote_port(port, cx);
                }))
                .child(label)
        }))
        .child(
            button(
                "st-remote-port-dec",
                "-1",
                None,
                ButtonVariant::Standard,
                ButtonSize::Small,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if dec_port >= 1024 {
                    this.set_remote_port(dec_port, cx);
                }
            })),
        )
        .child(
            button(
                "st-remote-port-inc",
                "+1",
                None,
                ButtonVariant::Standard,
                ButtonSize::Small,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if inc_port >= 1024 && cur_port < u16::MAX {
                    this.set_remote_port(inc_port, cx);
                }
            })),
        );

    let mut rows = vec![
        setting_row_dyn(
            LucideIcon::Radio,
            "启用远程访问（手机网页 / Android）".into(),
            status_desc,
            fm.settings.remote_enabled,
            palette,
            Switch::new("st-remote-enabled")
                .small()
                .checked(fm.settings.remote_enabled)
                .accessibility_label("启用远程访问（手机网页 / Android）")
                .on_click(
                    cx.listener(|this, _checked: &bool, _, cx| this.toggle_remote_access(cx)),
                ),
        ),
        setting_row_dyn(
            LucideIcon::Globe,
            "允许局域网访问".into(),
            None,
            fm.settings.remote_allow_lan,
            palette,
            lan_control,
        ),
        setting_row_dyn(
            LucideIcon::Settings,
            "监听端口".into(),
            Some(SharedString::from(format!("当前端口：{cur_port}"))),
            cur_port != 4567,
            palette,
            port_controls,
        ),
    ];

    if fm.settings.remote_enabled && fm.settings.remote_allow_lan {
        let current_bind = remote.bind_ip.clone();
        let mut ip_options: Vec<(Option<String>, String)> = vec![(None, "全部网卡".to_owned())];
        for ip in &remote.available_ips {
            let tag = classify_ip_label(ip);
            ip_options.push((Some(ip.clone()), format!("{tag} · {ip}")));
        }
        let wash = palette.wash();
        let text_hi = palette.text();
        rows.push(
            div()
                .w_full()
                .px(px(S_16))
                .py(px(10.0))
                .border_t_1()
                .border_color(palette.line())
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_muted())
                        .child("监听网卡地址（仅限 Tailscale 或指定局域网网段）"),
                )
                .child(
                    div().w_full().flex().flex_wrap().gap(px(S_6)).children(
                        ip_options
                            .into_iter()
                            .enumerate()
                            .map(|(idx, (opt, label))| {
                                let active = current_bind == opt;
                                let pick = opt.clone();
                                div()
                                    .id(SharedString::from(format!("st-remote-bind-{idx}")))
                                    .h(px(26.0))
                                    .px(px(S_8))
                                    .rounded(px(R_8))
                                    .border_1()
                                    .border_color(if active {
                                        palette.here_line()
                                    } else {
                                        palette.line()
                                    })
                                    .bg(if active {
                                        palette.here_fill()
                                    } else {
                                        palette.card()
                                    })
                                    .flex()
                                    .items_center()
                                    .ui_font()
                                    .text_size(px(FS_11))
                                    .text_color(if active {
                                        palette.text()
                                    } else {
                                        palette.text_muted()
                                    })
                                    .cursor_pointer()
                                    .when(!active, |el| {
                                        el.hover(move |s| s.bg(wash).text_color(text_hi))
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_remote_bind_ip(pick.clone(), cx);
                                    }))
                                    .child(label)
                            }),
                    ),
                )
                .into_any_element(),
        );
    }

    rows.push(setting_row_dyn(
        LucideIcon::RefreshCw,
        "配对新设备".into(),
        if remote.pairing_link.is_some() {
            pairing_desc
        } else {
            None
        },
        remote.pairing_link.is_some(),
        palette,
        button(
            "st-remote-issue-pairing",
            "生成二维码",
            Some(LucideIcon::RefreshCw),
            ButtonVariant::Standard,
            ButtonSize::Small,
            palette,
        )
        .on_click(cx.listener(|this, _, _, cx| this.issue_remote_pairing(cx))),
    ));

    let relay_web_url = remote.relay_url.as_deref().and_then(|r_url| {
        remote.pairing_link.as_deref().and_then(|link| {
            derive_relay_web_pairing_url(r_url, link, fm.settings.remote_relay_key.as_deref())
        })
    });
    if let Some(link) = remote.pairing_link.clone() {
        let qr_content = relay_web_url
            .clone()
            .or_else(|| web_url.clone())
            .unwrap_or_else(|| link.clone());
        let web_for_copy = web_url.clone().unwrap_or_else(|| link.clone());
        let relay_for_copy = relay_web_url.clone();
        let link_for_copy = link.clone();
        let code = remote.pairing_code.clone().unwrap_or_default();
        let qr = qr_matrix_cached(&qr_content);
        let tip_text = if relay_web_url.is_some() {
            "二维码已指向自托管中继，手机在 4G/5G/任意网络扫码即可加密连接（# 后的密钥不会发给中继）"
        } else if fm.settings.remote_allow_lan {
            "手机连接同一 Wi-Fi / Tailscale 后扫码即可打开（# 后的密钥不会发给任何服务器）"
        } else {
            "当前仅监听本机：可复制网页链接在本机浏览器体验，手机扫码请先开启「允许局域网访问」"
        };
        let countdown_text = format_pairing_countdown(remote.pairing_expires_at_ms);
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
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .child(
                            div()
                                .ui_font()
                                .text_size(px(FS_12))
                                .text_color(palette.text())
                                .child(format!("短码：{code}")),
                        )
                        .child(Tag::warning().small().rounded_full().child(countdown_text)),
                )
                .child(
                    div()
                        .text_size(px(FS_11))
                        .text_color(palette.text_subtle())
                        .child(tip_text),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_6))
                        .when_some(relay_for_copy, |el, r_link| {
                            el.child(
                                button(
                                    "st-remote-copy-relay-pairing",
                                    "复制中继链接",
                                    Some(LucideIcon::Globe),
                                    ButtonVariant::Primary,
                                    ButtonSize::Small,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                            r_link.clone(),
                                        ));
                                        this.fm.toast = Some(ToastNotice {
                                            message: "已复制中继网页配对链接".to_owned(),
                                            can_undo: false,
                                        });
                                        cx.notify();
                                    },
                                )),
                            )
                        })
                        .child(
                            button(
                                "st-remote-copy-web-pairing",
                                "复制局域网链接",
                                Some(LucideIcon::Copy),
                                ButtonVariant::Standard,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        web_for_copy.clone(),
                                    ));
                                    this.fm.toast = Some(ToastNotice {
                                        message: "已复制网页配对链接".to_owned(),
                                        can_undo: false,
                                    });
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            button(
                                "st-remote-copy-pairing",
                                "复制 Android 链接",
                                Some(LucideIcon::Copy),
                                ButtonVariant::Standard,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        link_for_copy.clone(),
                                    ));
                                    this.fm.toast = Some(ToastNotice {
                                        message: "已复制 Android 配对链接".to_owned(),
                                        can_undo: false,
                                    });
                                    cx.notify();
                                },
                            )),
                        ),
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
                .child(Alert::error("st-remote-error", error).xsmall())
                .into_any_element(),
        );
    }

    let mut content = div()
        .flex()
        .flex_col()
        .gap(px(S_20))
        .child(settings_group_card(Some("远程访问"), rows, palette));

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
    let now_ms = current_unix_ms();
    for device in &remote.devices {
        let device_id = device.id.clone();
        let dot_color = if device.online {
            palette.success
        } else {
            palette.text_subtle()
        };
        let status_line = format_device_status(device, now_ms);
        let right_controls = div()
            .flex()
            .items_center()
            .gap(px(S_8))
            .when(device.online, |el| {
                let label = match device.transport.as_deref() {
                    Some(t) => format!("在线 · {t}"),
                    None => "在线".to_owned(),
                };
                el.child(Tag::success().small().rounded_full().child(label))
            })
            .child(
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
            );
        device_rows.push(
            div()
                .w_full()
                .px(px(S_16))
                .py(px(S_12))
                .border_t_1()
                .border_color(palette.line())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_12))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .child(
                            div()
                                .size(px(8.0))
                                .flex_none()
                                .rounded(px(R_FULL))
                                .bg(dot_color),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text())
                                        .truncate()
                                        .child(device.name.clone()),
                                )
                                .child(
                                    div()
                                        .ui_font()
                                        .text_size(px(FS_11))
                                        .text_color(palette.text_subtle())
                                        .child(status_line),
                                ),
                        ),
                )
                .child(right_controls)
                .into_any_element(),
        );
    }
    let online_count = remote.devices.iter().filter(|d| d.online).count();
    if !remote.devices.is_empty() {
        device_rows.insert(
            0,
            div()
                .w_full()
                .px(px(S_16))
                .py(px(8.0))
                .flex()
                .items_center()
                .gap(px(S_6))
                .child(
                    Tag::secondary()
                        .small()
                        .rounded_full()
                        .child(format!("共 {} 台", remote.devices.len())),
                )
                .when(online_count > 0, |el| {
                    el.child(
                        Tag::success()
                            .small()
                            .rounded_full()
                            .child(format!("{online_count} 台在线")),
                    )
                })
                .into_any_element(),
        );
    }
    content = content.child(settings_group_card(
        Some("已配对设备"),
        device_rows,
        palette,
    ));

    let fp_label = if remote.host_key_fingerprint.is_empty() {
        "尚未加载".to_owned()
    } else if remote.confirm_reset_identity {
        format!(
            "当前指纹：{} · 重置后所有设备需重新配对",
            remote.host_key_fingerprint
        )
    } else {
        format!("当前指纹：{}", remote.host_key_fingerprint)
    };
    let identity_control = if remote.confirm_reset_identity {
        div()
            .flex()
            .items_center()
            .gap(px(S_6))
            .child(
                button(
                    "st-remote-reset-cancel",
                    "取消",
                    None,
                    ButtonVariant::Standard,
                    ButtonSize::Small,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| this.cancel_reset_remote_identity(cx))),
            )
            .child(
                button(
                    "st-remote-reset-confirm",
                    "确认重置",
                    Some(LucideIcon::Shield),
                    ButtonVariant::QuietDanger,
                    ButtonSize::Small,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| this.reset_remote_identity(cx))),
            )
            .into_any_element()
    } else {
        button(
            "st-remote-reset-identity",
            "重置主机身份",
            Some(LucideIcon::RefreshCw),
            ButtonVariant::QuietDanger,
            ButtonSize::Small,
            palette,
        )
        .on_click(cx.listener(|this, _, _, cx| this.reset_remote_identity(cx)))
        .into_any_element()
    };
    content = content.child(settings_group_card(
        Some("安全与主机身份"),
        vec![setting_row_dyn(
            LucideIcon::Shield,
            "主机 Noise 身份密钥".into(),
            Some(fp_label.into()),
            remote.confirm_reset_identity,
            palette,
            identity_control,
        )],
        palette,
    ));

    let relay_badge = match (&remote.relay_url, remote.relay_connected) {
        (Some(_), true) => Tag::success().small().rounded_full().child("已连接中继"),
        (Some(_), false) => Tag::warning().small().rounded_full().child("重连中"),
        (None, _) => Tag::secondary().small().rounded_full().child("未配置"),
    };
    let relay_desc: Option<SharedString> = match (&remote.relay_url, &remote.relay_error) {
        (Some(url), Some(err)) if !remote.relay_connected => {
            Some(format!("地址：{url} · 连接异常：{err}").into())
        }
        (Some(url), _) => Some(format!("地址：{url}").into()),
        (None, _) => None,
    };
    let relay_controls = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(S_6))
        .child(relay_badge)
        .child(
            button(
                "st-remote-relay-paste",
                "粘贴并连接",
                Some(LucideIcon::Globe),
                ButtonVariant::Primary,
                ButtonSize::Small,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| this.apply_remote_relay_from_clipboard(cx))),
        )
        .when(remote.relay_url.is_some(), |el| {
            el.child(
                button(
                    "st-remote-relay-check",
                    "测试",
                    Some(LucideIcon::RefreshCw),
                    ButtonVariant::Standard,
                    ButtonSize::Small,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| this.check_remote_relay(cx))),
            )
            .child(
                button(
                    "st-remote-relay-clear",
                    "停用",
                    Some(LucideIcon::X),
                    ButtonVariant::QuietDanger,
                    ButtonSize::Small,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| this.clear_remote_relay(cx))),
            )
        });
    let relay_rows = vec![
        setting_row_dyn(
            LucideIcon::Globe,
            "中继服务器（无账号）".into(),
            relay_desc,
            remote.relay_connected,
            palette,
            relay_controls,
        ),
        setting_row_dyn(
            LucideIcon::Terminal,
            "快速自建中继命令".into(),
            None,
            false,
            palette,
            button(
                "st-remote-relay-copy-cmd",
                "复制命令",
                Some(LucideIcon::Copy),
                ButtonVariant::Standard,
                ButtonSize::Small,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                    "arcpi-relay --listen 0.0.0.0:4568 --access-key change-me".to_owned(),
                ));
                this.fm.toast = Some(ToastNotice {
                    message: "已复制 arcpi-relay 启动命令（请替换密钥）".to_owned(),
                    can_undo: false,
                });
                cx.notify();
            })),
        ),
    ];
    content = content.child(settings_group_card(
        Some("自托管加密中继（跨网穿透）"),
        relay_rows,
        palette,
    ));

    let mut peer_rows = vec![setting_row_dyn(
        LucideIcon::Globe,
        "连接其他 ArcPi 主机".into(),
        None,
        false,
        palette,
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(S_6))
            .child(
                button(
                    "st-remote-wsl-hostd",
                    "一键连接本机 WSL 宿主",
                    Some(LucideIcon::Terminal),
                    ButtonVariant::Standard,
                    ButtonSize::Small,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| this.connect_local_wsl_hostd(cx))),
            )
            .child(
                button(
                    "st-remote-peer-pair",
                    "粘贴配对链接并连接",
                    Some(LucideIcon::Plus),
                    ButtonVariant::Primary,
                    ButtonSize::Small,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| this.pair_remote_peer_from_clipboard(cx))),
            ),
    )];
    for peer in &fm.remote_peers {
        let host_id_refresh = peer.record.host_id.clone();
        let host_id_conn = peer.record.host_id.clone();
        let host_id_disc = peer.record.host_id.clone();
        let host_id_rm = peer.record.host_id.clone();
        let os_label = match peer.record.os.trim() {
            "macos" => "macOS",
            "windows" => "Windows",
            "linux" => "Linux",
            other if !other.is_empty() => other,
            _ => "远程主机",
        };
        let addr_label = peer
            .connected_addr
            .as_deref()
            .or_else(|| peer.record.addresses.first().map(String::as_str))
            .unwrap_or("—");
        let desc = match (&peer.status, peer.last_error.as_deref()) {
            (arcpi_host::RemotePeerStatus::Online, _) => format!(
                "{os_label} · {addr_label} · {} 个项目 · {} 个会话",
                peer.spaces.len(),
                peer.sessions.len()
            ),
            (arcpi_host::RemotePeerStatus::Connecting, _) => {
                format!("{os_label} · 正在连接 {addr_label}…")
            }
            (arcpi_host::RemotePeerStatus::Offline, Some(err)) => {
                format!("{os_label} · {addr_label} · {err}")
            }
            (arcpi_host::RemotePeerStatus::Offline, None) => {
                format!("{os_label} · {addr_label} · 未连接")
            }
        };
        let (status_badge, is_online) = match peer.status {
            arcpi_host::RemotePeerStatus::Online => (Tag::success().small().child("在线"), true),
            arcpi_host::RemotePeerStatus::Connecting => {
                (Tag::warning().small().child("连接中"), false)
            }
            arcpi_host::RemotePeerStatus::Offline => {
                (Tag::secondary().small().child("离线"), false)
            }
        };
        let controls = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(S_6))
            .child(status_badge)
            .when(is_online, |el| {
                el.child(
                    button(
                        SharedString::from(format!("st-peer-refresh-{}", peer.record.host_id)),
                        "刷新",
                        Some(LucideIcon::RefreshCw),
                        ButtonVariant::Standard,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.refresh_remote_peer(&host_id_refresh, cx);
                    })),
                )
                .child(
                    button(
                        SharedString::from(format!("st-peer-disc-{}", peer.record.host_id)),
                        "断开",
                        None,
                        ButtonVariant::Standard,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.disconnect_remote_peer(&host_id_disc, cx);
                    })),
                )
            })
            .when(
                !is_online && peer.status != arcpi_host::RemotePeerStatus::Connecting,
                |el| {
                    el.child(
                        button(
                            SharedString::from(format!("st-peer-conn-{}", peer.record.host_id)),
                            "重连",
                            Some(LucideIcon::RefreshCw),
                            ButtonVariant::Standard,
                            ButtonSize::Small,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.connect_remote_peer(&host_id_conn, cx);
                        })),
                    )
                },
            )
            .child(
                button(
                    SharedString::from(format!("st-peer-rm-{}", peer.record.host_id)),
                    "删除",
                    Some(LucideIcon::Trash),
                    ButtonVariant::QuietDanger,
                    ButtonSize::Small,
                    palette,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.remove_remote_peer(&host_id_rm, cx);
                })),
            );
        peer_rows.push(setting_row_dyn(
            LucideIcon::HardDrive,
            peer.record.name.clone().into(),
            Some(desc.into()),
            is_online,
            palette,
            controls,
        ));
    }
    content = content.child(settings_group_card(
        Some("已连接的远程主机（主控端）"),
        peer_rows,
        palette,
    ));

    content
        .child(crate::settings_wsl_ui::render_wsl_settings(fm, palette, cx))
        .into_any_element()
}

type QrMatrix = (usize, Vec<bool>);

fn qr_matrix_cached(link: &str) -> Option<QrMatrix> {
    thread_local! {
        static QR_CACHE: std::cell::RefCell<Option<(String, Option<QrMatrix>)>> =
            const { std::cell::RefCell::new(None) };
    }
    QR_CACHE.with(|cache| {
        if let Some((cached_link, cached_matrix)) = cache.borrow().as_ref() {
            if cached_link == link {
                return cached_matrix.clone();
            }
        }
        let matrix = qr_matrix(link);
        *cache.borrow_mut() = Some((link.to_owned(), matrix.clone()));
        matrix
    })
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

fn decode_base64url(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a' + 26) as u32,
            b'0'..=b'9' => (b - b'0' + 52) as u32,
            b'-' => 62,
            b'_' => 63,
            b'=' => continue,
            _ => return None,
        };
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

fn derive_relay_web_pairing_url(
    relay_url: &str,
    arcpi_link: &str,
    relay_key: Option<&str>,
) -> Option<String> {
    let b64 = arcpi_link.strip_prefix("arcpi://pair#")?.trim();
    if b64.is_empty() {
        return None;
    }
    let origin = relay_url.trim().trim_end_matches('/');
    if origin.is_empty() {
        return None;
    }
    match relay_key.map(str::trim).filter(|k| !k.is_empty()) {
        Some(key) => Some(format!("{origin}/?key={key}#pair={b64}")),
        None => Some(format!("{origin}/#pair={b64}")),
    }
}

fn derive_web_pairing_url(arcpi_link: &str, listen_addr: Option<&str>) -> Option<String> {
    let b64 = arcpi_link.strip_prefix("arcpi://pair#")?.trim();
    if b64.is_empty() {
        return None;
    }
    let decoded = decode_base64url(b64)?;
    let json: serde_json::Value = serde_json::from_slice(&decoded).ok()?;
    let addr = json
        .get("addresses")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|v| v.as_str())
        .or(listen_addr)
        .unwrap_or("127.0.0.1:4567");
    let normalized = if addr.starts_with("0.0.0.0:") {
        addr.replacen("0.0.0.0:", "127.0.0.1:", 1)
    } else {
        addr.to_owned()
    };
    Some(format!("http://{normalized}/#pair={b64}"))
}

fn current_unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn classify_ip_label(ip: &str) -> &'static str {
    let Ok(addr) = ip.parse::<std::net::Ipv4Addr>() else {
        return "IP";
    };
    let oct = addr.octets();
    if oct[0] == 100 && (64..=127).contains(&oct[1]) {
        "Tailscale"
    } else if oct[0] == 192 && oct[1] == 168
        || oct[0] == 10
        || (oct[0] == 172 && (16..=31).contains(&oct[1]))
    {
        "局域网"
    } else {
        "网卡"
    }
}

fn format_pairing_countdown(expires_at_ms: Option<i64>) -> String {
    let Some(exp) = expires_at_ms else {
        return "5 分钟内有效".to_owned();
    };
    let rem_s = ((exp - current_unix_ms()).max(0)) / 1000;
    let m = rem_s / 60;
    let s = rem_s % 60;
    if rem_s == 0 {
        "即将过期".to_owned()
    } else if m > 0 {
        format!("剩余 {m} 分 {s:02} 秒")
    } else {
        format!("剩余 {s} 秒")
    }
}

fn format_device_status(device: &crate::remote_ui::RemoteDeviceUi, now_ms: i64) -> String {
    if device.online {
        return "实时加密连接中 · 可随时撤销".to_owned();
    }
    if let Some(seen) = device.last_seen_ms {
        let diff_s = ((now_ms - seen).max(0)) / 1000;
        let ago = if diff_s < 60 {
            format!("{diff_s} 秒前")
        } else if diff_s < 3600 {
            format!("{} 分钟前", diff_s / 60)
        } else {
            format!("{} 小时前", diff_s / 3600)
        };
        return format!("离线 · 最近活跃 {ago}");
    }
    "离线 · 尚未在本次运行中连接".to_owned()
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

    #[test]
    fn web_pairing_url_extracts_first_address_and_preserves_fragment() {
        // {"version":1,"addresses":["192.168.1.42:4567"]}
        const B64: &str = "eyJ2ZXJzaW9uIjoxLCJhZGRyZXNzZXMiOlsiMTkyLjE2OC4xLjQyOjQ1NjciXX0";
        let link = format!("arcpi://pair#{B64}");
        assert_eq!(
            derive_web_pairing_url(&link, Some("0.0.0.0:4567")).as_deref(),
            Some(format!("http://192.168.1.42:4567/#pair={B64}").as_str())
        );
    }
}
