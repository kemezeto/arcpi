use gpui::{svg, Svg};

/// 按需嵌入的 Lucide 1.89.0 官方矢量图标（仅包含界面实际使用的 55 个图标，`stroke-width="1.5"`）。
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
    Cpu => "cpu",
    Ellipsis => "ellipsis",
    FileText => "file-text",
    Folder => "folder",
    FolderCode => "folder-code",
    FolderPlus => "folder-plus",
    Globe => "globe",
    GripVertical => "grip-vertical",
    HardDrive => "hard-drive",
    House => "house",
    Info => "info",
    KeyRound => "key-round",
    Keyboard => "keyboard",
    Laptop => "laptop",
    LayoutGrid => "layout-grid",
    LayoutList => "layout-list",
    List => "list",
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
    Wrench => "wrench",
    X => "x",
}

/// 创建按需加载的 Lucide GPUI SVG 元素（调用方须显式设置 `.size(...)` 与 `.text_color(...)`）。
pub fn lucide(icon: LucideIcon) -> Svg {
    svg().path(icon.asset_path())
}

const AGENT_CLAUDE_PATH: &str = "icons/agents/claude.svg";
const AGENT_CODEX_PATH: &str = "icons/agents/codex.svg";
const AGENT_PI_PATH: &str = "icons/agents/pi.svg";
const AGENT_CLAUDE_SVG: &[u8] = include_bytes!("../../../assets/icons/agents/claude.svg");
const AGENT_CODEX_SVG: &[u8] = include_bytes!("../../../assets/icons/agents/codex.svg");
const AGENT_PI_SVG: &[u8] = include_bytes!("../../../assets/icons/agents/pi.svg");

/// 根据 Agent 名称返回对应品牌图标的资源路径。
pub fn agent_icon_path(agent: &str) -> &'static str {
    let lower = agent.to_lowercase();
    if lower.contains("claude") {
        AGENT_CLAUDE_PATH
    } else if lower.contains("codex") || lower.contains("openai") {
        AGENT_CODEX_PATH
    } else if lower.contains("pi") {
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
        _ => None,
    }
}

pub fn list_agent_assets() -> Vec<&'static str> {
    vec![AGENT_CLAUDE_PATH, AGENT_CODEX_PATH, AGENT_PI_PATH]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_on_demand_lucide_icons_are_valid_thin_svgs() {
        let listed = list_lucide_assets();
        assert_eq!(listed.len(), 55);
        assert_eq!(listed.len(), LucideIcon::ALL.len());

        for icon in LucideIcon::ALL {
            let path = icon.asset_path();
            let bytes = load_lucide_asset(path).expect("icon asset path must resolve");
            let svg = std::str::from_utf8(bytes).expect("icon svg must be valid utf-8");
            assert!(svg.contains("<svg"), "{path} missing <svg>");
            assert!(
                svg.contains("stroke=\"currentColor\""),
                "{path} must inherit theme color"
            );
            assert!(
                svg.contains("stroke-width=\"1.5\""),
                "{path} must use refined 1.5 stroke-width"
            );
            assert!(svg.contains("</svg>"), "{path} missing </svg>");
        }

        assert!(load_lucide_asset("icons/lucide/not-included.svg").is_none());
    }

    #[test]
    fn agent_brand_icons_resolve_and_inherit_color() {
        assert_eq!(list_agent_assets().len(), 3);
        assert_eq!(agent_icon_path("Claude Code"), AGENT_CLAUDE_PATH);
        assert_eq!(agent_icon_path("Codex"), AGENT_CODEX_PATH);
        assert_eq!(agent_icon_path("Pi"), AGENT_PI_PATH);
        assert_eq!(agent_icon_path("Unknown"), LucideIcon::Bot.asset_path());

        for path in list_agent_assets() {
            let bytes = load_agent_asset(path).expect("agent icon must resolve");
            let svg = std::str::from_utf8(bytes).expect("agent svg must be valid utf-8");
            assert!(svg.contains("<svg"), "{path} missing <svg>");
            assert!(
                svg.contains("fill=\"currentColor\""),
                "{path} must use currentColor"
            );
            assert!(svg.contains("</svg>"), "{path} missing </svg>");
        }
    }
}
