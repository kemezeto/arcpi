//! 按文件扩展名与文件名渲染彩色分层扁平文件图标（原创几何 SVG + 精确像素缓存）。
//!
//! 视觉语言与项目目录的暖黄双层文件夹保持统一：
//! - 小尺寸（`<= 24px`）使用 `16×16` 整数网格与 `3×5` 像素字母，在列表/侧栏中锐利无锯齿；
//! - 大尺寸（`> 24px`）使用 `48×48` 矢量网格与圆角描边字母；
//! - 同类扩展名采用协调低饱和度 OKLCH 配色，底角翻盖标明语言/格式简称；
//! - 通过 `cx.svg_renderer()` 按实际设备像素渲染并缓存到全局 `HashMap`，零新增依赖。

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Arc;

use gpui::{
    img, prelude::*, px, size, AnyElement, App, DevicePixels, Global, RenderImage, SvgSize, Window,
};

const SMALL_MAX_PX: f32 = 24.0;
const CACHE_LIMIT: usize = 256;

const COLOR_TAR: u32 = 0x5c_9784;
const COLOR_CODE_DEFAULT: u32 = 0x52_67a6;

/// 文件图标的几何模板类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileArt {
    Doc,
    Sheet,
    Slides,
    Pdf,
    Text,
    Log,
    Markdown,
    Csv,
    Ebook,
    Photo,
    Vector,
    Layers,
    Video,
    Subtitle,
    Audio,
    Playlist,
    Archive,
    Disk,
    Code,
    Data,
    Config,
    Script,
    App,
    Installer,
    Library,
    Android,
    Database,
    Font,
    Key,
    Link,
    Mail,
    Partial,
    Model,
    Cad,
    Unknown,
    Blank,
}

/// 翻盖上的短标识（最多 4 个大写 ASCII 字符）。
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct BadgeLabel([u8; 4]);

impl BadgeLabel {
    pub fn new(text: &str) -> Self {
        let mut out = [0u8; 4];
        for (slot, b) in out.iter_mut().zip(text.bytes()) {
            if !(b.is_ascii_alphanumeric() || b"+#{}<>/".contains(&b)) {
                return Self::default();
            }
            *slot = b.to_ascii_uppercase();
        }
        Self(out)
    }

    pub fn as_str(&self) -> &str {
        let len = self.0.iter().position(|&b| b == 0).unwrap_or(self.0.len());
        std::str::from_utf8(&self.0[..len]).unwrap_or_default()
    }
}

impl std::fmt::Debug for BadgeLabel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.as_str())
    }
}

/// 单个文件的视觉描述；相同 `FileLook` 与尺寸共享一张渲染缓存图。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FileLook {
    pub art: FileArt,
    pub label: BadgeLabel,
    pub short: BadgeLabel,
    pub color: u32,
}

impl FileLook {
    const fn plain(art: FileArt, color: u32) -> Self {
        Self {
            art,
            label: BadgeLabel([0; 4]),
            short: BadgeLabel([0; 4]),
            color,
        }
    }

    fn badged(art: FileArt, label: &str, color: u32) -> Self {
        let lbl = BadgeLabel::new(label);
        let text = lbl.as_str();
        Self {
            art,
            label: lbl,
            short: BadgeLabel::new(&text[..text.len().min(3)]),
            color,
        }
    }

    fn short(mut self, short: &str) -> Self {
        self.short = BadgeLabel::new(short);
        self
    }

    /// 按小写文件名解析图标样式（优先匹配无扩展名常见工程文件，再按扩展名匹配）。
    pub fn for_filename(name: &str) -> Self {
        let lower = name.trim().to_ascii_lowercase();
        match lower.as_str() {
            "dockerfile" | "containerfile" => {
                return Self::badged(FileArt::Script, "DKR", 0x24_86c9);
            }
            "makefile" | "cmakelists.txt" | "justfile" => {
                return Self::badged(FileArt::Config, "MK", 0x5d_6b80);
            }
            ".gitignore" | ".gitattributes" | ".gitmodules" | ".editorconfig" | ".dockerignore" => {
                return Self::plain(FileArt::Config, 0x62_6e80);
            }
            ".env" | ".env.local" | ".env.example" | ".env.development" | ".env.production" => {
                return Self::badged(FileArt::Config, "ENV", 0x7b_6a45);
            }
            "license" | "copying" => return Self::plain(FileArt::Text, 0x66_7080),
            "readme" => return Self::plain(FileArt::Markdown, 0x25_8db8),
            _ => {}
        }

        let ext = lower
            .rsplit_once('.')
            .map(|(_, e)| e)
            .filter(|e| !e.is_empty())
            .unwrap_or("");
        Self::for_extension(ext)
    }

