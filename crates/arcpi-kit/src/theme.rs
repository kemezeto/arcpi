use gpui::{point, px, rgb, rgba, BoxShadow, FontFeatures, FontWeight, Hsla, Rgba, Styled};
use std::sync::{Arc, OnceLock};

/// 组件库内置的明暗极性枚举（与业务层持久化模型解耦）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KitThemeMode {
    Light,
    Gray,
    #[default]
    Dark,
    Jade,
    Paper,
    Mist,
}

// --- Arke Typography (from arke-ui-src/theme.rs) ---

pub const WINDOWS_UI_FONT: &str = "Segoe UI Variable Text";
pub const WINDOWS_MONO_FONT: &str = "Cascadia Mono";

pub const FS_11: f32 = 11.0;
pub const FS_12: f32 = 12.0;
pub const FS_13: f32 = 13.0;
pub const FS_14: f32 = 14.0;
pub const FS_15: f32 = 15.0;
pub const FS_20: f32 = 20.0;
pub const FS_24: f32 = 24.0;

pub const FW_STRONG: FontWeight = FontWeight::SEMIBOLD;

// --- Arke Typography Role Helpers (from Arke-main/crates/ui/src/theme.rs) ---

pub fn type_page_title<E: Styled>(el: E) -> E {
    el.text_size(px(FS_24)).font_weight(FW_STRONG)
}

pub fn type_dialog_title<E: Styled>(el: E) -> E {
    el.text_size(px(FS_15)).font_weight(FW_STRONG)
}

pub fn type_page_section<E: Styled>(el: E) -> E {
    el.text_size(px(FS_15)).font_weight(FW_STRONG)
}

pub fn type_nav_group<E: Styled>(el: E) -> E {
    el.text_size(px(FS_14)).font_weight(FW_STRONG)
}

pub fn type_card_heading<E: Styled>(el: E) -> E {
    el.text_size(px(FS_13)).font_weight(FW_STRONG)
}

pub fn type_panel_label<E: Styled>(el: E) -> E {
    el.text_size(px(FS_12)).font_weight(FW_STRONG)
}

pub fn type_body<E: Styled>(el: E) -> E {
    el.text_size(px(FS_14))
}

pub fn type_dense<E: Styled>(el: E) -> E {
    el.text_size(px(FS_13))
}

pub fn type_caption<E: Styled>(el: E, palette: &FmPalette) -> E {
    el.text_size(px(FS_12)).text_color(palette.text_subtle())
}

pub fn type_detail<E: Styled>(el: E, palette: &FmPalette) -> E {
    el.text_size(px(FS_12)).text_color(palette.text_muted())
}

/// OpenType `tnum` 等宽数字特性，确保日期、大小与计数列垂直对齐。
pub fn ui_font_features() -> FontFeatures {
    static FEATURES: OnceLock<FontFeatures> = OnceLock::new();
    FEATURES
        .get_or_init(|| FontFeatures(Arc::new(vec![("tnum".to_owned(), 1)])))
        .clone()
}

/// 等宽终端连字 OpenType 特性（`calt` / `liga`），按需启用。
pub fn mono_ligature_features() -> FontFeatures {
    FontFeatures(Arc::new(vec![
        ("calt".to_owned(), 1),
        ("liga".to_owned(), 1),
    ]))
}

pub trait UiFont: Styled + Sized {
    #[must_use]
    fn ui_font(mut self) -> Self {
        let style = self.text_style();
        style.font_family = Some(WINDOWS_UI_FONT.into());
        style.font_features = Some(ui_font_features());
        self
    }

    #[must_use]
    fn mono_font(mut self) -> Self {
        self.text_style().font_family = Some(WINDOWS_MONO_FONT.into());
        self
    }
}

impl<T: Styled> UiFont for T {}

// --- Arke Spacing, Heights & Radii (outer - padding = inner) ---

pub const S_2: f32 = 2.0;
pub const S_4: f32 = 4.0;
pub const S_6: f32 = 6.0;
pub const S_8: f32 = 8.0;
pub const S_12: f32 = 12.0;
pub const S_16: f32 = 16.0;
pub const S_20: f32 = 20.0;
pub const S_24: f32 = 24.0;
pub const S_32: f32 = 32.0;

