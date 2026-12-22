use gpui::{
    canvas, div, point, prelude::*, px, Animation, AnimationExt as _, Div, PathBuilder, Rgba,
    SharedString, Stateful,
};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::icons::{lucide, LucideIcon};
use crate::theme::{
    FmPalette, FS_12, FS_14, H_CTL, H_CTL_MD, H_CTL_SM, H_CTL_XS, ICON, ICON_SM, MENU_INSET, R_12,
    R_4, R_8, R_FULL, SEGMENT_RADIUS, SWITCH_H, SWITCH_THUMB, SWITCH_W, S_12, S_2, S_20, S_4, S_6,
    S_8,
};

/// 渲染指定尺寸与颜色的按需 Lucide 矢量图标（`stroke-width="1.5"`）。
pub fn icon(glyph: LucideIcon, size_px: f32, color: Rgba) -> impl IntoElement {
    lucide(glyph).size(px(size_px)).text_color(color)
}

/// Arke 按钮变体（对齐 `arke-ui-src/components/button.rs`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    #[default]
    Standard,
    Subtle,
    Quiet,
    QuietDanger,
    Danger,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonSize {
    #[default]
    Small,
    Regular,
}

/// 图标按钮的无障碍语义标签（避免仅图标按钮对读屏不可理解）。
pub fn icon_aria_label(glyph: LucideIcon) -> &'static str {
    match glyph {
        LucideIcon::Archive => "归档",
        LucideIcon::ArrowUp => "向上",
        LucideIcon::ArrowUpDown => "排序或 Git",
        LucideIcon::Bell => "通知",
        LucideIcon::Bot => "Agent",
        LucideIcon::Brain => "记忆",
        LucideIcon::ChartColumn => "统计",
        LucideIcon::ChevronDown => "展开",
        LucideIcon::ChevronRight => "下一级",
        LucideIcon::ChevronUp => "收起",
        LucideIcon::ClipboardPaste => "剪贴板",
        LucideIcon::Columns2 => "双栏",
        LucideIcon::Columns3 => "多栏",
        LucideIcon::Cpu => "智能体",
        LucideIcon::Ellipsis => "更多",
        LucideIcon::FileText => "文件",
        LucideIcon::Folder => "文件夹",
        LucideIcon::FolderCode => "项目",
        LucideIcon::FolderPlus => "新建文件夹",
        LucideIcon::Globe => "网页",
        LucideIcon::GripVertical => "拖动排序",
        LucideIcon::HardDrive => "磁盘",
        LucideIcon::House => "主页",
        LucideIcon::Info => "信息",
        LucideIcon::KeyRound => "密钥",
        LucideIcon::Keyboard => "键盘",
        LucideIcon::Laptop => "本机",
        LucideIcon::LayoutGrid => "网格",
        LucideIcon::LayoutList => "平铺",
        LucideIcon::List => "列表",
        LucideIcon::MessageSquare => "消息",
        LucideIcon::Minus => "最小化",
        LucideIcon::Moon => "深色主题",
        LucideIcon::Palette => "外观",
        LucideIcon::PanelLeft => "侧栏",
        LucideIcon::PanelRight => "右侧面板",
        LucideIcon::Pencil => "编辑",
        LucideIcon::Pin => "置顶",
        LucideIcon::Plus => "新增",
        LucideIcon::Radio => "远程",
        LucideIcon::RefreshCw => "刷新",
        LucideIcon::Search => "搜索",
        LucideIcon::Settings => "设置",
        LucideIcon::Shield => "权限",
        LucideIcon::Square => "最大化",
        LucideIcon::SquareCheck => "已选择",
        LucideIcon::Star => "收藏",
        LucideIcon::Sun => "浅色主题",
        LucideIcon::Terminal => "终端",
        LucideIcon::TextAlignJustify => "紧凑列表",
        LucideIcon::Trash => "删除",
        LucideIcon::Undo2 => "撤销",
        LucideIcon::User => "账号",
        LucideIcon::Wrench => "工具",
        LucideIcon::X => "关闭",
    }
}