    /// 按小写扩展名解析图标样式。
    pub fn for_extension(ext: &str) -> Self {
        let code = |label, color| Self::badged(FileArt::Code, label, color);
        let script = |label, color| Self::badged(FileArt::Script, label, color);
        let data = |label, color| Self::badged(FileArt::Data, label, color);
        let archive = |color| Self::badged(FileArt::Archive, ext, color);

        match ext {
            "" => Self::plain(FileArt::Blank, 0x73_7c8a),
            // 文档类
            "doc" | "docx" | "docm" | "dot" | "dotx" | "odt" | "pages" => {
                Self::plain(FileArt::Doc, 0x2b_6fd6)
            }
            "xls" | "xlsx" | "xlsm" | "xlsb" | "xlt" | "xltx" | "ods" | "numbers" => {
                Self::plain(FileArt::Sheet, 0x2b_8f5a)
            }
            "ppt" | "pptx" | "pptm" | "pps" | "ppsx" | "potx" | "odp" => {
                Self::plain(FileArt::Slides, 0xd4_6834)
            }
            "pdf" => Self::badged(FileArt::Pdf, "PDF", 0xcc_443e),
            "txt" | "rtf" | "rst" | "nfo" => Self::plain(FileArt::Text, 0x66_7080),
            "log" => Self::plain(FileArt::Log, 0x6d_7786),
            "md" | "markdown" | "mdx" => Self::plain(FileArt::Markdown, 0x22_8fb8),
            "csv" | "tsv" => Self::badged(FileArt::Csv, ext, 0x2b_8f5a),
            "epub" | "mobi" | "azw3" | "fb2" => Self::plain(FileArt::Ebook, 0x74_56ad),
            // 图像、音视频
            "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" | "avif" | "tif" | "tiff"
            | "raw" | "cr2" | "nef" | "arw" | "dng" => Self::plain(FileArt::Photo, 0xd1_568b),
            "svg" | "ai" | "eps" => Self::plain(FileArt::Vector, 0x8b_5cf6),
            "psd" | "xcf" => Self::plain(FileArt::Layers, 0x2c_6ec4),
            "mp4" | "mkv" | "mov" | "avi" | "webm" | "flv" | "m4v" | "wmv" | "m2ts" | "3gp"
            | "rmvb" | "vob" => Self::plain(FileArt::Video, 0xd1_4f65),
            "srt" | "ass" | "ssa" | "vtt" | "lrc" => Self::plain(FileArt::Subtitle, 0x6e_64a8),
            "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "opus" | "mid" | "midi" | "amr" => {
                Self::plain(FileArt::Audio, 0x1d_9688)
            }
            "m3u" | "m3u8" | "pls" | "cue" => Self::plain(FileArt::Playlist, 0x1d_9688),
            // 压缩包与镜像
            "zip" | "jar" | "001" | "z01" => archive(0xa8_835c),
            "rar" => archive(0x8e_68b8),
            "7z" => archive(0x5b_6878),
            "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "cab" | "lz4" => archive(COLOR_TAR),
            "iso" | "img" | "dmg" | "vmdk" | "vdi" | "wim" | "esd" | "qcow2" => {
                Self::plain(FileArt::Disk, 0x5c_718a)
            }
            // 源代码
            "rs" => code("RS", 0xb7_512b),
            "py" | "pyw" => code("PY", 0x31_699e),
            "ipynb" => code("NB", 0xc8_5a14),
            "js" | "mjs" | "cjs" => code("JS", 0xc9_9a12),
            "ts" => code("TS", 0x2f_74c0),
            "tsx" => code("TSX", 0x20_89ad),
            "jsx" => code("JSX", 0x20_89ad),
            "go" => code("GO", 0x1b_94b5),
            "c" => code("C", COLOR_CODE_DEFAULT),
            "h" | "hpp" => code("H", 0x7a_6fb0),
            "cpp" | "cc" | "cxx" => code("C++", 0x2a_5f9e),
            "cs" => code("C#", 0x7a_3fa0),
            "java" => code("JAVA", 0xc1_443c),
            "kt" => code("KT", 0x8f_52d6),
            "php" => code("PHP", 0x66_70ac),
            "rb" => code("RB", 0xb5_303a),
            "swift" => code("SWFT", 0xe0_592a).short("SW"),
            "dart" => code("DART", 0x1a_8a9e).short("DRT"),
            "lua" => code("LUA", 0x2f_3f9e),
            "r" => code("R", 0x2a_65b0),
            "vue" => code("VUE", 0x2f_8f6a),
            "svelte" => code("SVLT", 0xd9_4a1e).short("SV"),
            "html" | "htm" => code("HTML", 0xe0_592a).short("<>"),
            "css" => code("CSS", 0x6a_46b8),
            "scss" | "less" => code(ext, 0xbf_4f86),
            "sql" => code("SQL", 0x2c_6e8f),
            // 数据与配置
            "json" | "jsonc" => data("JSON", 0x5c_6b7d).short("{}"),
            "xml" => data("XML", 0x8a_3f7a),
            "yaml" | "yml" => data("YAML", 0xb5_475d).short("YML"),
            "toml" => data("TOML", 0x8a_5a3c).short("TML"),
            "ini" | "cfg" | "conf" | "lock" | "env" | "inf" | "properties" => {
                Self::plain(FileArt::Config, 0x62_6e80)
            }
            "reg" => Self::badged(FileArt::Config, "REG", 0x3b_6ea5),
            // 脚本
            "bat" | "cmd" => script(ext, 0x57_667a),
            "ps1" | "psm1" => script("PS1", 0x1f_5fa8).short("PS"),
            "sh" | "bash" | "zsh" | "fish" => script("SH", 0x2f_8f4e),
            // 可执行 / 安装包 / 动态库
            "exe" | "app" | "bin" | "elf" => Self::plain(FileArt::App, 0x4b_6282),
            "msi" | "msix" | "appx" => Self::plain(FileArt::Installer, 0x29_8296),
            "dll" | "sys" | "so" | "dylib" | "ocx" => Self::plain(FileArt::Library, 0x6b_5c99),
            "apk" => Self::plain(FileArt::Android, 0x3a_9963),
            // 其余常见类型
            "db" | "sqlite" | "sqlite3" | "mdb" | "accdb" => {
                Self::plain(FileArt::Database, 0x2b_7899)
            }
            "ttf" | "otf" | "woff" | "woff2" => Self::plain(FileArt::Font, 0x55_6275),
            "pem" | "cer" | "crt" | "pfx" | "p12" | "key" | "gpg" => {
                Self::plain(FileArt::Key, 0xb8_8428)
            }
            "lnk" | "url" | "desktop" => Self::plain(FileArt::Link, 0x38_78c2),
            "eml" | "msg" => Self::plain(FileArt::Mail, 0x38_78c2),
            "tmp" | "part" | "crdownload" => Self::plain(FileArt::Partial, 0x7a_828f),
            "stl" | "obj" | "fbx" | "3mf" | "glb" | "blend" => {
                Self::plain(FileArt::Model, 0x63_6e9e)
            }
            "dwg" | "dxf" | "step" | "stp" => Self::plain(FileArt::Cad, 0x3b_7694),
            other => {
                let lbl = BadgeLabel::new(other);
                if lbl == BadgeLabel::default() {
                    Self::plain(FileArt::Blank, 0x73_7c8a)
                } else {
                    Self::badged(FileArt::Unknown, other, 0x6b_7482)
                }
            }
        }
    }
}

