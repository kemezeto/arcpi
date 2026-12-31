use gpui::{svg, Rgba, Svg};

use crate::theme::FmPalette;

/// 按需嵌入的界面矢量图标（57 个 `@thesvg/ui@5.1.0` 填充柔和圆角图标 + 3 个 Lucide 1.89.0 回退图标）。
///
/// 署名与许可说明见 `assets/icons/NOTICE.md`（theSVG UI icons: CC BY 4.0；Lucide: ISC）。
macro_rules! define_lucide_icons {
    ($( $variant:ident => $file:literal ),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        pub enum LucideIcon {
            $( $variant, )+
        }

        impl LucideIcon {
            pub const ALL: &'static [Self] = &[
                $( Self::$variant, )+
            ];

            pub const fn asset_path(self) -> &'static str {
                match self {
                    $( Self::$variant => concat!("icons/lucide/", $file, ".svg"), )+
                }
            }

            pub const fn svg_bytes(self) -> &'static [u8] {
                match self {
                    $( Self::$variant => include_bytes!(concat!("../../../assets/icons/lucide/", $file, ".svg")), )+
                }
            }
        }

        pub fn load_lucide_asset(path: &str) -> Option<&'static [u8]> {
            match path {
                $( concat!("icons/lucide/", $file, ".svg") => Some(LucideIcon::$variant.svg_bytes()), )+
                _ => None,
            }
        }

        pub fn list_lucide_assets() -> Vec<&'static str> {
            LucideIcon::ALL.iter().map(|i| i.asset_path()).collect()
        }
    };
}

define_lucide_icons! {
    Archive => "archive",
    ArrowUp => "arrow-up",
    ArrowUpDown => "arrow-up-down",
    Bell => "bell",
    Bot => "bot",
    Brain => "brain",
    ChartColumn => "chart-column",
    ChevronDown => "chevron-down",
    ChevronRight => "chevron-right",
    ChevronUp => "chevron-up",
    ClipboardPaste => "clipboard-paste",
    Columns2 => "columns-2",
    Columns3 => "columns-3",
    Copy => "copy",
    Cpu => "cpu",
    Ellipsis => "ellipsis",
    FileText => "file-text",
    Folder => "folder",
    FolderCode => "folder-code",
    FolderInput => "folder-input",
    FolderPlus => "folder-plus",
    Folders => "folders",
    GitFork => "git-fork",
    Globe => "globe",
    GripVertical => "grip-vertical",
    HardDrive => "hard-drive",
    House => "house",
    Info => "info",
    KeyRound => "key-round",
    Keyboard => "keyboard",
    LayoutGrid => "layout-grid",
    LayoutList => "layout-list",
    List => "list",
    ListPlus => "list-plus",
    MessageSquare => "message-square",
    Minus => "minus",
    Moon => "moon",
    Palette => "palette",
    PanelLeft => "panel-left",
    PanelRight => "panel-right",
    Pencil => "pencil",
    Pin => "pin",
    Plus => "plus",
    Radio => "radio",
    RefreshCw => "refresh-cw",
    Search => "search",
    Settings => "settings",
    Shield => "shield",
    Square => "square",
    SquareCheck => "square-check",
    Star => "star",
    Sun => "sun",
    Terminal => "terminal",
    TextAlignJustify => "text-align-justify",
    Trash => "trash",
    Undo2 => "undo-2",
    User => "user",
    WorkflowGraph => "workflow-graph",
    Wrench => "wrench",
    X => "x",
}

/// 创建按需加载的界面 GPUI SVG 元素（调用方须显式设置 `.size(...)` 与 `.text_color(...)`）。
pub fn lucide(icon: LucideIcon) -> Svg {
    svg().path(icon.asset_path())
}

impl LucideIcon {
    /// 返回是否来自 `@thesvg/ui@5.1.0` 填充柔和圆角集合（其余 3 个保留 Lucide 回退）。
    pub const fn is_thesvg_filled(self) -> bool {
        !matches!(
            self,
            Self::Columns3 | Self::HardDrive | Self::TextAlignJustify
        )
    }