/// Arke 文本按钮（可选前置 Lucide 图标）。
pub fn button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    lead: Option<LucideIcon>,
    variant: ButtonVariant,
    size: ButtonSize,
    palette: &FmPalette,
) -> Stateful<Div> {
    let (h, fs, icon_sz, radius, pad_x) = match (variant, size) {
        (ButtonVariant::Subtle, _) => (H_CTL_XS, FS_12, ICON_SM, R_4, S_6),
        (_, ButtonSize::Small) => (H_CTL_SM, FS_12, ICON, R_8, S_8),
        (_, ButtonSize::Regular) => (H_CTL, FS_14, ICON, R_8, S_12),
    };

    let (bg, fg, border_c, hover_bg, hover_fg) = match variant {
        ButtonVariant::Primary => (
            palette.signal(),
            palette.on_accent,
            palette.signal(),
            palette.signal(),
            palette.on_accent,
        ),
        ButtonVariant::Danger => (
            palette.danger,
            palette.on_accent,
            palette.danger,
            palette.danger,
            palette.on_accent,
        ),
        ButtonVariant::Standard => (
            palette.card(),
            palette.text(),
            palette.line_strong(),
            palette.wash_strong(),
            palette.text(),
        ),
        ButtonVariant::Subtle => (
            palette.clear().into(),
            palette.text_muted(),
            palette.clear().into(),
            palette.wash_strong(),
            palette.text(),
        ),
        ButtonVariant::Quiet => (
            palette.clear().into(),
            palette.text_muted(),
            palette.clear().into(),
            palette.wash(),
            palette.text(),
        ),
        ButtonVariant::QuietDanger => (
            palette.clear().into(),
            palette.text_muted(),
            palette.clear().into(),
            palette.danger_wash(false),
            palette.danger,
        ),
    };

    let active_bg = match variant {
        ButtonVariant::Primary => palette.signal(),
        ButtonVariant::Danger => palette.danger,
        ButtonVariant::QuietDanger => palette.danger_wash(true),
        _ => palette.wash_strong(),
    };

    let label: SharedString = label.into();
    let aria = label.clone();
    div()
        .id(id.into())
        .role(gpui::Role::Button)
        .aria_label(aria)
        .h(px(h))
        .px(px(pad_x))
        .rounded(px(radius))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(S_6))
        .bg(bg)
        .border_1()
        .border_color(border_c)
        .text_size(px(fs))
        .text_color(fg)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
        .active(move |s| s.bg(active_bg))
        .when_some(lead, |el, glyph| el.child(icon(glyph, icon_sz, fg)))
        .child(label)
}

/// Arke 纯图标按钮尺寸（对齐 `arke-ui-src/components/icon_button.rs`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IconButtonSize {
    Small,
    Compact,
    Medium,
    #[default]
    Large,
}

impl IconButtonSize {
    pub fn metrics(self) -> (f32, f32, f32) {
        match self {
            Self::Small => (S_20, R_4, ICON_SM),
            Self::Compact => (H_CTL_XS, R_4, ICON),
            Self::Medium => (H_CTL_SM, R_8, ICON),
            Self::Large => (H_CTL, R_8, ICON),
        }
    }
}

/// Arke 纯图标按钮（悬停使用 wash / wash_strong，选中态保留底色并点亮图标）。
pub fn icon_button(
    id: impl Into<SharedString>,
    glyph: LucideIcon,
    size: IconButtonSize,
    selected: bool,
    quiet: bool,
    palette: &FmPalette,
) -> Stateful<Div> {
    let (side, radius, icon_sz) = size.metrics();
    let fg = if selected {
        palette.text()
    } else {
        palette.text_muted()
    };
    let hover_bg = if quiet {
        palette.wash()
    } else {
        palette.wash_strong()
    };
    let active_bg = palette.wash_strong();
    let text_hi = palette.text();

    div()
        .id(id.into())
        .role(gpui::Role::Button)
        .aria_label(icon_aria_label(glyph))
        .aria_selected(selected)
        .size(px(side))
        .rounded(px(radius))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .bg(if selected {
            palette.wash_strong()
        } else {
            palette.clear().into()
        })
        .text_color(fg)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg).text_color(text_hi))
        .active(move |s| s.bg(active_bg))
        .child(icon(glyph, icon_sz, fg))
}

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
        .aria_label(label.unwrap_or("选项"))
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

    el.when_some(glyph, |el, g| el.child(icon(g, 14.0, fg)))
        .when_some(label, |el, t| el.child(t))
}

