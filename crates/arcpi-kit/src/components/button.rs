//! 基础按钮、图标按钮与图标着色辅助。

use super::*;

/// 渲染指定尺寸与颜色的按需界面矢量图标。
pub fn icon(glyph: LucideIcon, size_px: f32, color: Rgba) -> impl IntoElement {
    lucide(glyph).size(px(size_px)).text_color(color)
}

/// 按图标类型语义着色渲染矢量图标（中性控件自动回退至 `palette.text_muted()`）。
pub fn tinted_icon(glyph: LucideIcon, size_px: f32, palette: &FmPalette) -> impl IntoElement {
    icon(glyph, size_px, glyph.semantic_color(palette))
}

/// 渲染主机操作系统原色品牌图标（Microsoft 四色 / Linux Tux，使用 `img` 保留原始多色与渐变）。
pub fn os_icon(brand: crate::icons::OsBrandIcon, size_px: f32) -> impl IntoElement {
    gpui::img(brand.asset_path()).size(px(size_px)).flex_none()
}

/// 返回 Agent 对应的品牌强调色（注意先匹配 copilot 再按词界匹配 pi，防止误命中）。
pub fn agent_brand_color(agent: &str, palette: &FmPalette) -> Rgba {
    use crate::icons::{contains_ascii_ignore_case as contains, has_ascii_token};
    if contains(agent, "claude") {
        gpui::rgb(0xD97757)
    } else if contains(agent, "codex") || contains(agent, "openai") || contains(agent, "chatgpt") {
        if palette.is_dark {
            gpui::rgb(0x3B82F6)
        } else {
            gpui::rgb(0x2563EB)
        }
    } else if contains(agent, "gemini") {
        gpui::rgb(0x4285F4)
    } else if contains(agent, "opencode") || contains(agent, "open code") {
        gpui::rgb(0x10B981)
    } else if contains(agent, "copilot") {
        gpui::rgb(0x8B5CF6)
    } else if contains(agent, "qwen") {
        gpui::rgb(0x6366F1)
    } else if contains(agent, "kimi") {
        gpui::rgb(0x06B6D4)
    } else if contains(agent, "cursor") {
        gpui::rgb(0xF59E0B)
    } else if contains(agent, "codebuddy") {
        gpui::rgb(0x0EA5E9)
    } else if contains(agent, "trae") {
        gpui::rgb(0xEC4899)
    } else if has_ascii_token(agent, "acp") {
        gpui::rgb(0x64748B)
    } else if has_ascii_token(agent, "pi") {
        gpui::rgb(0x4D9ABF)
    } else {
        palette.text_muted()
    }
}

fn acp_monogram(agent: &str) -> Option<&'static str> {
    use crate::icons::{contains_ascii_ignore_case as contains, has_ascii_token};
    if contains(agent, "gemini") {
        Some("G")
    } else if contains(agent, "opencode") || contains(agent, "open code") {
        Some("OC")
    } else if contains(agent, "copilot") {
        Some("CP")
    } else if contains(agent, "qwen") {
        Some("QW")
    } else if contains(agent, "kimi") {
        Some("KM")
    } else if contains(agent, "cursor") {
        Some("CU")
    } else if contains(agent, "codebuddy") {
        Some("CB")
    } else if contains(agent, "trae") {
        Some("TR")
    } else if has_ascii_token(agent, "acp") {
        Some("AC")
    } else {
        None
    }
}

fn is_pi_agent(agent: &str) -> bool {
    crate::icons::has_ascii_token(agent, "pi")
}

/// 渲染 Agent 原版品牌图标（Pi 使用三色像素原图，Claude/Codex 使用矢量图着色，ACP 系列使用紧凑品牌徽章）。
pub fn agent_icon(agent: &str, size_px: f32, palette: &FmPalette) -> gpui::AnyElement {
    let color = agent_brand_color(agent, palette);
    if let Some(mono) = acp_monogram(agent) {
        let badge_sz = size_px.max(14.0);
        let font_sz = (badge_sz * 0.48).clamp(8.0, 11.0);
        let bg = Rgba {
            a: if palette.is_dark { 0.22 } else { 0.14 },
            ..color
        };
        let border = Rgba { a: 0.36, ..color };
        return div()
            .size(px(badge_sz))
            .rounded(px((badge_sz * 0.28).max(3.5)))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .bg(bg)
            .border_1()
            .border_color(border)
            .text_size(px(font_sz))
            .font_weight(crate::theme::FW_STRONG)
            .text_color(color)
            .child(mono)
            .into_any_element();
    }
    if is_pi_agent(agent) {
        gpui::img(crate::icons::AGENT_PI_COLOR_PATH)
            .size(px(size_px))
            .flex_none()
            .into_any_element()
    } else {
        gpui::svg()
            .path(crate::icons::agent_icon_path(agent))
            .size(px(size_px))
            .flex_none()
            .text_color(color)
            .into_any_element()
    }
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
        LucideIcon::Copy => "复制",
        LucideIcon::Cpu => "智能体",
        LucideIcon::Ellipsis => "更多",
        LucideIcon::FileText => "文件",
        LucideIcon::Folder => "文件夹",
        LucideIcon::FolderCode => "项目",
        LucideIcon::FolderInput => "打开项目",
        LucideIcon::FolderPlus => "新建文件夹",
        LucideIcon::Folders => "常用项目",
        LucideIcon::GitFork => "Git",
        LucideIcon::Globe => "网页",
        LucideIcon::GripVertical => "拖动排序",
        LucideIcon::HardDrive => "磁盘",
        LucideIcon::House => "主页",
        LucideIcon::Info => "信息",
        LucideIcon::KeyRound => "密钥",
        LucideIcon::Keyboard => "键盘",
        LucideIcon::LayoutGrid => "网格",
        LucideIcon::LayoutList => "平铺",
        LucideIcon::List => "列表",
        LucideIcon::ListPlus => "拓展",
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
        LucideIcon::WorkflowGraph => "分叉会话",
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
        .when_some(lead, |el, glyph| {
            let icon_fg = match variant {
                ButtonVariant::Primary | ButtonVariant::Danger => fg,
                _ => glyph.semantic_tint(palette).unwrap_or(fg),
            };
            el.child(icon(glyph, icon_sz, icon_fg))
        })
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
    icon_button_with_label(
        id,
        glyph,
        icon_aria_label(glyph),
        size,
        selected,
        quiet,
        palette,
    )
}

