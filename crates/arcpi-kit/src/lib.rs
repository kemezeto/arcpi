//! `arcpi-kit` — 零业务依赖的通用 GPUI 设计系统与自研组件库。
//!
//! 仅依赖 `gpui`，可直接跨项目复用：主题令牌、阻尼弹簧动效、滑动悬停高亮、
//! 按需矢量图标、通用交互控件与原生 IME 文本输入引擎。

pub mod components;
pub mod file_icons;
pub mod glide_fill;
pub mod icons;
pub mod input;
pub mod motion;
pub mod outline_rail;
pub mod reorder;
pub mod theme;

pub use icons::{
    agent_icon_path, list_agent_assets, list_lucide_assets, list_os_assets, load_agent_asset,
    load_lucide_asset, load_os_asset, lucide, LucideIcon, OsBrandIcon,
};
pub use input::{TextFieldHost, TextFieldState};
pub use outline_rail::{OutlineItem, OutlineRailHost, OutlineRailProps, OutlineRailState};
pub use theme::{ArkeTheme, FmPalette, KitThemeMode};
