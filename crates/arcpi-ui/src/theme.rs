use arcpi_contract::SessionStatus;
use arcpi_core::ThemeMode;
use gpui::{rgb, Rgba};

/// 极简 Arc 风格设计 Token（Dark / Light 双主题）。
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg_canvas: Rgba,
    pub bg_sidebar: Rgba,
    pub bg_surface: Rgba,
    pub bg_surface_hover: Rgba,
    pub bg_surface_active: Rgba,
    pub bg_overlay: Rgba,
    pub border: Rgba,
    pub text_primary: Rgba,
    pub text_secondary: Rgba,
    pub text_muted: Rgba,
    pub status_idle: Rgba,
    pub status_running: Rgba,
    pub status_waiting: Rgba,
    pub status_done: Rgba,
    pub status_error: Rgba,
}

impl Palette {
    pub fn for_theme(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                bg_canvas: rgb(0x101215),
                bg_sidebar: rgb(0x16181d),
                bg_surface: rgb(0x1d2026),
                bg_surface_hover: rgb(0x252932),
                bg_surface_active: rgb(0x2c3240),
                bg_overlay: rgb(0x1b1e24),
                border: rgb(0x2a2f39),
                text_primary: rgb(0xedf0f5),
                text_secondary: rgb(0xa4adbb),
                text_muted: rgb(0x6f7785),
                status_idle: rgb(0x6f7785),
                status_running: rgb(0x3b82f6),
                status_waiting: rgb(0xf59e0b),
                status_done: rgb(0x10b981),
                status_error: rgb(0xef4444),
            },
            ThemeMode::Light => Self {
                bg_canvas: rgb(0xf4f5f8),
                bg_sidebar: rgb(0xeaecef),
                bg_surface: rgb(0xffffff),
                bg_surface_hover: rgb(0xf0f2f6),
                bg_surface_active: rgb(0xe5e9f2),
                bg_overlay: rgb(0xffffff),
                border: rgb(0xd7dce4),
                text_primary: rgb(0x171a20),
                text_secondary: rgb(0x525b6b),
                text_muted: rgb(0x828b99),
                status_idle: rgb(0x949ba8),
                status_running: rgb(0x2563eb),
                status_waiting: rgb(0xd97706),
                status_done: rgb(0x059669),
                status_error: rgb(0xdc2626),
            },
        }
    }

    pub fn status_color(&self, status: SessionStatus) -> Rgba {
        match status {
            SessionStatus::Idle => self.status_idle,
            SessionStatus::Running => self.status_running,
            SessionStatus::WaitingApproval => self.status_waiting,
            SessionStatus::Done => self.status_done,
            SessionStatus::Error => self.status_error,
        }
    }
}

pub const SPACE_ACCENTS: &[&str] = &[
    "#5b7cfa", "#10b981", "#f59e0b", "#ec4899", "#06b6d4", "#8b5cf6",
];

pub fn parse_hex_color(hex: &str) -> Rgba {
    let stripped = hex.trim().trim_start_matches('#');
    let val = u32::from_str_radix(stripped, 16).unwrap_or(0x5b7cfa);
    rgb(val)
}