pub const H_BAR: f32 = 48.0;
pub const H_CTX: f32 = 44.0;
pub const H_HEADER: f32 = 30.0;
pub const H_ROW: f32 = 32.0;
pub const H_ROW_COMPACT: f32 = 24.0;
pub const H_ROW_SIDE: f32 = 32.0;
pub const H_CTL: f32 = 32.0;
pub const H_CTL_MD: f32 = 30.0;
pub const H_CTL_SM: f32 = 26.0;
pub const H_CTL_XS: f32 = 24.0;

pub const SIDEBAR_W: f32 = 248.0;
pub const RAIL_W: f32 = 52.0;
pub const PAPER_GAP: f32 = 4.0;
pub const R_PAPER: f32 = 8.0;
pub const R_ROW: f32 = 8.0;
pub const ROW_WASH_INSET: f32 = 2.0;
pub const LIST_INSET: f32 = 16.0;
pub const SIDE_RULE_H: f32 = 9.0;

pub const R_4: f32 = 4.0;
pub const R_8: f32 = 8.0;
pub const R_12: f32 = 12.0;
pub const R_FULL: f32 = 999.0;
pub const SEGMENT_RADIUS: f32 = R_8 - S_2;
pub const MENU_INSET: f32 = 4.0;
pub const DIALOG_PAD: f32 = 20.0;
pub const DIALOG_GAP: f32 = 12.0;
pub const SWITCH_W: f32 = 40.0;
pub const SWITCH_H: f32 = 20.0;
pub const SWITCH_THUMB: f32 = 14.0;

pub const ICON_SM: f32 = 12.0;
pub const ICON: f32 = 16.0;
pub const ICON_LG: f32 = 20.0;

pub const TILE_H: f32 = 56.0;
pub const TILE_ICON: f32 = 20.0;

pub const DIALOG_W: f32 = 420.0;
pub const DIALOG_W_WIDE: f32 = 520.0;

// --- Three Arke Raw Palettes (Dark / Gray / Light) ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ArkeTheme {
    #[default]
    Dark,
    Gray,
    Light,
    /// 墨玉：深蓝黑底 + 青玉强调
    Jade,
    /// 宣纸：暖纸底 + 柿褐强调
    Paper,
    /// 雾蓝：冷灰蓝底 + 钴蓝强调
    Mist,
}

impl ArkeTheme {
    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "深邃暗色",
            Self::Gray => "经典柔灰",
            Self::Light => "明亮浅色",
            Self::Jade => "墨玉",
            Self::Paper => "宣纸",
            Self::Mist => "雾蓝",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Dark => "石墨黑与暖橙",
            Self::Gray => "中性灰与暖橙",
            Self::Light => "明亮纸面与赭橙",
            Self::Jade => "深蓝黑与青玉",
            Self::Paper => "暖纸与柿褐",
            Self::Mist => "冷灰蓝与钴蓝",
        }
    }

    pub fn from_mode(mode: KitThemeMode) -> Self {
        match mode {
            KitThemeMode::Dark => Self::Dark,
            KitThemeMode::Gray => Self::Gray,
            KitThemeMode::Light => Self::Light,
            KitThemeMode::Jade => Self::Jade,
            KitThemeMode::Paper => Self::Paper,
            KitThemeMode::Mist => Self::Mist,
        }
    }

    pub fn to_mode(self) -> KitThemeMode {
        match self {
            Self::Light => KitThemeMode::Light,
            Self::Gray => KitThemeMode::Gray,
            Self::Dark => KitThemeMode::Dark,
            Self::Jade => KitThemeMode::Jade,
            Self::Paper => KitThemeMode::Paper,
            Self::Mist => KitThemeMode::Mist,
        }
    }

    pub fn is_dark(self) -> bool {
        !matches!(self, Self::Light | Self::Paper | Self::Mist)
    }

    pub const ALL: [Self; 6] = [
        Self::Dark,
        Self::Gray,
        Self::Light,
        Self::Jade,
        Self::Paper,
        Self::Mist,
    ];
}