    /// 按图标类型返回克制统一的语义色（适配 Dark / Gray / Light 三套主题）。
    ///
    /// 中性导航、箭头、窗口控制与布局按钮返回 `None`，由调用方沿用前景色令牌。
    pub fn semantic_tint(self, palette: &FmPalette) -> Option<Rgba> {
        Some(match self {
            // 文件夹 / 项目
            Self::Folder
            | Self::FolderCode
            | Self::FolderInput
            | Self::FolderPlus
            | Self::Folders => palette.folder_yellow,
            // AI / 智能体 / 算力（对齐 thesvg default-color 语义）
            Self::Bot | Self::Brain => palette.fav_docs,
            Self::Cpu | Self::Terminal | Self::Radio | Self::GitFork => palette.fav_music,
            // 安全 / 权限 / 密钥
            Self::Shield => palette.warning,
            Self::KeyRound => palette.brand,
            // 危险 / 删除
            Self::Trash => palette.danger,
            // 工具
            Self::Wrench => palette.fav_videos,
            // 网络 / 设备 / 对话 / 文档
            Self::Globe | Self::HardDrive | Self::MessageSquare | Self::Info => palette.fav_desktop,
            Self::FileText => palette.fav_desktop,
            // 数据
            Self::ChartColumn => palette.fav_music,
            // 状态 / 主题 / 提醒
            Self::Star | Self::Sun | Self::Bell => palette.warning,
            Self::Moon => palette.fav_docs,
            Self::Palette => palette.fav_pictures,
            Self::Pin => palette.brand,
            Self::SquareCheck => palette.success,
            // 中性控件与窗口操作保持单色克制
            Self::Archive
            | Self::ArrowUp
            | Self::ArrowUpDown
            | Self::ChevronDown
            | Self::ChevronRight
            | Self::ChevronUp
            | Self::ClipboardPaste
            | Self::Columns2
            | Self::Columns3
            | Self::Copy
            | Self::Ellipsis
            | Self::GripVertical
            | Self::House
            | Self::Keyboard
            | Self::LayoutGrid
            | Self::LayoutList
            | Self::List
            | Self::ListPlus
            | Self::Minus
            | Self::PanelLeft
            | Self::PanelRight
            | Self::Pencil
            | Self::Plus
            | Self::RefreshCw
            | Self::Search
            | Self::Settings
            | Self::Square
            | Self::TextAlignJustify
            | Self::Undo2
            | Self::User
            | Self::WorkflowGraph
            | Self::X => return None,
        })
    }

    /// 返回图标的语义前景色；中性图标回退至 `palette.text_muted()`。
    pub fn semantic_color(self, palette: &FmPalette) -> Rgba {
        self.semantic_tint(palette)
            .unwrap_or_else(|| palette.text_muted())
    }
}

const AGENT_CLAUDE_PATH: &str = "icons/agents/claude.svg";
const AGENT_CODEX_PATH: &str = "icons/agents/codex.svg";
const AGENT_PI_PATH: &str = "icons/agents/pi.svg";
pub const AGENT_PI_COLOR_PATH: &str = "icons/agents/pi-color.svg";
const AGENT_CLAUDE_SVG: &[u8] = include_bytes!("../../../assets/icons/agents/claude.svg");
const AGENT_CODEX_SVG: &[u8] = include_bytes!("../../../assets/icons/agents/codex.svg");
const AGENT_PI_SVG: &[u8] = include_bytes!("../../../assets/icons/agents/pi.svg");
const AGENT_PI_COLOR_SVG: &[u8] = include_bytes!("../../../assets/icons/agents/pi-color.svg");

/// ASCII 大小写不敏感的子串匹配（无堆分配，等价于先 `to_ascii_lowercase` 再 `contains`）。
pub(crate) fn contains_ascii_ignore_case(haystack: &str, needle: &str) -> bool {
    let needle = needle.as_bytes();
    if needle.is_empty() {
        return true;
    }
    haystack
        .as_bytes()
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle))
}

/// 按非 ASCII 字母数字分隔后的 token 是否大小写不敏感地等于 `token`。
pub(crate) fn has_ascii_token(haystack: &str, token: &str) -> bool {
    haystack
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|part| part.eq_ignore_ascii_case(token))
}