/// 同色系低饱和度色调（sRGB ↔ OKLCH 计算，保证不同语言/类型视觉明度一致）。
struct IconTones {
    body: String,
    corner: String,
    glyph: String,
    band: String,
    ink: String,
}

fn srgb_to_oklch(color: u32) -> (f32, f32, f32) {
    let to_lin = |v: u8| {
        let s = f32::from(v) / 255.0;
        if s <= 0.040_45 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    let r = to_lin(((color >> 16) & 0xff) as u8);
    let g = to_lin(((color >> 8) & 0xff) as u8);
    let b = to_lin((color & 0xff) as u8);
    let l_ = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m_ = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s_ = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let l = 0.210_454_26 * l_ + 0.793_617_8 * m_ - 0.004_072_047 * s_;
    let a = 1.977_998_5 * l_ - 2.428_592_2 * m_ + 0.450_593_7 * s_;
    let b = 0.025_904_037 * l_ + 0.782_771_77 * m_ - 0.808_675_77 * s_;
    (l, a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.0))
}

fn oklch_hex(l: f32, c: f32, h: f32) -> String {
    let (sin, cos) = h.to_radians().sin_cos();
    let (a, b) = (c * cos, c * sin);
    let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
    let (l3, m3, s3) = (l_.powi(3), m_.powi(3), s_.powi(3));
    let gamma = |x: f32| {
        let clamped = x.clamp(0.0, 1.0);
        let s = if clamped <= 0.003_130_8 {
            12.92 * clamped
        } else {
            1.055 * clamped.powf(1.0 / 2.4) - 0.055
        };
        (s * 255.0).round() as u8
    };
    let r = gamma(4.076_741_7 * l3 - 3.307_711_6 * m3 + 0.230_969_94 * s3);
    let g = gamma(-1.268_438 * l3 + 2.609_757_4 * m3 - 0.341_319_38 * s3);
    let bl = gamma(-0.004_196_086_3 * l3 - 0.703_418_6 * m3 + 1.707_614_7 * s3);
    format!("#{r:02x}{g:02x}{bl:02x}")
}

fn derive_tones(color: u32, neutral_page: bool) -> IconTones {
    let (_, chroma, hue) = srgb_to_oklch(color);
    let strength = (chroma / 0.1).min(1.0);
    let is_yellow = (70.0..120.0).contains(&hue) && strength > 0.55;
    let (body_c, corner_c) = if neutral_page {
        (0.012, 0.022)
    } else {
        (0.055 * strength, 0.095 * strength)
    };
    let (band_l, band_c, ink) = if is_yellow {
        (0.83, 0.135 * strength, "#463918".to_owned())
    } else {
        (0.58, 0.125 * strength, "#ffffff".to_owned())
    };
    IconTones {
        body: oklch_hex(0.875, body_c, hue),
        corner: oklch_hex(0.68, corner_c, hue),
        glyph: oklch_hex(0.49, 0.11 * strength, hue),
        band: oklch_hex(band_l, band_c, hue),
        ink,
    }
}

/// 生成 `FileLook` 的原创 SVG 字符串（`small` 为 `16×16` 整数网格，否则 `48×48`）。
pub fn build_file_icon_svg(look: &FileLook, small: bool) -> String {
    let neutral_page = matches!(
        look.art,
        FileArt::Code
            | FileArt::Data
            | FileArt::Script
            | FileArt::Archive
            | FileArt::Unknown
            | FileArt::Blank
            | FileArt::Config
    );
    let tones = derive_tones(look.color, neutral_page);
    if small {
        build_small_svg(look, &tones)
    } else {
        build_large_svg(look, &tones)
    }
}