/// 带显式无障碍标签的纯图标按钮（用于“关闭标签页”等需要场景化名称的按钮）。
pub fn icon_button_labeled(
    id: impl Into<SharedString>,
    glyph: LucideIcon,
    label: impl Into<SharedString>,
    size: IconButtonSize,
    selected: bool,
    quiet: bool,
    palette: &FmPalette,
) -> Stateful<Div> {
    icon_button_with_label(id, glyph, label, size, selected, quiet, palette)
}

fn icon_button_with_label(
    id: impl Into<SharedString>,
    glyph: LucideIcon,
    label: impl Into<SharedString>,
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

    let icon_fg = glyph.semantic_tint(palette).unwrap_or(fg);
    let aria_label: SharedString = label.into();

    div()
        .id(id.into())
        .role(gpui::Role::Button)
        .aria_label(aria_label)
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
        .child(icon(glyph, icon_sz, icon_fg))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ArkeTheme;

    fn dark_palette() -> FmPalette {
        FmPalette::for_arke_theme(ArkeTheme::Dark)
    }

    #[test]
    fn agent_brand_color_matches_case_insensitively_without_allocation_behavior_change() {
        let palette = dark_palette();
        assert_eq!(
            agent_brand_color("CLAUDE Code", &palette),
            gpui::rgb(0xD97757)
        );
        assert_eq!(agent_brand_color("OpenCode", &palette), gpui::rgb(0x10B981));
        assert_eq!(
            agent_brand_color("Open Code CLI", &palette),
            gpui::rgb(0x10B981)
        );
        assert_eq!(
            agent_brand_color("GitHub Copilot", &palette),
            gpui::rgb(0x8B5CF6)
        );
        assert_eq!(
            agent_brand_color("my-acp-agent", &palette),
            gpui::rgb(0x64748B)
        );
        assert_eq!(agent_brand_color("Pi", &palette), gpui::rgb(0x4D9ABF));
        assert_eq!(agent_brand_color("pi-cli", &palette), gpui::rgb(0x4D9ABF));
        assert_eq!(
            agent_brand_color("Gemini CLI", &palette),
            gpui::rgb(0x4285F4)
        );
        assert_eq!(agent_brand_color("CODEX", &palette), gpui::rgb(0x3B82F6));
        // 非 token 的 "pi" 子串不应命中 pi 分支。
        assert_eq!(agent_brand_color("spider", &palette), palette.text_muted());
        // 非 ASCII 名称仍按原规则不命中并回退。
        assert_eq!(
            agent_brand_color("未知代理", &palette),
            palette.text_muted()
        );
        assert_eq!(
            agent_brand_color("Claude 中文", &palette),
            gpui::rgb(0xD97757)
        );
    }

    #[test]
    fn acp_monogram_preserves_alias_priority_without_lowercasing() {
        assert_eq!(acp_monogram("Gemini CLI"), Some("G"));
        assert_eq!(acp_monogram("GEMINI"), Some("G"));
        assert_eq!(acp_monogram("OpenCode"), Some("OC"));
        assert_eq!(acp_monogram("Open Code"), Some("OC"));
        assert_eq!(acp_monogram("GitHub Copilot"), Some("CP"));
        assert_eq!(acp_monogram("Qwen Code"), Some("QW"));
        assert_eq!(acp_monogram("Kimi"), Some("KM"));
        assert_eq!(acp_monogram("Cursor"), Some("CU"));
        assert_eq!(acp_monogram("CodeBuddy"), Some("CB"));
        assert_eq!(acp_monogram("Trae"), Some("TR"));
        assert_eq!(acp_monogram("acp"), Some("AC"));
        assert_eq!(acp_monogram("my-acp-agent"), Some("AC"));
        assert_eq!(acp_monogram("Claude Code"), None);
        assert_eq!(acp_monogram("spider"), None);
        assert_eq!(acp_monogram("未知代理"), None);
    }

    #[test]
    fn pi_agent_detection_uses_ascii_word_boundaries() {
        assert!(is_pi_agent("Pi"));
        assert!(is_pi_agent("pi-cli"));
        assert!(is_pi_agent("PI"));
        assert!(!is_pi_agent("spider"));
        assert!(!is_pi_agent("unknown"));
    }

    #[test]
    fn is_pi_agent_matches_legacy_lowercase_split_rules() {
        let cases = [
            "Pi",
            "pi",
            "PI",
            "pi-cli",
            "my pi agent",
            "spider",
            "openai",
            "pi_2",
            "πpi",
            "中文pi",
            "codex",
            "",
            "pip",
        ];
        for case in cases {
            let legacy = case
                .to_ascii_lowercase()
                .split(|c: char| !c.is_ascii_alphanumeric())
                .any(|tok| tok == "pi");
            assert_eq!(is_pi_agent(case), legacy, "agent={case:?}");
        }
    }
}