/// 根据 Agent 名称返回对应品牌图标的资源路径。
pub fn agent_icon_path(agent: &str) -> &'static str {
    // 非 ASCII 名称保留原 Unicode 小写化语义；ASCII 名称走无分配快速路径。
    let lower = if agent.is_ascii() {
        None
    } else {
        Some(agent.to_lowercase())
    };
    let contains = |needle: &str| match lower.as_deref() {
        Some(lower) => lower.contains(needle),
        None => contains_ascii_ignore_case(agent, needle),
    };
    if contains("claude") {
        AGENT_CLAUDE_PATH
    } else if contains("codex") || contains("openai") {
        AGENT_CODEX_PATH
    } else if contains("pi") {
        AGENT_PI_PATH
    } else {
        LucideIcon::Bot.asset_path()
    }
}

pub fn load_agent_asset(path: &str) -> Option<&'static [u8]> {
    match path {
        AGENT_CLAUDE_PATH => Some(AGENT_CLAUDE_SVG),
        AGENT_CODEX_PATH => Some(AGENT_CODEX_SVG),
        AGENT_PI_PATH => Some(AGENT_PI_SVG),
        AGENT_PI_COLOR_PATH => Some(AGENT_PI_COLOR_SVG),
        _ => None,
    }
}

pub fn list_agent_assets() -> Vec<&'static str> {
    vec![
        AGENT_CLAUDE_PATH,
        AGENT_CODEX_PATH,
        AGENT_PI_PATH,
        AGENT_PI_COLOR_PATH,
    ]
}

/// 主机操作系统品牌图标（Microsoft 四色 / Linux Tux），来自 thesvg 品牌图标集合。
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum OsBrandIcon {
    Windows,
    Linux,
}

const OS_WINDOWS_PATH: &str = "icons/os/windows.svg";
const OS_LINUX_PATH: &str = "icons/os/linux.svg";
const OS_WINDOWS_SVG: &[u8] = include_bytes!("../../../assets/icons/os/windows.svg");
const OS_LINUX_SVG: &[u8] = include_bytes!("../../../assets/icons/os/linux.svg");

impl OsBrandIcon {
    pub const ALL: &'static [Self] = &[Self::Windows, Self::Linux];

    pub const fn asset_path(self) -> &'static str {
        match self {
            Self::Windows => OS_WINDOWS_PATH,
            Self::Linux => OS_LINUX_PATH,
        }
    }

    pub const fn svg_bytes(self) -> &'static [u8] {
        match self {
            Self::Windows => OS_WINDOWS_SVG,
            Self::Linux => OS_LINUX_SVG,
        }
    }

    /// 品牌语义色（Windows 采用主题蓝，Linux Tux 采用中性前景色保持克制清晰）。
    pub fn brand_color(self, palette: &FmPalette) -> Rgba {
        match self {
            Self::Windows => palette.fav_desktop,
            Self::Linux => palette.text_muted(),
        }
    }
}

pub fn load_os_asset(path: &str) -> Option<&'static [u8]> {
    match path {
        OS_WINDOWS_PATH => Some(OS_WINDOWS_SVG),
        OS_LINUX_PATH => Some(OS_LINUX_SVG),
        _ => None,
    }
}

pub fn list_os_assets() -> Vec<&'static str> {
    vec![OS_WINDOWS_PATH, OS_LINUX_PATH]
}

/// 连接器精选品牌图标（Simple Icons CC0-1.0，18 个单色 + 2 个多色）。
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ConnectorBrandIcon {
    Atlassian,
    Chrome,
    Cloudflare,
    Figma,
    Firebase,
    Github,
    Gitlab,
    Linear,
    Miro,
    Mongodb,
    Notion,
    Playwright,
    Posthog,
    Prisma,
    Sentry,
    Stripe,
    Supabase,
    Todoist,
    Vercel,
    Webflow,
}