#[derive(Debug, Clone, Copy)]
struct RawPalette {
    ground: Rgba,
    surface: Rgba,
    overlay: Rgba,
    ink: Rgba,
    signal: Rgba,
    danger: Rgba,
    danger_surface: Rgba,
    synced: Rgba,
    diff_unique: Rgba,
    diff_changed: Rgba,
    on_signal: Rgba,
    veil: Rgba,
    a_muted: f32,
    a_subtle: f32,
    a_disabled: f32,
    a_line: f32,
    a_line_strong: f32,
    a_wash: f32,
    a_wash_strong: f32,
    a_signal_wash: f32,
    a_selected: f32,
    selection: f32,
}

fn alpha(color: Rgba, a: f32) -> Rgba {
    Rgba { a, ..color }
}

fn hairline(color: Rgba) -> BoxShadow {
    BoxShadow {
        color: color.into(),
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(0.0),
        spread_radius: px(1.0),
        inset: false,
    }
}

fn inner_hairline(color: Rgba) -> BoxShadow {
    BoxShadow {
        inset: true,
        ..hairline(color)
    }
}

fn drop_shadow(color: Rgba, y: f32, blur: f32) -> BoxShadow {
    BoxShadow {
        color: color.into(),
        offset: point(px(0.0), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.0),
        inset: false,
    }
}

/// 语义设计令牌集（直接对齐 `arke-ui-src/theme.rs`）。
#[derive(Debug, Clone, Copy)]
pub struct FmPalette {
    pub theme: ArkeTheme,
    pub is_dark: bool,
    raw: RawPalette,
    // 仅保留没有同名语义方法的字段；颜色优先通过方法读取，避免字段/方法取值漂移
    pub brand: Rgba,
    pub folder_yellow: Rgba,
    pub on_accent: Rgba,
    pub success: Rgba,
    pub warning: Rgba,
    pub danger: Rgba,
    pub danger_surface: Rgba,
    // 3×2 常用项目语义色（克制统一的明度与彩度，对齐 Arke place_tint）
    pub fav_desktop: Rgba,
    pub fav_downloads: Rgba,
    pub fav_docs: Rgba,
    pub fav_pictures: Rgba,
    pub fav_music: Rgba,
    pub fav_videos: Rgba,
}

impl FmPalette {
    pub fn for_theme(mode: KitThemeMode) -> Self {
        Self::for_arke_theme(ArkeTheme::from_mode(mode))
    }

