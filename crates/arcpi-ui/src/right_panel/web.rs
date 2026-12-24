use super::*;
use gpui::ClipboardItem;

const MAX_RECENT_LINKS: usize = 20;

/// 规范化并校验外链地址：仅允许 `http` / `https`，裸域名自动补全协议。
pub fn normalize_external_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("请输入要打开的网址".to_owned());
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("网址不能包含空白或控制字符".to_owned());
    }
    let lower = trimmed.to_ascii_lowercase();
    let candidate = if let Some((scheme, _rest)) = trimmed.split_once("://") {
        let scheme_lower = scheme.to_ascii_lowercase();
        if scheme_lower != "http" && scheme_lower != "https" {
            return Err("仅支持 http/https 链接".to_owned());
        }
        trimmed.to_owned()
    } else if trimmed.contains(':') && !trimmed.starts_with('[') {
        let host_part = trimmed.split(':').next().unwrap_or("");
        if host_part.contains('.') || host_part.eq_ignore_ascii_case("localhost") {
            let local = host_part.eq_ignore_ascii_case("localhost")
                || matches!(host_part, "127.0.0.1" | "0.0.0.0");
            if local {
                format!("http://{trimmed}")
            } else {
                format!("https://{trimmed}")
            }
        } else {
            return Err("仅支持 http/https 链接".to_owned());
        }
    } else {
        let local = lower.starts_with("localhost") || lower.starts_with("127.0.0.1");
        if local {
            format!("http://{trimmed}")
        } else {
            format!("https://{trimmed}")
        }
    };
    let (scheme, rest) = candidate
        .split_once("://")
        .ok_or_else(|| "网址格式无效".to_owned())?;
    if scheme.is_empty() || rest.is_empty() {
        return Err("网址格式无效".to_owned());
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() {
        return Err("网址缺少主机名".to_owned());
    }
    let host_only = host.split(':').next().unwrap_or(host);
    if host_only.is_empty() || host_only.starts_with('.') || host_only.ends_with('.') {
        return Err("网址主机名无效".to_owned());
    }
    if host_only
        .chars()
        .any(|c| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '[' | ']' | ':')))
    {
        return Err("网址主机名包含不支持的字符".to_owned());
    }
    if !host_only.starts_with('[') {
        for label in host_only.split('.') {
            if label.is_empty() || label.starts_with('-') || label.ends_with('-') {
                return Err("网址主机名无效".to_owned());
            }
        }
    }
    Ok(candidate)
}

impl ArcPiShell {
    /// 提交当前外链面板地址输入：规范化、记录最近打开并交给系统浏览器。
    pub(crate) fn submit_right_panel_web_url(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        if !self.fm.settings.browser_open_external {
            if let Some(tab) = self
                .fm
                .right_panel
                .tabs
                .iter_mut()
                .find(|tab| tab.id == tab_id)
            {
                tab.web_error =
                    Some("已在设置 → 浏览器中关闭“使用系统默认浏览器打开链接”".to_owned());
            }
            cx.notify();
            return;
        }
        let raw = self
            .fm
            .right_panel
            .tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .map(|tab| tab.web_input.value.clone())
            .unwrap_or_default();
        match normalize_external_url(&raw) {
            Ok(url) => {
                if let Some(tab) = self
                    .fm
                    .right_panel
                    .tabs
                    .iter_mut()
                    .find(|tab| tab.id == tab_id)
                {
                    tab.web_error = None;
                    tab.web_history.retain(|item| item != &url);
                    tab.web_history.insert(0, url.clone());
                    tab.web_history.truncate(MAX_RECENT_LINKS);
                    tab.web_input.clear();
                }
                self.open_external_url(&url, cx);
            }
            Err(err) => {
                if let Some(tab) = self
                    .fm
                    .right_panel
                    .tabs
                    .iter_mut()
                    .find(|tab| tab.id == tab_id)
                {
                    tab.web_error = Some(err);
                }
                cx.notify();
            }
        }
    }

    pub(crate) fn open_right_panel_web_link(
        &mut self,
        tab_id: u64,
        url: &str,
        cx: &mut Context<Self>,
    ) {
        if !self.fm.settings.browser_open_external {
            if let Some(tab) = self
                .fm
                .right_panel
                .tabs
                .iter_mut()
                .find(|tab| tab.id == tab_id)
            {
                tab.web_error =
                    Some("已在设置 → 浏览器中关闭“使用系统默认浏览器打开链接”".to_owned());
            }
            cx.notify();
            return;
        }
        if let Some(tab) = self
            .fm
            .right_panel
            .tabs
            .iter_mut()
            .find(|tab| tab.id == tab_id)
        {
            tab.web_error = None;
            tab.web_history.retain(|item| item != url);
            tab.web_history.insert(0, url.to_owned());
            tab.web_history.truncate(MAX_RECENT_LINKS);
        }
        self.open_external_url(url, cx);
    }
}