/// Arke 圆角卡片（设置组、主页卡片、预览纸张）。
pub fn card(palette: &FmPalette) -> Div {
    div()
        .rounded(px(R_8))
        .border_1()
        .border_color(palette.line())
        .bg(palette.card())
}

/// Arke 弹窗/浮层容器（`r_12` + `overlay()` + `elev_3()` 阴影）。
pub fn dialog_surface(width_px: f32, palette: &FmPalette) -> Div {
    div()
        .w(px(width_px))
        .rounded(px(R_12))
        .bg(palette.overlay())
        .border_1()
        .border_color(palette.line())
        .shadow(palette.elev_3())
        .flex()
        .flex_col()
}

/// Arke 菜单浮层容器（`r_12` + `MENU_INSET=4` + `overlay()` + `elev_menu()`，内行 `r_8` 无间距）。
pub fn menu_surface(width_px: f32, palette: &FmPalette) -> Div {
    div()
        .w(px(width_px))
        .p(px(MENU_INSET))
        .rounded(px(R_12))
        .bg(palette.overlay())
        .shadow(palette.elev_menu())
        .flex()
        .flex_col()
}

/// Arke 菜单行（30px 高，左侧图标/勾选 + 文案 + 可选快捷键徽标）。
pub fn menu_row(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    glyph: Option<LucideIcon>,
    checked: bool,
    shortcut: Option<&'static str>,
    palette: &FmPalette,
) -> Stateful<Div> {
    let fg = if checked {
        palette.text()
    } else {
        palette.text_muted()
    };
    let hover_bg = palette.wash();
    let text_hi = palette.text();
    let label: SharedString = label.into();
    let aria = label.clone();

    div()
        .id(id.into())
        .role(gpui::Role::MenuItem)
        .aria_label(aria)
        .aria_selected(checked)
        .h(px(H_CTL_MD))
        .px(px(S_8))
        .rounded(px(R_8))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_8))
        .bg(if checked {
            palette.wash_strong()
        } else {
            palette.clear().into()
        })
        .text_size(px(FS_14))
        .text_color(fg)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg).text_color(text_hi))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S_8))
                .when_some(glyph, |el, g| {
                    el.child(icon(
                        g,
                        14.0,
                        if checked {
                            palette.signal()
                        } else {
                            palette.text_subtle()
                        },
                    ))
                })
                .child(label),
        )
        .when_some(shortcut, |el, k| el.child(keycap(k, palette)))
}

/// Arke 拨动开关（严格对齐 `docs/design.md`：`40×20`，`14px` 滑块）。
pub fn switch(id: impl Into<SharedString>, on: bool, palette: &FmPalette) -> Stateful<Div> {
    div()
        .id(id.into())
        .role(gpui::Role::Switch)
        .aria_label("开关")
        .aria_value(if on { "开" } else { "关" })
        .w(px(SWITCH_W))
        .h(px(SWITCH_H))
        .px(px(3.0))
        .rounded(px(R_FULL))
        .flex()
        .flex_none()
        .items_center()
        .when(on, |el| el.justify_end().bg(palette.signal()))
        .when(!on, |el| {
            el.justify_start()
                .bg(palette.wash_strong())
                .border_1()
                .border_color(palette.line_strong())
        })
        .cursor_pointer()
        .child(div().size(px(SWITCH_THUMB)).rounded(px(R_FULL)).bg(if on {
            palette.on_accent
        } else {
            palette.text_muted()
        }))
}

