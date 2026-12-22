use gpui::{svg, Svg};

/// 按需嵌入的 Lucide 1.89.0 官方矢量图标（仅包含界面实际使用的 40 个图标，`stroke-width="1.5"`）。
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
    Bot => "bot",
    ChevronDown => "chevron-down",
    ChevronRight => "chevron-right",
    ChevronUp => "chevron-up",
    ClipboardPaste => "clipboard-paste",
    Columns2 => "columns-2",
    Columns3 => "columns-3",
    Ellipsis => "ellipsis",
    FileText => "file-text",
    Folder => "folder",
    FolderCode => "folder-code",
    FolderPlus => "folder-plus",
    GripVertical => "grip-vertical",
    HardDrive => "hard-drive",
    House => "house",
    Laptop => "laptop",
    LayoutGrid => "layout-grid",
    LayoutList => "layout-list",
    List => "list",
    Minus => "minus",
    Moon => "moon",
    PanelLeft => "panel-left",
    PanelRight => "panel-right",
    Pencil => "pencil",
    Pin => "pin",
    Plus => "plus",
    Search => "search",
    Settings => "settings",
    Square => "square",
    SquareCheck => "square-check",
    Star => "star",
    Sun => "sun",
    Terminal => "terminal",
    TextAlignJustify => "text-align-justify",
    Trash => "trash",
    Undo2 => "undo-2",
    X => "x",
}

/// 创建按需加载的 Lucide GPUI SVG 元素（调用方须显式设置 `.size(...)` 与 `.text_color(...)`）。
pub fn lucide(icon: LucideIcon) -> Svg {
    svg().path(icon.asset_path())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_on_demand_lucide_icons_are_valid_thin_svgs() {
        let listed = list_lucide_assets();
        assert_eq!(listed.len(), 40);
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
}