    pub fn for_arke_theme(theme: ArkeTheme) -> Self {
        let raw = match theme {
            ArkeTheme::Dark => RawPalette {
                ground: rgb(0x101012),
                surface: rgb(0x18191b),
                overlay: rgb(0x222326),
                ink: rgb(0xcdd0d5),
                signal: rgb(0xfb923c),
                danger: rgb(0xf07a8c),
                danger_surface: rgb(0x331e20),
                synced: rgb(0x6ccb5f),
                diff_unique: rgb(0x60cdff),
                diff_changed: rgb(0xf2c661),
                on_signal: rgb(0x1a0f0a),
                veil: rgb(0x000000),
                a_muted: 0.77,
                a_subtle: 0.58,
                a_disabled: 0.34,
                a_line: 0.08,
                a_line_strong: 0.16,
                a_wash: 0.045,
                a_wash_strong: 0.08,
                a_signal_wash: 0.10,
                a_selected: 0.20,
                selection: 0.11,
            },
            ArkeTheme::Gray => RawPalette {
                ground: rgb(0x1c1c1c),
                surface: rgb(0x272727),
                overlay: rgb(0x353535),
                ink: rgb(0xf3f3f3),
                signal: rgb(0xfb923c),
                danger: rgb(0xf07a8c),
                danger_surface: rgb(0x442726),
                synced: rgb(0x6ccb5f),
                diff_unique: rgb(0x60cdff),
                diff_changed: rgb(0xf2c661),
                on_signal: rgb(0x1a0f0a),
                veil: rgb(0x000000),
                a_muted: 0.70,
                a_subtle: 0.52,
                a_disabled: 0.32,
                a_line: 0.09,
                a_line_strong: 0.20,
                a_wash: 0.05,
                a_wash_strong: 0.09,
                a_signal_wash: 0.15,
                a_selected: 0.20,
                selection: 0.11,
            },
            ArkeTheme::Light => RawPalette {
                ground: rgb(0xf3f3f3),
                surface: rgb(0xfbfbfb),
                overlay: rgb(0xffffff),
                ink: rgb(0x1b1b1b),
                signal: rgb(0xc2410c),
                danger: rgb(0xc4314b),
                danger_surface: rgb(0xfde7e9),
                synced: rgb(0x107c10),
                diff_unique: rgb(0x0a5aa4),
                diff_changed: rgb(0x875000),
                on_signal: rgb(0xffffff),
                veil: rgb(0x141414),
                a_muted: 0.78,
                a_subtle: 0.63,
                a_disabled: 0.36,
                a_line: 0.10,
                a_line_strong: 0.22,
                a_wash: 0.045,
                a_wash_strong: 0.08,
                a_signal_wash: 0.12,
                a_selected: 0.12,
                selection: 0.10,
            },
            ArkeTheme::Jade => RawPalette {
                ground: rgb(0x0d1117),
                surface: rgb(0x151b23),
                overlay: rgb(0x1d2631),
                ink: rgb(0xd7dee8),
                signal: rgb(0x4fb3a5),
                danger: rgb(0xf07178),
                danger_surface: rgb(0x2e1a20),
                synced: rgb(0x7bd88f),
                diff_unique: rgb(0x7aa2f7),
                diff_changed: rgb(0xe0af68),
                on_signal: rgb(0x071411),
                veil: rgb(0x000000),
                a_muted: 0.76,
                a_subtle: 0.57,
                a_disabled: 0.34,
                a_line: 0.09,
                a_line_strong: 0.17,
                a_wash: 0.05,
                a_wash_strong: 0.09,
                a_signal_wash: 0.12,
                a_selected: 0.20,
                selection: 0.11,
            },
            ArkeTheme::Paper => RawPalette {
                ground: rgb(0xf4efe6),
                surface: rgb(0xfcf9f2),
                overlay: rgb(0xffffff),
                ink: rgb(0x2b2620),
                signal: rgb(0xb45309),
                danger: rgb(0xb4233c),
                danger_surface: rgb(0xfbe9ec),
                synced: rgb(0x2e7d4f),
                diff_unique: rgb(0x2f5d8a),
                diff_changed: rgb(0x8a5a00),
                on_signal: rgb(0xffffff),
                veil: rgb(0x141414),
                a_muted: 0.78,
                a_subtle: 0.62,
                a_disabled: 0.36,
                a_line: 0.10,
                a_line_strong: 0.22,
                a_wash: 0.045,
                a_wash_strong: 0.08,
                a_signal_wash: 0.12,
                a_selected: 0.12,
                selection: 0.10,
            },
            ArkeTheme::Mist => RawPalette {
                ground: rgb(0xe9eff5),
                surface: rgb(0xf6f9fc),
                overlay: rgb(0xffffff),
                ink: rgb(0x1d2935),
                signal: rgb(0x2563eb),
                danger: rgb(0xc93c55),
                danger_surface: rgb(0xfbe7eb),
                synced: rgb(0x1f8a70),
                diff_unique: rgb(0x0f6cbd),
                diff_changed: rgb(0x8a6100),
                on_signal: rgb(0xffffff),
                veil: rgb(0x141414),
                a_muted: 0.78,
                a_subtle: 0.62,
                a_disabled: 0.36,
                a_line: 0.10,
                a_line_strong: 0.22,
                a_wash: 0.04,
                a_wash_strong: 0.075,
                a_signal_wash: 0.11,
                a_selected: 0.12,
                selection: 0.10,
            },
        };

        let is_dark = theme.is_dark();
        let (fav_desktop, fav_downloads, fav_docs, fav_pictures, fav_music, fav_videos) = if is_dark
        {
            (
                rgb(0x63b3ed),
                rgb(0x68c48d),
                rgb(0x9b9ef5),
                rgb(0xdf82ba),
                rgb(0x5bc8c2),
                rgb(0xe8936d),
            )
        } else {
            (
                rgb(0x2271b3),
                rgb(0x28844f),
                rgb(0x5b5ec7),
                rgb(0xb03a83),
                rgb(0x1e837e),
                rgb(0xc4512b),
            )
        };

        Self {
            theme,
            is_dark,
            raw,
            brand: raw.signal,
            folder_yellow: match theme {
                ArkeTheme::Jade => rgb(0xd9b25f),
                ArkeTheme::Paper => rgb(0xd4922a),
                ArkeTheme::Mist => rgb(0xd9a441),
                ArkeTheme::Dark | ArkeTheme::Gray => rgb(0xe5a94c),
                ArkeTheme::Light => rgb(0xd4922a),
            },
            on_accent: raw.on_signal,
            success: raw.synced,
            warning: raw.diff_changed,
            danger: raw.danger,
            danger_surface: raw.danger_surface,
            fav_desktop,
            fav_downloads,
            fav_docs,
            fav_pictures,
            fav_music,
            fav_videos,
        }
    }