fn build_small_svg(look: &FileLook, t: &IconTones) -> String {
    let mut out = String::with_capacity(512);
    out.push_str(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16">"#);
    // 折角纸张底板 + 右上角折耳
    let _ = write!(
        out,
        r#"<path d="M4.2 1H9.5L13 4.5V13.8A1.2 1.2 0 0 1 11.8 15H4.2A1.2 1.2 0 0 1 3 13.8V2.2A1.2 1.2 0 0 1 4.2 1Z" fill="{}"/>"#,
        t.body
    );
    let _ = write!(
        out,
        r#"<path d="M9.5 1V3.6A0.9 0.9 0 0 0 10.4 4.5H13Z" fill="{}"/>"#,
        t.corner
    );

    let has_band = !look.short.as_str().is_empty();
    match look.art {
        FileArt::Code | FileArt::Data | FileArt::Script | FileArt::Csv | FileArt::Pdf => {
            let _ = write!(
                out,
                r#"<rect x="5" y="4" width="3" height="1" rx="0.4" fill="{}"/><rect x="5" y="6" width="5" height="1" rx="0.4" fill="{}"/>"#,
                t.glyph, t.glyph
            );
        }
        FileArt::Archive => {
            let _ = write!(
                out,
                r#"<rect x="7" y="1" width="2" height="1" fill="{}"/><rect x="6" y="2.5" width="2" height="1" fill="{}"/><rect x="7" y="4" width="2" height="1" fill="{}"/><rect x="6" y="5.5" width="2" height="1" fill="{}"/>"#,
                t.glyph, t.glyph, t.glyph, t.glyph
            );
        }
        FileArt::Markdown => {
            let _ = write!(
                out,
                r#"<path d="M5 6.8H11M5 9.6H11M6.6 5.2V11.2M9.4 5.2V11.2" stroke="{}" stroke-width="1.1" stroke-linecap="round"/>"#,
                t.glyph
            );
        }
        FileArt::Doc | FileArt::Text | FileArt::Ebook | FileArt::Subtitle => {
            let _ = write!(
                out,
                r#"<rect x="5" y="5.5" width="4" height="1.1" rx="0.5" fill="{}"/><rect x="5" y="8" width="6" height="1.1" rx="0.5" fill="{}"/><rect x="5" y="10.5" width="5" height="1.1" rx="0.5" fill="{}"/>"#,
                t.glyph, t.glyph, t.glyph
            );
        }
        FileArt::Log => {
            let _ = write!(
                out,
                r#"<rect x="5" y="5.5" width="1.5" height="1.1" fill="{}"/><rect x="7.5" y="5.5" width="3.5" height="1.1" fill="{}"/><rect x="5" y="8" width="1.5" height="1.1" fill="{}"/><rect x="7.5" y="8" width="3.5" height="1.1" fill="{}"/><rect x="5" y="10.5" width="1.5" height="1.1" fill="{}"/><rect x="7.5" y="10.5" width="2.5" height="1.1" fill="{}"/>"#,
                t.band, t.glyph, t.band, t.glyph, t.band, t.glyph
            );
        }
        FileArt::Sheet => {
            let _ = write!(
                out,
                r#"<path d="M5 6H11V12H5Z" fill="none" stroke="{}" stroke-width="1"/><path d="M5 8.5H11M8 6V12" stroke="{}" stroke-width="1"/>"#,
                t.glyph, t.glyph
            );
        }
        FileArt::Slides => {
            let _ = write!(
                out,
                r##"<rect x="4.8" y="6" width="6.4" height="4.8" rx="0.8" fill="{}"/><rect x="6" y="7.4" width="4" height="0.9" rx="0.3" fill="#ffffff"/>"##,
                t.glyph
            );
        }
        FileArt::Photo => {
            let _ = write!(
                out,
                r#"<circle cx="6.2" cy="7.2" r="1.1" fill="{}"/><path d="M4.5 12L7 8.8L9 10.8L10.3 9.4L11.8 12Z" fill="{}"/>"#,
                t.glyph, t.glyph
            );
        }
        FileArt::Vector => {
            let _ = write!(
                out,
                r#"<path d="M8 5.6L11 8.8L8 12L5 8.8Z" fill="none" stroke="{}" stroke-width="1.1"/><circle cx="8" cy="8.8" r="1" fill="{}"/>"#,
                t.glyph, t.glyph
            );
        }
        FileArt::Layers => {
            let _ = write!(
                out,
                r#"<path d="M5 8L8 6.3L11 8L8 9.7Z" fill="{}"/><path d="M5 10.3L8 12L11 10.3" fill="none" stroke="{}" stroke-width="1.1" stroke-linecap="round" stroke-linejoin="round"/>"#,
                t.glyph, t.glyph
            );
        }
        FileArt::Video => {
            let _ = write!(
                out,
                r#"<path d="M6.4 6.2L10.8 8.9L6.4 11.6Z" fill="{}"/>"#,
                t.glyph
            );
        }
        FileArt::Audio | FileArt::Playlist => {
            let _ = write!(
                out,
                r#"<rect x="5" y="8" width="1.2" height="3.2" rx="0.5" fill="{}"/><rect x="7.4" y="6" width="1.2" height="6" rx="0.5" fill="{}"/><rect x="9.8" y="7.4" width="1.2" height="4" rx="0.5" fill="{}"/>"#,
                t.glyph, t.glyph, t.glyph
            );
        }
        FileArt::Database => {
            let _ = write!(
                out,
                r#"<ellipse cx="8" cy="6.6" rx="3" ry="1.2" fill="{}"/><path d="M5 6.6V10.8C5 11.5 6.3 12 8 12C9.7 12 11 11.5 11 10.8V6.6" fill="none" stroke="{}" stroke-width="1.1"/>"#,
                t.glyph, t.glyph
            );
        }
        FileArt::Disk | FileArt::Cad | FileArt::Model => {
            let _ = write!(
                out,
                r#"<circle cx="8" cy="9" r="3" fill="none" stroke="{}" stroke-width="1.2"/><circle cx="8" cy="9" r="1" fill="{}"/>"#,
                t.glyph, t.glyph
            );
        }
        FileArt::Config => {
            let _ = write!(
                out,
                r#"<circle cx="8" cy="9" r="2.2" fill="none" stroke="{}" stroke-width="1.2"/><circle cx="8" cy="9" r="0.8" fill="{}"/>"#,
                t.glyph, t.glyph
            );
        }
        FileArt::Font => {
            let _ = write!(
                out,
                r#"<path d="M5.5 12L8 6L10.5 12M6.4 10H9.6" fill="none" stroke="{}" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/>"#,
                t.glyph
            );
        }
        FileArt::Key => {
            let _ = write!(
                out,
                r#"<circle cx="6.5" cy="9" r="1.7" fill="none" stroke="{}" stroke-width="1.1"/><path d="M8.2 9H11.5M10.2 9V10.6" stroke="{}" stroke-width="1.1" stroke-linecap="round"/>"#,
                t.glyph, t.glyph
            );
        }
        FileArt::Link => {
            let _ = write!(
                out,
                r#"<path d="M6 11L10.2 6.8M7.2 6.8H10.2V9.8" fill="none" stroke="{}" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/>"#,
                t.glyph
            );
        }
        FileArt::Mail => {
            let _ = write!(
                out,
                r#"<rect x="4.8" y="7" width="6.4" height="4.4" rx="0.6" fill="none" stroke="{}" stroke-width="1"/><path d="M5 7.4L8 9.6L11 7.4" fill="none" stroke="{}" stroke-width="1"/>"#,
                t.glyph, t.glyph
            );
        }
        FileArt::App | FileArt::Installer | FileArt::Library | FileArt::Android => {
            let _ = write!(
                out,
                r#"<rect x="5" y="6.4" width="6" height="5.2" rx="1" fill="none" stroke="{}" stroke-width="1.1"/><path d="M5 8.4H11" stroke="{}" stroke-width="1"/>"#,
                t.glyph, t.glyph
            );
        }
        FileArt::Partial | FileArt::Blank => {
            let _ = write!(
                out,
                r#"<rect x="5" y="6.5" width="4" height="1" rx="0.4" fill="{}" opacity="0.45"/><rect x="5" y="9" width="5.5" height="1" rx="0.4" fill="{}" opacity="0.45"/>"#,
                t.corner, t.corner
            );
        }
        FileArt::Unknown => {}
    }

    if has_band {
        let _ = write!(
            out,
            r#"<rect x="1.5" y="8" width="13" height="7" rx="1.4" fill="{}"/>"#,
            t.band
        );
        write_pixel_letters(&mut out, look.short.as_str(), &t.ink);
    }
    out.push_str("</svg>");
    out
}

fn build_large_svg(look: &FileLook, t: &IconTones) -> String {
    let mut out = String::with_capacity(768);
    out.push_str(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48">"#);
    // 折角纸张底板 + 右上折耳
    let _ = write!(
        out,
        r#"<path d="M12.5 3H29.5L39 12.5V41.5A3.5 3.5 0 0 1 35.5 45H12.5A3.5 3.5 0 0 1 9 41.5V6.5A3.5 3.5 0 0 1 12.5 3Z" fill="{}"/>"#,
        t.body
    );
    let _ = write!(
        out,
        r#"<path d="M29.5 3V10A2.5 2.5 0 0 0 32 12.5H39Z" fill="{}"/>"#,
        t.corner
    );

    let has_band = !look.label.as_str().is_empty();
    match look.art {
        FileArt::Code | FileArt::Data | FileArt::Script | FileArt::Csv | FileArt::Pdf => {
            let _ = write!(
                out,
                r#"<rect x="14" y="10" width="9" height="2.6" rx="1.2" fill="{}" opacity="0.7"/><rect x="14" y="15.5" width="16" height="2.6" rx="1.2" fill="{}" opacity="0.7"/>"#,
                t.glyph, t.glyph
            );
        }
        FileArt::Archive => {
            for y in [4, 9, 14, 19] {
                let x = if (y / 5) % 2 == 0 { 22 } else { 20 };
                let _ = write!(
                    out,
                    r#"<rect x="{x}" y="{y}" width="5" height="3" rx="0.8" fill="{}" opacity="0.75"/>"#,
                    t.glyph
                );
            }
        }
        FileArt::Markdown => {
            let _ = write!(
                out,
                r#"<path d="M15 21H33M15 29H33M20 16V34M28 16V34" stroke="{}" stroke-width="2.8" stroke-linecap="round"/>"#,
                t.glyph
            );
        }
        FileArt::Sheet => {
            let _ = write!(
                out,
                r#"<rect x="15" y="18" width="18" height="17" rx="2" fill="none" stroke="{}" stroke-width="2.4"/><path d="M15 24H33M15 29.5H33M24 18V35" stroke="{}" stroke-width="2"/>"#,
                t.glyph, t.glyph
            );
        }
        FileArt::Photo => {
            let _ = write!(
                out,
                r#"<circle cx="19" cy="21" r="3.2" fill="{}"/><path d="M14 35L21 25.5L27 31.5L30.5 27.5L34.5 35Z" fill="{}"/>"#,
                t.glyph, t.glyph
            );
        }
        FileArt::Video => {
            let _ = write!(
                out,
                r#"<path d="M19.5 19.5L32 27L19.5 34.5Z" fill="{}"/>"#,
                t.glyph
            );
        }
        FileArt::Audio | FileArt::Playlist => {
            let _ = write!(
                out,
                r#"<rect x="15.5" y="24" width="3.5" height="10" rx="1.6" fill="{}"/><rect x="22.2" y="17.5" width="3.5" height="18" rx="1.6" fill="{}"/><rect x="29" y="21.5" width="3.5" height="13" rx="1.6" fill="{}"/>"#,
                t.glyph, t.glyph, t.glyph
            );
        }
        FileArt::Database => {
            let _ = write!(
                out,
                r#"<ellipse cx="24" cy="20" rx="9" ry="3.4" fill="{}"/><path d="M15 20V32C15 34 19 35.5 24 35.5C29 35.5 33 34 33 32V20" fill="none" stroke="{}" stroke-width="2.4"/>"#,
                t.glyph, t.glyph
            );
        }
        _ => {
            if !has_band {
                let _ = write!(
                    out,
                    r#"<rect x="15" y="18" width="12" height="2.8" rx="1.2" fill="{}" opacity="0.65"/><rect x="15" y="24.5" width="18" height="2.8" rx="1.2" fill="{}" opacity="0.65"/><rect x="15" y="31" width="15" height="2.8" rx="1.2" fill="{}" opacity="0.65"/>"#,
                    t.glyph, t.glyph, t.glyph
                );
            }
        }
    }

    if has_band {
        let _ = write!(
            out,
            r#"<rect x="5" y="23" width="38" height="18" rx="4" fill="{}"/>"#,
            t.band
        );
        write_stroke_letters(&mut out, look.label.as_str(), &t.ink);
    }
    out.push_str("</svg>");
    out
}

/// `3×5` 像素字形表（每行 3 位，八进制表示），确保 16px 图标清晰易读。
const fn pixel_glyph(c: char) -> Option<u32> {
    Some(match c {
        '0' | 'O' => 0o25552,
        '1' => 0o26227,
        '2' => 0o61247,
        '3' => 0o61216,
        '4' => 0o55711,
        '5' => 0o74616,
        '6' => 0o34652,
        '7' => 0o71122,
        '8' => 0o25252,
        '9' => 0o25316,
        'A' => 0o25755,
        'B' => 0o65656,
        'C' => 0o34443,
        'D' => 0o65556,
        'E' => 0o74647,
        'F' => 0o74644,
        'G' => 0o34553,
        'H' => 0o55755,
        'I' => 0o72227,
        'J' => 0o11152,
        'K' => 0o55655,
        'L' => 0o44447,
        'M' => 0o57755,
        'N' => 0o65555,
        'P' => 0o65644,
        'Q' => 0o25563,
        'R' => 0o65655,
        'S' => 0o34216,
        'T' => 0o72222,
        'U' => 0o55557,
        'V' => 0o55552,
        'W' => 0o55775,
        'X' => 0o55255,
        'Y' => 0o55222,
        'Z' => 0o71247,
        '+' => 0o02720,
        '#' => 0o57575,
        '{' => 0o32623,
        '}' => 0o62326,
        '<' => 0o12421,
        '>' => 0o42124,
        '/' => 0o11244,
        _ => return None,
    })
}

fn write_pixel_letters(out: &mut String, text: &str, ink: &str) {
    let glyphs: Vec<u32> = text.chars().take(3).filter_map(pixel_glyph).collect();
    let Some(total_w) = (glyphs.len() * 4).checked_sub(1) else {
        return;
    };
    let mut x = 8i32 - (total_w as i32) / 2;
    let _ = write!(out, r#"<path fill="{ink}" d=""#);
    for bits in glyphs {
        for row in 0..5i32 {
            for col in 0..3i32 {
                if (bits >> ((4 - row) * 3 + (2 - col))) & 1 == 1 {
                    let _ = write!(out, "M{} {}h1v1h-1z", x + col, 9 + row);
                }
            }
        }
        x += 4;
    }
    out.push_str(r#""/>"#);
}

/// 大尺寸翻盖描边字母（不依赖系统字体）。
const fn stroke_glyph(c: char) -> Option<(f32, &'static str)> {
    Some(match c {
        '0' | 'O' => (4.2, "M0 2a2.1 2 0 0 1 4.2 0v3a2.1 2 0 0 1-4.2 0z"),
        '1' => (2.0, "M0 1.4L1.8 0v7"),
        '2' => (4.0, "M0 1.8C0 0 4 0 4 2S0 5 0 7h4"),
        '3' => (4.0, "M0 0h4L2 2.8C4.5 2.8 4.5 7 2 7C.8 7 0 6.3 0 5.5"),
        '4' => (4.2, "M3.1 7V0L0 4.9h4.2"),
        '5' => (4.0, "M3.8 0H.6L.3 3.1C4.5 2 4.5 7 2 7C.8 7 0 6.4 0 5.6"),
        '6' => (4.0, "M3.3 0C1.2 1 0 2.8 0 4.9a2 2 0 1 0 .3-1.1"),
        '7' => (3.9, "M0 0h3.9L1.5 7"),
        '8' => (4.0, "M2 3.3a1.7 1.65 0 1 1 .01 0M2 3.3a2 1.85 0 1 0 .01 0"),
        '9' => (4.0, "M.8 7C2.9 6 4 4.2 4 2.1a2 2 0 1 0-.3 1.1"),
        'A' => (4.2, "M0 7L2.1 0L4.2 7M.8 4.8h2.6"),
        'B' => (
            4.0,
            "M0 0v7h2.1a1.8 1.8 0 0 0 0-3.6H0m0-.1h1.9a1.65 1.65 0 0 0 0-3.3H0",
        ),
        'C' => (4.0, "M4 1.5A2 2 0 0 0 0 2.1v2.8A2 2 0 0 0 4 5.5"),
        'D' => (
            4.1,
            "M0 0v7h1.6A2.5 2.5 0 0 0 4.1 4.5v-2A2.5 2.5 0 0 0 1.6 0z",
        ),
        'E' => (3.6, "M3.6 0H0v7h3.6M0 3.5h3.1"),
        'F' => (3.5, "M3.5 0H0v7M0 3.6h3"),
        'G' => (4.1, "M4 1.5A2 2 0 0 0 0 2.1v2.8A2 2 0 0 0 4.1 4.9V3.8H2.5"),
        'H' => (4.0, "M0 0v7M4 0v7M0 3.5h4"),
        'I' => (0.6, "M.3 0v7"),
        'J' => (3.0, "M3 0v5.3A1.5 1.6 0 0 1 0 5.3"),
        'K' => (4.0, "M0 0v7M3.8 0L0 4.2M1.4 2.7L4 7"),
        'L' => (3.4, "M0 0v7h3.4"),
        'M' => (5.0, "M0 7V0l2.5 4.2L5 0v7"),
        'N' => (4.0, "M0 7V0l4 7V0"),
        'P' => (4.0, "M0 7V0h2a2 2 0 0 1 0 4.1H0"),
        'Q' => (
            4.4,
            "M0 2a2.1 2 0 0 1 4.2 0v3a2.1 2 0 0 1-4.2 0zm2.7 3.2L4.4 7.2",
        ),
        'R' => (4.1, "M0 7V0h2a1.9 1.9 0 0 1 0 3.9H0m2.1 0L4.1 7"),
        'S' => (4.0, "M3.8 1.4C3.5-.3.2-.4.2 1.8S4 3.1 4 5.2S.2 7.5 0 5.5"),
        'T' => (4.0, "M0 0h4M2 0v7"),
        'U' => (4.1, "M0 0v4.9a2.05 2.05 0 0 0 4.1 0V0"),
        'V' => (4.2, "M0 0l2.1 7L4.2 0"),
        'W' => (5.6, "M0 0l1.4 7L2.8 1.6L4.2 7L5.6 0"),
        'X' => (4.0, "M0 0l4 7M4 0L0 7"),
        'Y' => (4.0, "M0 0l2 3.4L4 0M2 3.4V7"),
        'Z' => (3.9, "M0 0h3.8L0 7h3.9"),
        '+' => (3.4, "M0 3.7h3.4M1.7 2v3.4"),
        '#' => (4.2, "M1.6.4L.9 6.6M3.4.4L2.7 6.6M.2 2.4h4M0 4.7h4"),
        '{' => (
            2.0,
            "M2 0C.6 0 1 1.3 1 2.2S.6 3.5 0 3.5S1 3.9 1 4.8S.6 7 2 7",
        ),
        '}' => (
            2.0,
            "M0 0C1.4 0 1 1.3 1 2.2S1.4 3.5 2 3.5S1 3.9 1 4.8S1.4 7 0 7",
        ),
        '<' => (2.8, "M2.8 1.2L0 3.5l2.8 2.3"),
        '>' => (2.8, "M0 1.2L2.8 3.5L0 5.8"),
        '/' => (2.6, "M2.6 0L0 7"),
        _ => return None,
    })
}

fn write_stroke_letters(out: &mut String, text: &str, ink: &str) {
    let glyphs: Vec<(f32, &'static str)> = text.chars().filter_map(stroke_glyph).collect();
    if glyphs.is_empty() {
        return;
    }
    let spacing = 1.9;
    let raw_w: f32 =
        glyphs.iter().map(|(w, _)| *w).sum::<f32>() + spacing * (glyphs.len() - 1) as f32;
    let h = (26.0 / (raw_w / 7.0)).min(9.5);
    let scale = h / 7.0;
    let mut x = 24.0 - (raw_w * scale) / 2.0;
    let y = 32.0 - h / 2.0;
    let _ = write!(
        out,
        r#"<g fill="none" stroke="{ink}" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">"#
    );
    for (gw, d) in glyphs {
        let _ = write!(
            out,
            r#"<path transform="translate({x:.2} {y:.2}) scale({scale:.3})" d="{d}"/>"#
        );
        x += (gw + spacing) * scale;
    }
    out.push_str("</g>");
}

type CacheKey = (FileLook, bool, i32);

#[derive(Default)]
struct FileIconCache(HashMap<CacheKey, Arc<RenderImage>>);

impl Global for FileIconCache {}

/// 渲染指定文件名的彩色扁平类型图标（按设备像素精准缓存）。
pub fn render_file_icon_for_name(name: &str, size_px: f32) -> AnyElement {
    render_file_icon_look(FileLook::for_filename(name), size_px)
}

/// 渲染指定 `FileLook` 的图标（`size_px <= 24` 使用 `16×16` 像素网格）。
pub fn render_file_icon_look(look: FileLook, size_px: f32) -> AnyElement {
    let small = size_px <= SMALL_MAX_PX;
    let side = px(size_px);
    img(move |window: &mut Window, cx: &mut App| {
        let device_px = (size_px * window.scale_factor()).round().max(1.0) as i32;
        get_or_render((look, small, device_px), window, cx).map(Ok)
    })
    .size(side)
    .flex_none()
    .into_any_element()
}

fn get_or_render(key: CacheKey, window: &mut Window, cx: &mut App) -> Option<Arc<RenderImage>> {
    if let Some(hit) = cx.default_global::<FileIconCache>().0.get(&key) {
        return Some(Arc::clone(hit));
    }
    let (look, small, px_i32) = key;
    let svg = build_file_icon_svg(&look, small);
    let renderer = cx.svg_renderer();
    let dpx = DevicePixels(px_i32);
    let image = renderer
        .parse_svg(svg.as_bytes())
        .and_then(|parsed| renderer.render_parsed(&parsed, SvgSize::ExactSize(size(dpx, dpx))))
        .ok()?;
    let cache = &mut cx.default_global::<FileIconCache>().0;
    let evicted = if cache.len() >= CACHE_LIMIT {
        std::mem::take(cache)
    } else {
        HashMap::new()
    };
    cache.insert(key, Arc::clone(&image));
    for (_, old_img) in evicted {
        cx.drop_image(old_img, Some(window));
    }
    Some(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_extensions_and_filenames_resolve_distinct_looks() {
        for (a, b) in [
            ("main.rs", "app.py"),
            ("index.ts", "index.js"),
            ("README.md", "notes.txt"),
            ("Cargo.toml", "package.json"),
            ("archive.zip", "archive.rar"),
            ("style.css", "page.html"),
            ("movie.mp4", "sound.mp3"),
            ("photo.png", "icon.svg"),
            ("script.ps1", "run.sh"),
            ("data.csv", "report.xlsx"),
            ("doc.docx", "spec.pdf"),
            ("local.db", "app.exe"),
        ] {
            assert_ne!(
                FileLook::for_filename(a),
                FileLook::for_filename(b),
                "{a} vs {b}"
            );
        }

        assert_eq!(FileLook::for_filename("Dockerfile").short.as_str(), "DKR");
        assert_eq!(FileLook::for_filename(".gitignore").art, FileArt::Config);
        assert_eq!(FileLook::for_filename("README").art, FileArt::Markdown);
        assert_eq!(FileLook::for_filename("Makefile").short.as_str(), "MK");
        assert_eq!(FileLook::for_filename("noext").art, FileArt::Blank);
        assert_eq!(FileLook::for_filename("foo.dat").short.as_str(), "DAT");
        assert_eq!(FileLook::for_filename("a.中文").art, FileArt::Blank);
    }

    #[test]
    fn generated_svgs_are_well_formed_in_both_sizes() {
        let samples = [
            "main.rs",
            "index.ts",
            "README.md",
            "notes.txt",
            "app.log",
            "Cargo.toml",
            "package.json",
            "data.csv",
            "sheet.xlsx",
            "slides.pptx",
            "doc.docx",
            "spec.pdf",
            "photo.png",
            "icon.svg",
            "layer.psd",
            "clip.mp4",
            "song.mp3",
            "pack.zip",
            "local.db",
            "font.ttf",
            "cert.pem",
            "link.lnk",
            "mail.eml",
            "app.exe",
            "noext",
            "foo.custom",
        ];
        for name in samples {
            let look = FileLook::for_filename(name);
            for (small, box_attr) in [(true, "0 0 16 16"), (false, "0 0 48 48")] {
                let svg = build_file_icon_svg(&look, small);
                assert!(svg.contains(box_attr), "{name} small={small}");
                assert!(svg.ends_with("</svg>"), "{name} small={small}");
                assert!(!svg.contains(['{', '}']), "{name} small={small}: {svg}");
            }
            assert!(look.short.as_str().len() <= 3, "{name}");
        }
    }

    #[test]
    fn all_label_chars_have_pixel_and_stroke_glyphs() {
        for b in (b'A'..=b'Z').chain(b'0'..=b'9').chain(*b"+#{}<>/") {
            let ch = char::from(b);
            assert!(pixel_glyph(ch).is_some(), "missing pixel glyph for {ch}");
            assert!(stroke_glyph(ch).is_some(), "missing stroke glyph for {ch}");
        }
    }
}
