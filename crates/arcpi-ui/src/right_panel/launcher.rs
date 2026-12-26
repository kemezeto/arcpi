use super::*;

struct LauncherSpec {
    suffix: &'static str,
    glyph: LucideIcon,
    label: &'static str,
    shortcut: &'static str,
    target: RightPanelMode,
    separator_before: bool,
}

const LAUNCHER_ITEMS: &[LauncherSpec] = &[
    LauncherSpec {
        suffix: "term",
        glyph: LucideIcon::Terminal,
        label: "终端",
        shortcut: "T",
        target: RightPanelMode::Terminal,
        separator_before: false,
    },
    LauncherSpec {
        suffix: "web",
        glyph: LucideIcon::Globe,
        label: "外链",
        shortcut: "P",
        target: RightPanelMode::Web,
        separator_before: false,
    },
    LauncherSpec {
        suffix: "files",
        glyph: LucideIcon::Folder,
        label: "文件",
        shortcut: "F",
        target: RightPanelMode::Files,
        separator_before: true,
    },
    LauncherSpec {
        suffix: "git",
        glyph: LucideIcon::GitFork,
        label: "Git",
        shortcut: "G",
        target: RightPanelMode::Git,
        separator_before: false,
    },
    LauncherSpec {
        suffix: "requests",
        glyph: LucideIcon::ChartColumn,
        label: "请求",
        shortcut: "R",
        target: RightPanelMode::Requests,
        separator_before: false,
    },
];

fn launcher_row(
    id: SharedString,
    spec: &LauncherSpec,
    compact: bool,
    glide: Option<(SidebarRectProbe, SidebarRectProbe)>,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let fg = palette.text();
    let icon_fg = palette.text_muted();
    let target = spec.target;
    let glide_key = format!("rp-launch-{}", spec.suffix);
    let mut row = div()
        .id(id)
        .role(gpui::Role::MenuItem)
        .aria_label(format!("打开{}", spec.label))
        .w_full()
        .h(px(if compact { 30.0 } else { 36.0 }))
        .px(px(if compact { S_8 } else { S_12 }))
        .rounded(px(R_8))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_8))
        .text_size(px(if compact { FS_13 } else { FS_14 }))
        .text_color(fg)
        .cursor_pointer();
    if let Some((probe, root)) = glide {
        let probe_draw = probe.clone();
        row = row
            .relative()
            .child(ArcPiShell::right_panel_probe_canvas(probe_draw))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    if let (Some(r), Some(rt)) = (probe.get(), root.get()) {
                        this.right_panel_glide
                            .point_at(glide_key.clone(), r[1] - rt[1], r[3]);
                    }
                    cx.notify();
                }
            }));
    } else {
        row = row.hover(|s| s.bg(palette.wash()));
    }
    row.on_click(cx.listener(move |this, _, _, cx| {
        this.open_right_panel_launcher_mode(target, cx);
    }))
    .child(
        div()
            .flex()
            .items_center()
            .gap(px(if compact { S_8 } else { S_12 }))
            .child(icon(spec.glyph, if compact { 14.0 } else { 15.0 }, icon_fg))
            .child(spec.label),
    )
    .child(keycap(spec.shortcut, palette))
    .into_any_element()
}

fn launcher_items_column(
    shell: Option<(&ArcPiShell, &SidebarRectProbe)>,
    id_prefix: &'static str,
    compact: bool,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let mut column = div().w_full().flex().flex_col().gap(px(S_2));
    for spec in LAUNCHER_ITEMS {
        if spec.separator_before {
            column = column.child(div().h(px(1.0)).mx(px(S_6)).my(px(S_4)).bg(palette.line()));
        }
        let id: SharedString = format!("{id_prefix}-{}", spec.suffix).into();
        let glide = shell.map(|(s, card_probe)| {
            (
                s.right_panel_probe(&format!("rp-launch-{}", spec.suffix)),
                card_probe.clone(),
            )
        });
        column = column.child(launcher_row(id, spec, compact, glide, palette, cx));
    }
    column.into_any_element()
}

/// 右侧拓展栏顶栏 `+` 按钮点击后弹出的新建标签下拉菜单。
pub fn render_new_tab_menu(palette: &FmPalette, cx: &mut Context<ArcPiShell>) -> AnyElement {
    menu_surface(252.0, palette)
        .child(launcher_items_column(None, "menu", true, palette, cx))
        .into_any_element()
}

impl ArcPiShell {
    pub(super) fn render_launcher(
        &self,
        palette: &FmPalette,
        cx: &mut Context<ArcPiShell>,
    ) -> AnyElement {
        let card_probe = self.right_panel_probe("rp-launch-card");
        let glide = self.right_panel_glide_frame.get();
        div()
            .id("rp-launcher-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .px(px(S_20))
            .py(px(S_20))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(S_20))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(S_8))
                    .child(icon(LucideIcon::PanelRight, 24.0, palette.text_subtle()))
                    .child(
                        div()
                            .text_size(px(FS_15))
                            .font_weight(FW_STRONG)
                            .text_color(palette.text())
                            .child("在侧边面板里打开"),
                    )
                    .child(
                        div()
                            .max_w(px(230.0))
                            .text_size(px(FS_13))
                            .text_color(palette.text_subtle())
                            .child(
                                "终端、外链、文件、Git 与请求计量并排显示；按对应字母键可快速打开。",
                            ),
                    ),
            )
            .child(
                div()
                    .id("rp-launcher-card")
                    .relative()
                    .w_full()
                    .max_w(px(276.0))
                    .p(px(S_6))
                    .rounded(px(R_12))
                    .bg(palette.overlay())
                    .border_1()
                    .border_color(palette.line())
                    .shadow(palette.elev_float())
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        if !*hovered {
                            this.right_panel_glide.clear();
                            cx.notify();
                        }
                    }))
                    .child(Self::right_panel_probe_canvas(card_probe.clone()))
                    .child(crate::glide_fill::render_glide_fill_layer_x(
                        glide.0,
                        glide.1,
                        glide.2,
                        S_6,
                        S_6,
                        palette.wash(),
                    ))
                    .child(launcher_items_column(
                        Some((self, &card_probe)),
                        "open",
                        false,
                        palette,
                        cx,
                    )),
            )
            .into_any_element()
    }
}
