use arcpi_core::ThemeMode;
use gpui::{rgb, rgba, Rgba};

/// 1:1 参考图黑炭灰分层设计 Token（支持深色默认与浅色切换）。
#[derive(Debug, Clone, Copy)]
pub struct FmPalette {
    pub is_dark: bool,
    /// 最外层标题栏与左侧导航栏底色 (#141414)
    pub shell_bg: Rgba,
    /// 右侧圆角主浏览画布底色 (#1d1d1d)
    pub canvas_bg: Rgba,
    /// 控件 / 搜索框 / 地址栏底色 (#242424)
    pub control_bg: Rgba,
    /// 悬停态底色 (#2c2c2c)
    pub hover_bg: Rgba,
    /// 选中行 / 激活标签底色 (#2e2e2e)
    pub active_bg: Rgba,
    /// 浮层菜单 / 弹窗底色 (#232323)
    pub overlay_bg: Rgba,
    /// 极细分割线 (#2a2a2a)
    pub border: Rgba,
    /// 较强描边 (#383838)
    pub border_strong: Rgba,
    /// 主文本 (#e8e8e8)
    pub text_primary: Rgba,
    /// 次级文本 (#9b9b9b)
    pub text_secondary: Rgba,
    /// 弱化/占位文本 (#6e6e6e)
    pub text_muted: Rgba,
    /// 品牌暖橙色
    pub brand: Rgba,
    /// 文件夹经典暖黄
    pub folder_yellow: Rgba,
    /// 强调蓝色（选中描边 / 主操作）
    pub accent: Rgba,
    /// 状态语义色
    pub success: Rgba,
    pub warning: Rgba,
    pub danger: Rgba,
    /// 3×2 收藏夹彩色语义图标色
    pub fav_desktop: Rgba,
    pub fav_downloads: Rgba,
    pub fav_docs: Rgba,
    pub fav_pictures: Rgba,
    pub fav_music: Rgba,
    pub fav_videos: Rgba,
}

impl FmPalette {
    pub fn for_theme(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                is_dark: true,
                shell_bg: rgb(0x141414),
                canvas_bg: rgb(0x1d1d1d),
                control_bg: rgb(0x252525),
                hover_bg: rgb(0x2d2d2d),
                active_bg: rgb(0x323232),
                overlay_bg: rgb(0x222222),
                border: rgb(0x2a2a2a),
                border_strong: rgb(0x3a3a3a),
                text_primary: rgb(0xe8e8e8),
                text_secondary: rgb(0x9b9b9b),
                text_muted: rgb(0x6e6e6e),
                brand: rgb(0xf0714a),
                folder_yellow: rgb(0xf2c249),
                accent: rgb(0x4c8dff),
                success: rgb(0x34d399),
                warning: rgb(0xf59e0b),
                danger: rgb(0xef4444),
                fav_desktop: rgb(0x38bdf8),
                fav_downloads: rgb(0x4ade80),
                fav_docs: rgb(0x60a5fa),
                fav_pictures: rgb(0xe879f9),
                fav_music: rgb(0x34d399),
                fav_videos: rgb(0xfb923c),
            },
            ThemeMode::Light => Self {
                is_dark: false,
                shell_bg: rgb(0xf0f0f0),
                canvas_bg: rgb(0xffffff),
                control_bg: rgb(0xf4f4f5),
                hover_bg: rgb(0xeaecef),
                active_bg: rgb(0xe2e6ec),
                overlay_bg: rgb(0xffffff),
                border: rgb(0xe2e4e8),
                border_strong: rgb(0xcbd0d8),
                text_primary: rgb(0x18181b),
                text_secondary: rgb(0x52525b),
                text_muted: rgb(0x888d96),
                brand: rgb(0xe25d36),
                folder_yellow: rgb(0xe2a81e),
                accent: rgb(0x2563eb),
                success: rgb(0x059669),
                warning: rgb(0xd97706),
                danger: rgb(0xdc2626),
                fav_desktop: rgb(0x0284c7),
                fav_downloads: rgb(0x16a34a),
                fav_docs: rgb(0x2563eb),
                fav_pictures: rgb(0xc026d3),
                fav_music: rgb(0x0d9488),
                fav_videos: rgb(0xea580c),
            },
        }
    }

    pub fn row_selected_bg(&self) -> Rgba {
        if self.is_dark {
            rgba(0xffffff14)
        } else {
            rgba(0x2563eb16)
        }
    }

    pub fn row_hover_bg(&self) -> Rgba {
        if self.is_dark {
            rgba(0xffffff0a)
        } else {
            rgba(0x00000008)
        }
    }
}