macro_rules! define_brand_icons {
    ($( $variant:ident => $file:literal ),+ $(,)?) => {
        impl ConnectorBrandIcon {
            pub const ALL: &'static [Self] = &[
                $( Self::$variant, )+
            ];

            pub fn from_key(key: &str) -> Option<Self> {
                match key {
                    $( $file => Some(Self::$variant), )+
                    _ => None,
                }
            }

            pub const fn asset_path(self) -> &'static str {
                match self {
                    $( Self::$variant => concat!("icons/brands/", $file, ".svg"), )+
                }
            }

            pub const fn svg_bytes(self) -> &'static [u8] {
                match self {
                    $( Self::$variant => include_bytes!(concat!("../../../assets/icons/brands/", $file, ".svg")), )+
                }
            }

            /// 返回是否为多色品牌图标（须使用 GPUI `img()` 渲染以保留原色）。
            pub const fn is_multicolor(self) -> bool {
                matches!(self, Self::Chrome | Self::Figma)
            }
        }

        pub fn load_brand_asset(path: &str) -> Option<&'static [u8]> {
            match path {
                $( concat!("icons/brands/", $file, ".svg") => Some(ConnectorBrandIcon::$variant.svg_bytes()), )+
                _ => None,
            }
        }

        pub fn list_brand_assets() -> Vec<&'static str> {
            ConnectorBrandIcon::ALL.iter().map(|i| i.asset_path()).collect()
        }
    };
}