/// 未接入真实行为的设置开关：保留视觉状态但明确禁用，避免出现“可点但无效”的死开关。
pub fn switch_disabled(
    id: impl Into<SharedString>,
    on: bool,
    palette: &FmPalette,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .role(gpui::Role::Switch)
        .aria_label("未接入的开关")
        .aria_value(if on { "开" } else { "关" })
        .w(px(SWITCH_W))
        .h(px(SWITCH_H))
        .px(px(3.0))
        .rounded(px(R_FULL))
        .flex()
        .flex_none()
        .items_center()
        .opacity(0.45)
        .when(on, |el| el.justify_end().bg(palette.wash_strong()))
        .when(!on, |el| {
            el.justify_start()
                .bg(palette.wash())
                .border_1()
                .border_color(palette.line())
        })
        .cursor_not_allowed()
        .child(div().size(px(SWITCH_THUMB)).rounded(px(R_FULL)).bg(if on {
            palette.text_subtle()
        } else {
            palette.text_disabled()
        }))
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

/// 计算圆形进度环在 `0..=100` 百分比下的终点坐标（12 点钟起顺时针）。
pub fn ring_arc_endpoint(cx: f32, cy: f32, radius: f32, pct: f32) -> (f32, f32, bool) {
    let clamped = pct.clamp(0.0, 100.0);
    let angle = -FRAC_PI_2 + (clamped / 100.0) * TAU;
    let ex = cx + radius * angle.cos();
    let ey = cy + radius * angle.sin();
    let large_arc = clamped > 50.0;
    (ex, ey, large_arc)
}

/// 矢量圆形进度环（零新增依赖，基于 GPUI 原生 `canvas` + `PathBuilder::stroke`）。
pub fn circular_progress_ring(
    pct: u8,
    size_px: f32,
    stroke_px: f32,
    track_color: Rgba,
    fill_color: Rgba,
) -> impl IntoElement {
    let p = (pct as f32).clamp(0.0, 100.0);
    canvas(
        move |_bounds, _window, _cx| p,
        move |bounds, pct_val, window, _cx| {
            let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
            let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
            let side = f32::from(bounds.size.width).min(f32::from(bounds.size.height));
            let r = ((side - stroke_px) * 0.5).max(1.0);

            let top = point(px(cx), px(cy - r));
            let bottom = point(px(cx), px(cy + r));
            let radii = point(px(r), px(r));

            let mut track = PathBuilder::stroke(px(stroke_px));
            track.move_to(top);
            track.arc_to(radii, px(0.0), false, true, bottom);
            track.arc_to(radii, px(0.0), false, true, top);
            if let Ok(path) = track.build() {
                window.paint_path(path, track_color);
            }

            if pct_val >= 99.5 {
                let mut full = PathBuilder::stroke(px(stroke_px));
                full.move_to(top);
                full.arc_to(radii, px(0.0), false, true, bottom);
                full.arc_to(radii, px(0.0), false, true, top);
                if let Ok(path) = full.build() {
                    window.paint_path(path, fill_color);
                }
            } else if pct_val > 0.5 {
                let (ex, ey, large_arc) = ring_arc_endpoint(cx, cy, r, pct_val);
                let mut arc = PathBuilder::stroke(px(stroke_px));
                arc.move_to(top);
                arc.arc_to(radii, px(0.0), large_arc, true, point(px(ex), px(ey)));
                if let Ok(path) = arc.build() {
                    window.paint_path(path, fill_color);
                }
            }
        },
    )
    .size(px(size_px))
    .flex_none()
}

/// 矢量细线对勾图标（跨平台字体一致，不依赖 Unicode `✓` 字形）。
pub fn check_mark(size_px: f32, color: Rgba) -> impl IntoElement {
    canvas(
        |_bounds, _window, _cx| (),
        move |bounds, (), window, _cx| {
            let ox = f32::from(bounds.origin.x);
            let oy = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            let mut path = PathBuilder::stroke(px(1.6));
            path.move_to(point(px(ox + w * 0.16), px(oy + h * 0.52)));
            path.line_to(point(px(ox + w * 0.40), px(oy + h * 0.76)));
            path.line_to(point(px(ox + w * 0.84), px(oy + h * 0.24)));
            if let Ok(built) = path.build() {
                window.paint_path(built, color);
            }
        },
    )
    .size(px(size_px))
    .flex_none()
}

/// 输入框聚焦时的原生闪烁光标（基于 GPUI `Animation::repeat()`，失焦卸载后 0% 空闲 CPU）。
pub fn blinking_caret(
    id: impl Into<SharedString>,
    height_px: f32,
    color: Rgba,
) -> impl IntoElement {
    div()
        .w(px(1.5))
        .h(px(height_px))
        .rounded(px(R_FULL))
        .bg(color)
        .flex_none()
        .with_animation(
            id.into(),
            Animation::new(Duration::from_millis(1060)).repeat(),
            |el, t| el.opacity(if t < 0.55 { 1.0 } else { 0.0 }),
        )
}

/// 极细竖线呼吸打字光标（用于方案 A「正在回复」流式末尾）。
pub fn animated_typing_cursor(
    id: impl Into<SharedString>,
    height_px: f32,
    color: Rgba,
) -> impl IntoElement {
    div()
        .w(px(2.0))
        .h(px(height_px))
        .rounded(px(R_FULL))
        .bg(color)
        .flex_none()
        .with_animation(
            id.into(),
            Animation::new(Duration::from_millis(820)).repeat(),
            |el, t| {
                let wave = 0.5 - 0.5 * (t * TAU).cos();
                el.opacity(0.2 + 0.8 * wave)
            },
        )
}

/// 极简旋转矢量圆弧（方案 A 无框单行状态指示器；仅在挂载时逐帧重绘，空闲零开销）。
pub fn animated_arc_spinner(size_px: f32, color: Rgba) -> impl IntoElement {
    static SPIN_EPOCH: OnceLock<Instant> = OnceLock::new();
    let track = Rgba {
        a: color.a * 0.18,
        ..color
    };
    canvas(
        move |_b, _w, _cx| (),
        move |bounds, (), window, _cx| {
            let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
            let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
            let r = (f32::from(bounds.size.width).min(f32::from(bounds.size.height)) * 0.5 - 1.2)
                .max(2.0);
            let elapsed = SPIN_EPOCH.get_or_init(Instant::now).elapsed().as_secs_f32();
            let start = (elapsed * TAU / 0.92).rem_euclid(TAU);

            // 底圈极淡轨道
            let mut ring = PathBuilder::stroke(px(1.5));
            let ring_segs = 28usize;
            for i in 0..=ring_segs {
                let a = (i as f32 / ring_segs as f32) * TAU;
                let pt = point(px(cx + r * a.cos()), px(cy + r * a.sin()));
                if i == 0 {
                    ring.move_to(pt);
                } else {
                    ring.line_to(pt);
                }
            }
            if let Ok(built) = ring.build() {
                window.paint_path(built, track);
            }

            // 235° 旋转前弧
            let sweep = TAU * 0.65;
            let arc_segs = 20usize;
            let mut arc = PathBuilder::stroke(px(1.6));
            for i in 0..=arc_segs {
                let a = start + (i as f32 / arc_segs as f32) * sweep;
                let pt = point(px(cx + r * a.cos()), px(cy + r * a.sin()));
                if i == 0 {
                    arc.move_to(pt);
                } else {
                    arc.line_to(pt);
                }
            }
            if let Ok(built) = arc.build() {
                window.paint_path(built, color);
            }

            window.request_animation_frame();
        },
    )
    .size(px(size_px))
    .flex_none()
}

/// 呼吸脉冲圆点（用于正在回复尾部光标与底部状态条）。
pub fn animated_pulse_dot(
    id: impl Into<SharedString>,
    size_px: f32,
    color: Rgba,
) -> impl IntoElement {
    div()
        .size(px(size_px))
        .rounded(px(R_FULL))
        .bg(color)
        .flex_none()
        .with_animation(
            id.into(),
            Animation::new(Duration::from_millis(980)).repeat(),
            |el, t| {
                let wave = 0.5 - 0.5 * (t * std::f32::consts::TAU).cos();
                el.opacity(0.28 + 0.72 * wave)
            },
        )
}

/// 三点错峰起伏波浪动画（用于「正在启动会话」「正在思考与处理」状态）。
pub fn animated_dot_wave(id_prefix: &'static str, color: Rgba) -> impl IntoElement {
    let dot = |idx: usize| {
        let phase = idx as f32 * 0.22;
        div()
            .size(px(5.0))
            .rounded(px(R_FULL))
            .bg(color)
            .flex_none()
            .with_animation(
                SharedString::from(format!("{id_prefix}-{idx}")),
                Animation::new(Duration::from_millis(1120)).repeat(),
                move |el, t| {
                    let s = ((t - phase).rem_euclid(1.0) * std::f32::consts::TAU).sin();
                    let lift = s.max(0.0);
                    el.opacity(0.26 + 0.74 * lift).mt(px(-2.5 * lift))
                },
            )
    };
    div()
        .h(px(12.0))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.0))
        .child(dot(0))
        .child(dot(1))
        .child(dot(2))
}