    // --- Semantic Surfaces & Text (1:1 Arke naming) ---

    pub fn frame(&self) -> Rgba {
        self.raw.ground
    }

    pub fn surface(&self) -> Rgba {
        self.raw.surface
    }

    pub fn overlay(&self) -> Rgba {
        self.raw.overlay
    }

    pub fn card(&self) -> Rgba {
        if self.is_dark {
            rgba(0xffffff0b)
        } else {
            rgba(0xffffffcc)
        }
    }

    /// 侧栏当前激活位置填充色（对齐 Arke `here_fill`：亮色纸面抬升、暗色轻抬升）。
    pub fn here_fill(&self) -> Rgba {
        self.overlay()
    }

    /// 侧栏当前激活位置纤细描边（对齐 Arke `here_line`：暗色 12% 墨色，亮色标准发丝线）。
    pub fn here_line(&self) -> Rgba {
        if self.is_dark {
            alpha(self.raw.ink, 0.12)
        } else {
            self.line()
        }
    }

    pub fn text(&self) -> Rgba {
        self.raw.ink
    }

    pub fn text_muted(&self) -> Rgba {
        alpha(self.raw.ink, self.raw.a_muted)
    }

    pub fn text_subtle(&self) -> Rgba {
        alpha(self.raw.ink, self.raw.a_subtle)
    }

    pub fn text_disabled(&self) -> Rgba {
        alpha(self.raw.ink, self.raw.a_disabled)
    }

    pub fn line(&self) -> Rgba {
        alpha(self.raw.ink, self.raw.a_line)
    }

    pub fn line_strong(&self) -> Rgba {
        alpha(self.raw.ink, self.raw.a_line_strong)
    }

    pub fn wash(&self) -> Rgba {
        alpha(self.raw.ink, self.raw.a_wash)
    }

    pub fn wash_strong(&self) -> Rgba {
        alpha(self.raw.ink, self.raw.a_wash_strong)
    }

    pub fn selection(&self) -> Rgba {
        alpha(self.raw.ink, self.raw.selection)
    }

    pub fn signal(&self) -> Rgba {
        self.raw.signal
    }

    pub fn signal_wash(&self) -> Rgba {
        alpha(self.raw.signal, self.raw.a_signal_wash)
    }

    pub fn signal_line(&self) -> Rgba {
        alpha(self.raw.signal, 0.55)
    }

    pub fn active_paper_tint(&self) -> Rgba {
        alpha(self.raw.signal, if self.is_dark { 0.05 } else { 0.035 })
    }

    pub fn list_selection(&self, focused: bool) -> Rgba {
        if focused {
            alpha(self.raw.signal, self.raw.a_selected)
        } else {
            self.wash_strong()
        }
    }

    pub fn row_selected_bg(&self) -> Rgba {
        self.list_selection(true)
    }

    pub fn row_hover_bg(&self) -> Rgba {
        self.wash()
    }

    pub fn danger_wash(&self, strong: bool) -> Rgba {
        let a = match (strong, self.is_dark) {
            (false, true) => 0.12,
            (false, false) => 0.07,
            (true, true) => 0.30,
            (true, false) => 0.18,
        };
        alpha(self.raw.danger, a)
    }

    pub fn diff_unique(&self) -> Rgba {
        self.raw.diff_unique
    }

    // --- Semantic Agent / Syntax / Diff colors (theme-aware) ---