pub(super) fn render_web_panel(
    fm: &FmState,
    window: &Window,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let Some(tab) = fm.right_panel.active_tab() else {
        return div().into_any_element();
    };
    let tab_id = tab.id;
    let enabled = fm.settings.browser_open_external;
    let focused = tab.web_focused;
    let empty = tab.web_input.value.is_empty();
    let error = tab.web_error.clone();
    let history = tab.web_history.clone();
    tab.web_input.prepare_layout(13.0);
    let layout_paint = tab.web_input.layout_cell();
    let inner: AnyElement = if empty {
        let mut row = div().flex().items_center().gap(px(1.0));
        if focused {
            row = row.child(blinking_caret("rp-web-empty-caret", 15.0, palette.signal()));
        }
        row.child(tab.web_input.placeholder.clone())
            .into_any_element()
    } else {
        render_field_text_content(
            &tab.web_input,
            palette,
            focused && enabled,
            "rp-web-caret",
            15.0,
            13.0,
            window,
        )
        .into_any_element()
    };

    let quick_links = [
        ("本地开发服务 :3000", "http://localhost:3000"),
        ("本地开发服务 :5173", "http://localhost:5173"),
        ("本地开发服务 :8080", "http://localhost:8080"),
        ("本地开发服务 :1420", "http://localhost:1420"),
        ("GitHub", "https://github.com"),
    ];
    let link_row = |id: String,
                    label: String,
                    url: String,
                    palette: &FmPalette,
                    cx: &mut Context<ArcPiShell>| {
        let url_click = url.clone();
        let url_copy = url.clone();
        let copy_id = SharedString::from(format!("{id}-copy"));
        div()
            .id(SharedString::from(id))
            .w_full()
            .px(px(S_8))
            .py(px(S_8))
            .rounded(px(R_8))
            .border_1()
            .border_color(palette.line())
            .bg(palette.card())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(S_6))
            .when(enabled, |el| {
                el.cursor_pointer().hover(|s| s.bg(palette.wash()))
            })
            .when(!enabled, |el| el.opacity(0.55))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.open_right_panel_web_link(tab_id, &url_click, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(S_2))
                    .child(
                        div()
                            .text_size(px(FS_13))
                            .text_color(palette.text())
                            .truncate()
                            .child(label),
                    )
                    .child(
                        div()
                            .mono_font()
                            .text_size(px(FS_11))
                            .text_color(palette.text_subtle())
                            .truncate()
                            .child(url.clone()),
                    ),
            )
            .child(
                div()
                    .id(copy_id)
                    .flex_none()
                    .size(px(22.0))
                    .rounded(px(R_4))
                    .flex()
                    .items_center()
                    .justify_center()
                    .hover(|s| s.bg(palette.wash_strong()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        cx.write_to_clipboard(ClipboardItem::new_string(url_copy.clone()));
                        this.fm.toast = Some(ToastNotice {
                            message: "已复制链接".to_owned(),
                            can_undo: false,
                        });
                        cx.notify();
                    }))
                    .child(icon(LucideIcon::Copy, 12.0, palette.text_subtle())),
            )
            .into_any_element()
    };

    let quick_rows: Vec<AnyElement> = quick_links
        .iter()
        .enumerate()
        .map(|(idx, (label, url))| {
            link_row(
                format!("rp-web-link-{idx}"),
                (*label).to_owned(),
                (*url).to_owned(),
                palette,
                cx,
            )
        })
        .collect();
    let history_rows: Vec<AnyElement> = history
        .iter()
        .enumerate()
        .map(|(idx, url)| {
            link_row(
                format!("rp-web-history-{idx}"),
                url.clone(),
                url.clone(),
                palette,
                cx,
            )
        })
        .collect();

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .p(px(S_12))
        .flex()
        .flex_col()
        .gap(px(S_8))
        .child(
            div()
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child("使用系统默认浏览器打开链接（仅允许 http/https）"),
        )
        .when(!enabled, |el| {
            el.child(
                div()
                    .p(px(S_8))
                    .rounded(px(R_8))
                    .bg(palette.wash())
                    .text_size(px(FS_12))
                    .text_color(palette.text_muted())
                    .child("已在设置 → 浏览器中关闭“使用系统默认浏览器打开链接”。"),
            )
        })
        .child(
            div()
                .id(SharedString::from(format!("rp-web-input-box-{tab_id}")))
                .role(gpui::Role::TextInput)
                .aria_label("输入外链地址")
                .relative()
                .h(px(32.0))
                .w_full()
                .px(px(S_8))
                .rounded(px(R_8))
                .bg(palette.wash())
                .border_1()
                .border_color(if focused {
                    palette.signal_line()
                } else {
                    palette.line()
                })
                .flex()
                .items_center()
                .gap(px(S_6))
                .text_size(px(FS_13))
                .text_color(if empty {
                    palette.text_subtle()
                } else {
                    palette.text()
                })
                .child(icon(LucideIcon::Globe, 13.0, palette.text_subtle()))
                .child(
                    canvas(
                        move |bounds, _w, _cx| {
                            let l = f32::from(bounds.origin.x) + 8.0;
                            let t = f32::from(bounds.origin.y);
                            let w = (f32::from(bounds.size.width) - 16.0).max(0.0);
                            let h = f32::from(bounds.size.height);
                            let mut info = layout_paint.get().unwrap_or_default();
                            info.left = l;
                            info.top = t;
                            info.width = w;
                            info.height = h;
                            layout_paint.set(Some(info));
                        },
                        |_bounds, (), _w, _cx| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .child(div().flex_1().min_w_0().child(inner))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.fm.right_terminal_focused = false;
                        this.fm.chat_reply_focused = false;
                        this.fm.new_chat.focused = false;
                        this.fm.search_focused = false;
                        this.fm.settings.search_focused = false;
                        this.fm.overlay = None;
                        this.text_menu = None;
                        if let Some(tab) = this
                            .fm
                            .right_panel
                            .tabs
                            .iter_mut()
                            .find(|tab| tab.id == tab_id)
                        {
                            tab.web_focused = true;
                            tab.list_focused = false;
                            tab.file_search_focused = false;
                            tab.file_path_focused = false;
                            tab.term_search_focused = false;
                            tab.git_search_focused = false;
                            let byte = tab
                                .web_input
                                .byte_at_point(
                                    window,
                                    f32::from(ev.position.x),
                                    f32::from(ev.position.y),
                                )
                                .unwrap_or(tab.web_input.value.len());
                            if ev.click_count >= 3 {
                                tab.web_input.select_all();
                            } else if ev.click_count == 2 {
                                tab.web_input.select_word_at_byte(byte);
                            } else {
                                tab.web_input.set_caret_byte(byte, ev.modifiers.shift);
                            }
                            tab.web_input.dragging = true;
                        }
                        cx.notify();
                    }),
                )
                .when(!empty, |el| {
                    el.child(
                        div()
                            .id("rp-web-submit")
                            .px(px(S_6))
                            .py(px(S_2))
                            .rounded(px(R_4))
                            .text_size(px(FS_11))
                            .text_color(palette.text_muted())
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.wash_strong()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.submit_right_panel_web_url(tab_id, cx);
                            }))
                            .child("打开"),
                    )
                }),
        )
        .when_some(error, |el, msg| {
            el.child(
                div()
                    .px(px(S_8))
                    .py(px(S_4))
                    .rounded(px(R_8))
                    .bg(palette.wash())
                    .text_size(px(FS_12))
                    .text_color(palette.danger)
                    .child(msg),
            )
        })
        .child(
            div()
                .id("rp-web-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(S_12))
                .when(!history_rows.is_empty(), |el| {
                    el.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(FS_12))
                                    .text_color(palette.text_subtle())
                                    .child("最近打开"),
                            )
                            .child(
                                button(
                                    "rp-web-history-clear",
                                    "清空",
                                    None,
                                    ButtonVariant::Quiet,
                                    ButtonSize::Small,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        if let Some(tab) = this
                                            .fm
                                            .right_panel
                                            .tabs
                                            .iter_mut()
                                            .find(|tab| tab.id == tab_id)
                                        {
                                            tab.web_history.clear();
                                        }
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .child(div().flex().flex_col().gap(px(S_6)).children(history_rows))
                })
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child("快捷链接"),
                )
                .child(div().flex().flex_col().gap(px(S_6)).children(quick_rows)),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::normalize_external_url;

    #[test]
    fn normalize_external_url_accepts_http_and_bare_domains() {
        assert_eq!(
            normalize_external_url("example.com/docs?q=1").unwrap(),
            "https://example.com/docs?q=1"
        );
        assert_eq!(
            normalize_external_url("http://localhost:3000").unwrap(),
            "http://localhost:3000"
        );
        assert_eq!(
            normalize_external_url("localhost:5173/app").unwrap(),
            "http://localhost:5173/app"
        );
        assert_eq!(
            normalize_external_url("https://github.com/kemezeto/arcpi").unwrap(),
            "https://github.com/kemezeto/arcpi"
        );
    }

    #[test]
    fn normalize_external_url_rejects_non_http_and_invalid_hosts() {
        assert!(normalize_external_url("").is_err());
        assert!(normalize_external_url("   ").is_err());
        assert!(normalize_external_url("javascript:alert(1)").is_err());
        assert!(normalize_external_url("file:///C:/secret.txt").is_err());
        assert!(normalize_external_url("ftp://example.com").is_err());
        assert!(normalize_external_url("https://").is_err());
        assert!(normalize_external_url("https://exa mple.com").is_err());
        assert!(normalize_external_url("https://-bad.com").is_err());
    }
}
