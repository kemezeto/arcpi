//! 分段控制器、拨动开关与快捷键徽章。

use super::*;

/// Arke 分段控制器凹陷轨道（对齐 `arke-ui-src/components/segmented.rs`）。
pub fn segmented_track(palette: &FmPalette) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S_2))
        .p(px(S_2))
        .rounded(px(R_8))
        .bg(palette.segment_track())
}

/// 分段选项的无障碍名称：优先使用可见文本，其次使用图标语义标签。
fn segment_aria_label(glyph: Option<LucideIcon>, label: Option<&'static str>) -> &'static str {
    label.unwrap_or_else(|| glyph.map(icon_aria_label).unwrap_or("选项"))
}

/// Arke 分段控制器单个选项（激活项抬起并附带 `elev_thumb` 阴影，圆角 `R_8 - S_2 = 6px`）。
pub fn segment_item(
    id: impl Into<SharedString>,
    glyph: Option<LucideIcon>,
    label: Option<&'static str>,
    active: bool,
    palette: &FmPalette,
) -> Stateful<Div> {
    let fg = if active {
        palette.text()
    } else {
        palette.text_subtle()
    };
    let hover_bg = palette.wash();
    let text_hi = palette.text();
    let pad_x = if label.is_some() { S_8 } else { S_6 };

    let mut el = div()
        .id(id.into())
        .role(gpui::Role::RadioButton)
        .aria_selected(active)
        .aria_label(segment_aria_label(glyph, label))
        .h(px(H_CTL_SM))
        .px(px(pad_x))
        .rounded(px(SEGMENT_RADIUS))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(S_4))
        .text_size(px(FS_12))
        .text_color(fg)
        .cursor_pointer();

    if active {
        el = el.bg(palette.segment_thumb()).shadow(palette.elev_thumb());
    } else {
        el = el
            .hover(move |s| s.bg(hover_bg).text_color(text_hi))
            .active({
                let strong = palette.wash_strong();
                move |s| s.bg(strong)
            });
    }

    el.when_some(glyph, |el, g| {
        el.child(icon(g, 14.0, g.semantic_tint(palette).unwrap_or(fg)))
    })
    .when_some(label, |el, t| el.child(t))
}

/// 拨动开关内部实现（`40×20`，`14px` 滑块；禁用态保留视觉但不可交互）。
fn switch_view(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    on: bool,
    disabled: bool,
    palette: &FmPalette,
) -> Stateful<Div> {
    let track_bg = match (disabled, on) {
        (false, true) => palette.signal(),
        (false, false) | (true, true) => palette.wash_strong(),
        (true, false) => palette.wash(),
    };
    let thumb_bg = match (disabled, on) {
        (false, true) => palette.on_accent,
        (false, false) => palette.text_muted(),
        (true, true) => palette.text_subtle(),
        (true, false) => palette.text_disabled(),
    };
    let border_color = if disabled {
        palette.line()
    } else {
        palette.line_strong()
    };
    let mut el = div()
        .id(id.into())
        .role(gpui::Role::Switch)
        .aria_label(label.into())
        .aria_toggled(if on {
            gpui::Toggled::True
        } else {
            gpui::Toggled::False
        })
        .aria_value(if on { "开" } else { "关" })
        .w(px(SWITCH_W))
        .h(px(SWITCH_H))
        .px(px(3.0))
        .rounded(px(R_FULL))
        .flex()
        .flex_none()
        .items_center()
        .bg(track_bg)
        .when(on, |el| el.justify_end())
        .when(!on, |el| {
            el.justify_start().border_1().border_color(border_color)
        })
        .child(
            div()
                .size(px(SWITCH_THUMB))
                .rounded(px(R_FULL))
                .bg(thumb_bg),
        );
    if disabled {
        el = el
            .opacity(0.45)
            .cursor_not_allowed()
            .aria_description("已禁用");
    } else {
        el = el.cursor_pointer();
    }
    el
}

/// Arke 拨动开关（`40×20`，`14px` 滑块）。
pub fn switch(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    on: bool,
    palette: &FmPalette,
) -> Stateful<Div> {
    switch_view(id, label, on, false, palette)
}

/// 未接入真实行为的设置开关：保留视觉状态但明确禁用，避免出现“可点但无效”的死开关。
pub fn switch_disabled(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    on: bool,
    palette: &FmPalette,
) -> Stateful<Div> {
    switch_view(id, label, on, true, palette)
}

/// Arke 复选框（16px，选中显示矢量对勾；调用方挂载 `on_click`）。
pub fn checkbox(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    checked: bool,
    disabled: bool,
    palette: &FmPalette,
) -> Stateful<Div> {
    let bg = if checked {
        palette.signal()
    } else if disabled {
        palette.wash()
    } else {
        palette.clear().into()
    };
    let border = if checked {
        palette.signal()
    } else if disabled {
        palette.line()
    } else {
        palette.line_strong()
    };
    let mark = if disabled {
        palette.text_disabled()
    } else {
        palette.on_accent
    };
    let hover_border = palette.signal_line();
    let mut el = div()
        .id(id.into())
        .role(gpui::Role::CheckBox)
        .aria_label(label.into())
        .aria_toggled(if checked {
            gpui::Toggled::True
        } else {
            gpui::Toggled::False
        })
        .size(px(16.0))
        .rounded(px(R_4))
        .border_1()
        .border_color(border)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .bg(bg);
    if disabled {
        el = el
            .opacity(0.55)
            .cursor_not_allowed()
            .aria_description("已禁用");
    } else {
        el = el
            .cursor_pointer()
            .hover(move |s| s.border_color(hover_border));
    }
    if checked {
        el = el.child(check_mark(11.0, mark));
    }
    el
}

/// Arke 快捷键键帽（严格对齐 `docs/design.md`：`12px` 字号，`wash_strong` 底块，`text_muted` 文字）。
pub fn keycap(label: impl Into<SharedString>, palette: &FmPalette) -> impl IntoElement {
    div()
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(R_4))
        .bg(palette.wash_strong())
        .text_size(px(FS_12))
        .text_color(palette.text_muted())
        .child(label.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segment_aria_label_prefers_text_then_glyph_semantics() {
        assert_eq!(
            segment_aria_label(Some(LucideIcon::Sun), Some("明亮浅色")),
            "明亮浅色"
        );
        assert_eq!(
            segment_aria_label(Some(LucideIcon::Search), None),
            icon_aria_label(LucideIcon::Search)
        );
        assert_eq!(segment_aria_label(None, None), "选项");
    }

    #[test]
    fn controls_construct_with_explicit_accessible_labels() {
        let p = FmPalette::for_theme(crate::theme::KitThemeMode::Dark);
        let _ = switch("t-switch", "减少动画", true, &p);
        let _ = switch_disabled("t-switch-disabled", "自动检查更新", false, &p);
        let _ = checkbox("t-checkbox", "记住选择", true, false, &p);
        let _ = icon_button_labeled(
            "t-icon",
            LucideIcon::X,
            "关闭标签页",
            IconButtonSize::Small,
            false,
            true,
            &p,
        );
    }
}