    pub fn agent_claude(&self) -> Rgba {
        rgb(0xd97757)
    }

    pub fn agent_codex(&self) -> Rgba {
        rgb(0x60a5fa)
    }

    pub fn agent_pi(&self) -> Rgba {
        rgb(0xa78bfa)
    }

    pub fn agent_color(&self, agent: &str) -> Rgba {
        use crate::icons::{contains_ascii_ignore_case as contains, has_ascii_token};
        if contains(agent, "claude") {
            self.agent_claude()
        } else if contains(agent, "codex")
            || contains(agent, "openai")
            || contains(agent, "chatgpt")
        {
            if self.is_dark {
                rgb(0x3B82F6)
            } else {
                rgb(0x2563EB)
            }
        } else if contains(agent, "gemini") {
            rgb(0x4285F4)
        } else if contains(agent, "opencode") || contains(agent, "open code") {
            rgb(0x10B981)
        } else if contains(agent, "copilot") {
            rgb(0x8B5CF6)
        } else if contains(agent, "qwen") {
            rgb(0x6366F1)
        } else if contains(agent, "kimi") {
            rgb(0x06B6D4)
        } else if contains(agent, "cursor") {
            rgb(0xF59E0B)
        } else if contains(agent, "codebuddy") {
            rgb(0x0EA5E9)
        } else if contains(agent, "trae") {
            rgb(0xEC4899)
        } else if has_ascii_token(agent, "acp") {
            rgb(0x64748B)
        } else if has_ascii_token(agent, "pi") {
            rgb(0x4D9ABF)
        } else {
            self.text_muted()
        }
    }

    pub fn syntax_keyword(&self) -> Rgba {
        if self.is_dark {
            rgb(0xc4b5fd)
        } else {
            rgb(0x6d28d9)
        }
    }

    pub fn syntax_string(&self) -> Rgba {
        if self.is_dark {
            rgb(0x86efac)
        } else {
            rgb(0x15803d)
        }
    }

    pub fn syntax_comment(&self) -> Rgba {
        if self.is_dark {
            rgb(0x94a3b8)
        } else {
            rgb(0x64748b)
        }
    }

    pub fn syntax_number(&self) -> Rgba {
        if self.is_dark {
            rgb(0xfbbf24)
        } else {
            rgb(0xb45309)
        }
    }

    pub fn inline_code(&self) -> Rgba {
        if self.is_dark {
            rgb(0x93c5fd)
        } else {
            rgb(0x1d4ed8)
        }
    }

    pub fn cyan(&self) -> Rgba {
        if self.is_dark {
            rgb(0x38bdf8)
        } else {
            rgb(0x0284c7)
        }
    }

    pub fn teal(&self) -> Rgba {
        if self.is_dark {
            rgb(0x2dd4bf)
        } else {
            rgb(0x0d9488)
        }
    }

    pub fn pink(&self) -> Rgba {
        if self.is_dark {
            rgb(0xf472b6)
        } else {
            rgb(0xdb2777)
        }
    }

    pub fn diff_add_fg(&self) -> Rgba {
        if self.is_dark {
            rgb(0x4ade80)
        } else {
            rgb(0x15803d)
        }
    }

    pub fn diff_remove_fg(&self) -> Rgba {
        if self.is_dark {
            rgb(0xf87171)
        } else {
            rgb(0xb91c1c)
        }
    }

    pub fn diff_add_soft(&self) -> Rgba {
        if self.is_dark {
            rgb(0x34d399)
        } else {
            rgb(0x059669)
        }
    }

    pub fn diff_add_bg(&self) -> Rgba {
        if self.is_dark {
            rgba(0x22c55e1a)
        } else {
            rgba(0xdcfce7b0)
        }
    }

    pub fn diff_remove_bg(&self) -> Rgba {
        if self.is_dark {
            rgba(0xef44441a)
        } else {
            rgba(0xfee2e2b0)
        }
    }

    pub fn veil(&self) -> Rgba {
        alpha(self.raw.veil, 0.32)
    }

    pub fn scrim(&self) -> Rgba {
        alpha(self.raw.veil, 0.22)
    }

    pub fn clear(&self) -> Hsla {
        Hsla::from(alpha(self.raw.ink, 0.0))
    }