/// 极细平滑扫光进度条（用于新会话启动与处理中阶段，消除长时间等待焦虑）。
pub fn animated_shimmer_bar(
    id: impl Into<SharedString>,
    width_px: f32,
    track: Rgba,
    fill: Rgba,
) -> impl IntoElement {
    let bar_w = (width_px * 0.34).max(32.0);
    let travel = (width_px - bar_w).max(0.0);
    div()
        .relative()
        .w(px(width_px))
        .h(px(3.0))
        .rounded(px(R_FULL))
        .bg(track)
        .overflow_hidden()
        .flex_none()
        .child(
            div()
                .absolute()
                .top_0()
                .h_full()
                .w(px(bar_w))
                .rounded(px(R_FULL))
                .bg(fill)
                .with_animation(
                    id.into(),
                    Animation::new(Duration::from_millis(1350)).repeat(),
                    move |el, t| {
                        let eased = 0.5 - 0.5 * (t * std::f32::consts::PI).cos();
                        el.left(px(eased * travel))
                            .opacity(0.45 + 0.55 * (1.0 - (t - 0.5).abs() * 2.0))
                    },
                ),
        )
}

/// 连续旋转矢量箭头（`t = 0.0` 指向右 `>`，`t = 1.0` 指向下 `⌄`），与手风琴弹簧高度完全同步。
pub fn animated_chevron(t: f32, size_px: f32, color: Rgba) -> impl IntoElement {
    let progress = t.clamp(0.0, 1.0);
    canvas(
        move |_b, _w, _cx| progress,
        move |bounds, p, window, _cx| {
            let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
            let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
            let half = f32::from(bounds.size.width).min(f32::from(bounds.size.height)) * 0.24;
            let angle = p * FRAC_PI_2;
            let (sin_a, cos_a) = angle.sin_cos();
            let rot = |dx: f32, dy: f32| {
                point(
                    px(cx + dx * cos_a - dy * sin_a),
                    px(cy + dx * sin_a + dy * cos_a),
                )
            };

            let mut path = PathBuilder::stroke(px(1.5));
            path.move_to(rot(-half * 0.55, -half));
            path.line_to(rot(half * 0.65, 0.0));
            path.line_to(rot(-half * 0.55, half));
            if let Ok(built) = path.build() {
                window.paint_path(built, color);
            }
        },
    )
    .size(px(size_px))
    .flex_none()
}