define_brand_icons! {
    Atlassian => "atlassian",
    Chrome => "chrome",
    Cloudflare => "cloudflare",
    Figma => "figma",
    Firebase => "firebase",
    Github => "github",
    Gitlab => "gitlab",
    Linear => "linear",
    Miro => "miro",
    Mongodb => "mongodb",
    Notion => "notion",
    Playwright => "playwright",
    Posthog => "posthog",
    Prisma => "prisma",
    Sentry => "sentry",
    Stripe => "stripe",
    Supabase => "supabase",
    Todoist => "todoist",
    Vercel => "vercel",
    Webflow => "webflow",
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_on_demand_lucide_icons_are_valid_thin_svgs() {
        let listed = list_lucide_assets();
        assert_eq!(listed.len(), 60);
        assert_eq!(listed.len(), LucideIcon::ALL.len());

        let mut thesvg_count = 0;
        let mut fallback_count = 0;

        for icon in LucideIcon::ALL {
            let path = icon.asset_path();
            let bytes = load_lucide_asset(path).expect("icon asset path must resolve");
            let svg = std::str::from_utf8(bytes).expect("icon svg must be valid utf-8");
            assert!(svg.contains("<svg"), "{path} missing <svg>");
            assert!(
                svg.contains("currentColor"),
                "{path} must inherit theme color via currentColor"
            );
            assert!(svg.contains("</svg>"), "{path} missing </svg>");

            if icon.is_thesvg_filled() {
                thesvg_count += 1;
                assert!(
                    !svg.contains("stroke-linecap=\"butt\""),
                    "{path} must use round linecap"
                );
                assert!(
                    !svg.contains("stroke-linejoin=\"miter\""),
                    "{path} must use round linejoin"
                );
                assert!(
                    svg.contains("stroke-linecap=\"round\"")
                        && svg.contains("stroke-linejoin=\"round\""),
                    "{path} must specify round cap and join"
                );
                assert!(
                    svg.contains("stroke-width=\"1.75\"") || svg.contains("stroke-width=\"2.28\""),
                    "{path} must keep optical balanced stroke-width"
                );
            } else {
                fallback_count += 1;
                assert!(
                    svg.contains("stroke=\"currentColor\""),
                    "{path} fallback must inherit theme color"
                );
                assert!(
                    svg.contains("stroke-width=\"1.5\""),
                    "{path} fallback must keep 1.5 stroke-width"
                );
            }
        }

        assert_eq!(thesvg_count, 57);
        assert_eq!(fallback_count, 3);
        assert!(load_lucide_asset("icons/lucide/not-included.svg").is_none());
    }

    #[test]
    fn os_brand_icons_resolve_and_inherit_color() {
        assert_eq!(list_os_assets().len(), 2);
        let win = std::str::from_utf8(load_os_asset(OS_WINDOWS_PATH).expect("windows icon"))
            .expect("valid utf-8");
        assert!(win.contains("<svg") && win.contains("#F1511B") && win.contains("#00ADEF"));
        let linux = std::str::from_utf8(load_os_asset(OS_LINUX_PATH).expect("linux icon"))
            .expect("valid utf-8");
        assert!(linux.contains("<svg") && linux.contains("linearGradient"));
        assert!(load_os_asset("icons/os/unknown.svg").is_none());
    }

    #[test]
    fn connector_brand_icons_resolve_and_are_valid_svgs() {
        assert_eq!(list_brand_assets().len(), 20);
        assert_eq!(
            ConnectorBrandIcon::from_key("github"),
            Some(ConnectorBrandIcon::Github)
        );
        assert!(ConnectorBrandIcon::from_key("unknown-brand").is_none());
        assert!(ConnectorBrandIcon::Chrome.is_multicolor());
        assert!(ConnectorBrandIcon::Figma.is_multicolor());
        assert!(!ConnectorBrandIcon::Github.is_multicolor());

        for brand in ConnectorBrandIcon::ALL {
            let path = brand.asset_path();
            let bytes = load_brand_asset(path).expect("brand icon must resolve");
            let svg = std::str::from_utf8(bytes).expect("brand svg must be valid utf-8");
            assert!(svg.contains("<svg") && svg.contains("</svg>"), "{path}");
            match brand {
                ConnectorBrandIcon::Chrome => {
                    for hex in ["#34A853", "#FBBC05", "#EA4335", "#4285F4"] {
                        assert!(svg.contains(hex), "chrome.svg missing {hex}");
                    }
                }
                ConnectorBrandIcon::Figma => {
                    for hex in ["#1ABCFE", "#0ACF83", "#FF7262", "#F24E1E", "#A259FF"] {
                        assert!(svg.contains(hex), "figma.svg missing {hex}");
                    }
                }
                _ => {
                    assert!(
                        svg.contains("fill=\"currentColor\""),
                        "{path} must use currentColor"
                    );
                }
            }
        }
        assert!(load_brand_asset("icons/brands/missing.svg").is_none());
    }

    #[test]
    fn icon_semantic_tints_adapt_to_all_themes() {
        for theme in crate::theme::ArkeTheme::ALL {
            let p = FmPalette::for_arke_theme(theme);
            assert_eq!(LucideIcon::Folder.semantic_tint(&p), Some(p.folder_yellow));
            assert_eq!(
                LucideIcon::FolderCode.semantic_tint(&p),
                Some(p.folder_yellow)
            );
            assert_eq!(LucideIcon::Trash.semantic_tint(&p), Some(p.danger));
            assert_eq!(LucideIcon::Shield.semantic_tint(&p), Some(p.warning));
            assert_eq!(LucideIcon::Terminal.semantic_tint(&p), Some(p.fav_music));
            assert_eq!(LucideIcon::ChevronDown.semantic_tint(&p), None);
            assert_eq!(LucideIcon::X.semantic_tint(&p), None);
            assert_eq!(LucideIcon::Search.semantic_color(&p), p.text_muted());
        }
    }

    #[test]
    fn agent_brand_icons_resolve_and_inherit_color() {
        assert_eq!(list_agent_assets().len(), 4);
        assert_eq!(agent_icon_path("Claude Code"), AGENT_CLAUDE_PATH);
        assert_eq!(agent_icon_path("Codex"), AGENT_CODEX_PATH);
        assert_eq!(agent_icon_path("Pi"), AGENT_PI_PATH);
        assert_eq!(agent_icon_path("Unknown"), LucideIcon::Bot.asset_path());
        assert_eq!(agent_icon_path("CLAUDE CODE"), AGENT_CLAUDE_PATH);
        assert_eq!(agent_icon_path("OpenAI GPT"), AGENT_CODEX_PATH);
        assert_eq!(agent_icon_path("SPIDER"), AGENT_PI_PATH);
        assert_eq!(agent_icon_path("中文代理"), LucideIcon::Bot.asset_path());

        for path in list_agent_assets() {
            let bytes = load_agent_asset(path).expect("agent icon must resolve");
            let svg = std::str::from_utf8(bytes).expect("agent svg must be valid utf-8");
            assert!(svg.contains("<svg"), "{path} missing <svg>");
            if path == AGENT_PI_COLOR_PATH {
                for hex in ["#F09082", "#4D9ABF", "#F1BE58"] {
                    assert!(svg.contains(hex), "{path} missing color {hex}");
                }
            } else {
                assert!(
                    svg.contains("fill=\"currentColor\""),
                    "{path} must use currentColor"
                );
            }
            assert!(svg.contains("</svg>"), "{path} missing </svg>");
        }
    }
}