    pub fn segment_track(&self) -> Rgba {
        if self.is_dark {
            rgba(0x00000038)
        } else {
            alpha(self.raw.ink, 0.06)
        }
    }

    pub fn segment_thumb(&self) -> Rgba {
        self.raw.overlay
    }

    // --- Two-tone & Layered Amber Folder Colors (original approximation) ---

    pub fn folder_back(&self) -> Rgba {
        if self.is_dark {
            rgb(0xc98a2e)
        } else {
            rgb(0xc28121)
        }
    }

    pub fn folder_front(&self) -> Rgba {
        if self.is_dark {
            rgb(0xe8af4a)
        } else {
            rgb(0xe3a53a)
        }
    }

    pub fn folder_paper(&self) -> Rgba {
        if self.is_dark {
            rgb(0xe9ecf0)
        } else {
            rgb(0xffffff)
        }
    }

    pub fn folder_lip(&self) -> Rgba {
        rgba(0xfff4cc66)
    }

    // --- Layered Shadows (1:1 Arke BoxShadow specs) ---

    pub fn elev_1(&self) -> Vec<BoxShadow> {
        vec![hairline(self.line())]
    }

    pub fn elev_2(&self) -> Vec<BoxShadow> {
        let drop = drop_shadow(
            alpha(self.raw.veil, if self.is_dark { 0.18 } else { 0.06 }),
            4.0,
            32.0,
        );
        if self.is_dark {
            vec![
                hairline(rgba(0x00000073)),
                drop,
                inner_hairline(self.line()),
            ]
        } else {
            vec![hairline(self.line()), drop]
        }
    }

    pub fn elev_float(&self) -> Vec<BoxShadow> {
        if self.is_dark {
            vec![
                drop_shadow(alpha(self.raw.veil, 0.22), 1.0, 2.0),
                drop_shadow(alpha(self.raw.veil, 0.18), 3.0, 6.0),
                inner_hairline(alpha(self.raw.ink, 0.14)),
            ]
        } else {
            vec![
                drop_shadow(alpha(self.raw.veil, 0.14), 0.0, 1.5),
                drop_shadow(alpha(self.raw.veil, 0.08), 2.0, 5.0),
            ]
        }
    }

    pub fn elev_menu(&self) -> Vec<BoxShadow> {
        if self.is_dark {
            vec![
                drop_shadow(alpha(self.raw.veil, 0.22), 1.0, 2.0),
                drop_shadow(alpha(self.raw.veil, 0.24), 6.0, 12.0),
                inner_hairline(alpha(self.raw.ink, 0.10)),
            ]
        } else {
            vec![
                drop_shadow(alpha(self.raw.veil, 0.16), 0.0, 1.5),
                drop_shadow(alpha(self.raw.veil, 0.12), 3.0, 10.0),
            ]
        }
    }

    pub fn elev_3(&self) -> Vec<BoxShadow> {
        if self.is_dark {
            vec![
                drop_shadow(alpha(self.raw.veil, 0.35), 1.0, 3.0),
                drop_shadow(alpha(self.raw.veil, 0.40), 6.0, 12.0),
                inner_hairline(alpha(self.raw.ink, 0.14)),
            ]
        } else {
            vec![
                drop_shadow(alpha(self.raw.veil, 0.16), 0.0, 2.0),
                drop_shadow(alpha(self.raw.veil, 0.16), 3.0, 8.0),
            ]
        }
    }