/// Arke 侧栏分区极细分割线（9px 高区域内居中 1px hairline）。
pub fn side_rule(palette: &FmPalette) -> impl IntoElement {
    div()
        .h(px(crate::theme::SIDE_RULE_H))
        .w_full()
        .px(px(S_8))
        .flex()
        .items_center()
        .child(div().h(px(1.0)).w_full().bg(palette.line()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_button_sizes_match_arke_metrics() {
        assert_eq!(IconButtonSize::Small.metrics(), (20.0, 4.0, 12.0));
        assert_eq!(IconButtonSize::Compact.metrics(), (24.0, 4.0, 16.0));
        assert_eq!(IconButtonSize::Medium.metrics(), (26.0, 8.0, 16.0));
        assert_eq!(IconButtonSize::Large.metrics(), (32.0, 8.0, 16.0));
    }

    #[test]
    fn ring_arc_endpoint_starts_at_top_and_sweeps_clockwise() {
        let (x0, y0, l0) = ring_arc_endpoint(10.0, 10.0, 5.0, 0.0);
        assert!((x0 - 10.0).abs() < 1e-4 && (y0 - 5.0).abs() < 1e-4 && !l0);

        let (x25, y25, l25) = ring_arc_endpoint(10.0, 10.0, 5.0, 25.0);
        assert!((x25 - 15.0).abs() < 1e-4 && (y25 - 10.0).abs() < 1e-4 && !l25);

        let (x50, y50, l50) = ring_arc_endpoint(10.0, 10.0, 5.0, 50.0);
        assert!((x50 - 10.0).abs() < 1e-4 && (y50 - 15.0).abs() < 1e-4 && !l50);

        let (x75, y75, l75) = ring_arc_endpoint(10.0, 10.0, 5.0, 75.0);
        assert!((x75 - 5.0).abs() < 1e-4 && (y75 - 10.0).abs() < 1e-4 && l75);
    }

    #[test]
    fn icon_aria_labels_cover_every_lucide_icon() {
        for glyph in LucideIcon::ALL {
            assert!(!icon_aria_label(*glyph).trim().is_empty());
        }
    }
}