    pub fn elev_thumb(&self) -> Vec<BoxShadow> {
        vec![
            hairline(self.line()),
            drop_shadow(
                alpha(self.raw.veil, if self.is_dark { 0.30 } else { 0.08 }),
                1.0,
                2.0,
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arke_radius_nesting_and_palettes_match_design_tokens() {
        assert_eq!(SEGMENT_RADIUS, R_8 - S_2);
        assert_eq!(R_12 - MENU_INSET, R_8);
        assert_eq!((SWITCH_W, SWITCH_H, SWITCH_THUMB), (40.0, 20.0, 14.0));
        assert_eq!(
            (FS_11, FS_12, FS_13, FS_14, FS_15, FS_20, FS_24),
            (11.0, 12.0, 13.0, 14.0, 15.0, 20.0, 24.0)
        );
        assert_eq!(H_BAR, 48.0);
        assert_eq!(SIDEBAR_W, 248.0);
        assert_eq!(RAIL_W, 52.0);
        assert_eq!(PAPER_GAP, 4.0);
        assert_eq!(R_PAPER, 8.0);

        let dark = FmPalette::for_arke_theme(ArkeTheme::Dark);
        assert!(dark.is_dark);
        assert_eq!(dark.frame(), rgb(0x101012));
        assert_eq!(dark.surface(), rgb(0x18191b));
        assert_eq!(dark.overlay(), rgb(0x222326));
        assert_eq!(dark.signal(), rgb(0xfb923c));
        assert_eq!(dark.elev_2().len(), 3);
        assert_eq!(dark.elev_3().len(), 3);

        let gray = FmPalette::for_arke_theme(ArkeTheme::Gray);
        assert!(gray.is_dark);
        assert_eq!(gray.frame(), rgb(0x1c1c1c));
        assert_eq!(gray.surface(), rgb(0x272727));

        let light = FmPalette::for_arke_theme(ArkeTheme::Light);
        assert!(!light.is_dark);
        assert_eq!(light.frame(), rgb(0xf3f3f3));
        assert_eq!(light.signal(), rgb(0xc2410c));
        assert_eq!(light.elev_2().len(), 2);

        let jade = FmPalette::for_arke_theme(ArkeTheme::Jade);
        assert!(jade.is_dark);
        assert_eq!(jade.frame(), rgb(0x0d1117));
        assert_eq!(jade.surface(), rgb(0x151b23));
        assert_eq!(jade.overlay(), rgb(0x1d2631));
        assert_eq!(jade.signal(), rgb(0x4fb3a5));
        assert_eq!(jade.folder_yellow, rgb(0xd9b25f));

        let paper = FmPalette::for_arke_theme(ArkeTheme::Paper);
        assert!(!paper.is_dark);
        assert_eq!(paper.frame(), rgb(0xf4efe6));
        assert_eq!(paper.surface(), rgb(0xfcf9f2));
        assert_eq!(paper.signal(), rgb(0xb45309));

        let mist = FmPalette::for_arke_theme(ArkeTheme::Mist);
        assert!(!mist.is_dark);
        assert_eq!(mist.frame(), rgb(0xe9eff5));
        assert_eq!(mist.surface(), rgb(0xf6f9fc));
        assert_eq!(mist.signal(), rgb(0x2563eb));

        let mut frames = std::collections::HashSet::new();
        for theme in ArkeTheme::ALL {
            let palette = FmPalette::for_arke_theme(theme);
            assert!(frames.insert(format!("{:?}", palette.frame())));
            assert_ne!(palette.signal(), palette.frame());
            assert_ne!(palette.on_accent, palette.signal());
            assert!(!theme.label().is_empty());
            assert!(!theme.description().is_empty());
        }
    }

    #[test]
    fn palette_text_tokens_stay_distinct_and_ordered() {
        for theme in ArkeTheme::ALL {
            let p = FmPalette::for_arke_theme(theme);
            assert!(p.raw.a_muted > p.raw.a_subtle);
            assert_eq!(p.text_muted(), alpha(p.raw.ink, p.raw.a_muted));
            assert_eq!(p.text_subtle(), alpha(p.raw.ink, p.raw.a_subtle));
            assert_ne!(p.text_muted(), p.text_subtle());
            assert_eq!(p.text_disabled(), alpha(p.raw.ink, p.raw.a_disabled));
        }
    }

    #[test]
    fn kit_theme_modes_roundtrip_all_three_themes() {
        for theme in ArkeTheme::ALL {
            let mode = theme.to_mode();
            assert_eq!(ArkeTheme::from_mode(mode), theme);
            assert_eq!(
                FmPalette::for_theme(mode).frame(),
                FmPalette::for_arke_theme(theme).frame()
            );
            assert_eq!(
                FmPalette::for_theme(mode).surface(),
                FmPalette::for_arke_theme(theme).surface()
            );
        }
        assert_eq!(KitThemeMode::default(), KitThemeMode::Dark);
    }
}
