//! 会话区与输入框的图片/文件附件解析、缩略图渲染与灯箱大图预览。

use std::path::{Path, PathBuf};

use gpui::{
    div, img, prelude::*, px, AnyElement, Context, MouseButton, ObjectFit, SharedString, Stateful,
};

use crate::components::{icon, icon_button, tooltip_view, IconButtonSize};
use crate::composer_extras::{attachment_label, ComposerAttachment};
use crate::fm_state::FmOverlay;
use crate::icons::LucideIcon;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, FS_12, FS_14, FS_15, FW_STRONG, R_12, R_8, R_FULL, S_12, S_16, S_4, S_6, S_8,
};

const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "bmp"];
const SINGLE_IMG_MAX_W: f32 = 240.0;
const SINGLE_IMG_MAX_H: f32 = 176.0;
const GRID_IMG_SIZE: f32 = 92.0;
const COMPOSER_THUMB_SIZE: f32 = 52.0;
const LIGHTBOX_MARGIN: f32 = 96.0;
const LIGHTBOX_MAX_W: f32 = 960.0;
const LIGHTBOX_MAX_H: f32 = 720.0;
const ATTACHMENT_HEADER_INLINE: &str = "附件：\n";
const ATTACHMENT_HEADER_SUFFIX: &str = "\n\n附件：\n";

/// 从用户消息文本解析出的一条附件记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedUserAttachment {
    pub raw_path: String,
    pub local_path: PathBuf,
    pub label: String,
    pub is_image: bool,
}

/// 拆分正文与末尾附件段后的用户消息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedUserMessage {
    pub body: String,
    pub attachments: Vec<ParsedUserAttachment>,
}

/// 判断路径扩展名是否属于可内联预览的常见图片格式（大小写不敏感）。
pub fn is_image_attachment_path(path: &str) -> bool {
    let file_name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let Some((_, ext)) = file_name.rsplit_once('.') else {
        return false;
    };
    let lower = ext.to_ascii_lowercase();
    IMAGE_EXTENSIONS.contains(&lower.as_str())
}

/// 将 WSL 挂载路径（`/mnt/<盘符>/...`）还原为 Windows 本地路径，其余路径原样保留。
pub fn resolve_attachment_local_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("/mnt/") {
        let mut chars = rest.chars();
        if let Some(drive) = chars.next() {
            if drive.is_ascii_alphabetic() {
                let tail = chars.as_str();
                if tail.is_empty() {
                    return PathBuf::from(format!("{}:\\", drive.to_ascii_uppercase()));
                }
                if let Some(after_slash) = tail.strip_prefix('/') {
                    let win_tail = after_slash.replace('/', "\\");
                    return PathBuf::from(format!("{}:\\{}", drive.to_ascii_uppercase(), win_tail));
                }
            }
        }
    }
    PathBuf::from(trimmed)
}

/// 从用户消息中无损拆分末尾的 `附件：\n- ...` 段（兼容纯图片无正文与 WSL 路径）。
///
/// 仅当附件段内全部非空行均以 `"- "` 开头且至少包含一条有效路径时才会剥离，
/// 避免误伤正文中恰好包含 `"附件："` 的普通文本。
pub fn parse_user_message_attachments(text: &str) -> ParsedUserMessage {
    let (body_raw, list_raw) = if let Some(idx) = text.rfind(ATTACHMENT_HEADER_SUFFIX) {
        (&text[..idx], &text[idx + ATTACHMENT_HEADER_SUFFIX.len()..])
    } else if let Some(rest) = text.strip_prefix(ATTACHMENT_HEADER_INLINE) {
        ("", rest)
    } else {
        return ParsedUserMessage {
            body: text.to_owned(),
            attachments: Vec::new(),
        };
    };

    let mut attachments = Vec::new();
    for line in list_raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let Some(item) = line.strip_prefix("- ") else {
            return ParsedUserMessage {
                body: text.to_owned(),
                attachments: Vec::new(),
            };
        };
        let raw_path = item.trim();
        if raw_path.is_empty() {
            return ParsedUserMessage {
                body: text.to_owned(),
                attachments: Vec::new(),
            };
        }
        let local_path = resolve_attachment_local_path(raw_path);
        let fallback_label = raw_path
            .rsplit(['/', '\\'])
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(raw_path)
            .to_owned();
        let label = {
            let lbl = attachment_label(&local_path);
            if lbl.is_empty() {
                fallback_label
            } else {
                lbl
            }
        };
        let is_image = is_image_attachment_path(raw_path);
        attachments.push(ParsedUserAttachment {
            raw_path: raw_path.to_owned(),
            local_path,
            label,
            is_image,
        });
    }

    if attachments.is_empty() {
        return ParsedUserMessage {
            body: text.to_owned(),
            attachments: Vec::new(),
        };
    }

    let body = if body_raw.trim().is_empty() {
        String::new()
    } else {
        body_raw.trim_end_matches(['\r', '\n']).to_owned()
    };

    ParsedUserMessage { body, attachments }
}

/// 生成左侧会话大纲导航条使用的单行预览标题（剥离完整或截断的附件段，折叠换行）。
pub fn outline_preview_label(raw: &str) -> String {
    let parsed = parse_user_message_attachments(raw);
    if !parsed.attachments.is_empty() {
        let body = crate::outline_rail::sanitize_outline_label(&parsed.body);
        if !body.is_empty() {
            return body;
        }
        let img_count = parsed.attachments.iter().filter(|a| a.is_image).count();
        return if img_count == 1 && parsed.attachments.len() == 1 {
            "[图片]".to_owned()
        } else if img_count > 1 && img_count == parsed.attachments.len() {
            format!("[图片 ×{img_count}]")
        } else {
            "[附件]".to_owned()
        };
    }

    let normalized = raw.replace("\r\n", "\n");
    let (stripped, had_attachment_header) = if let Some(idx) = normalized.find("\n\n附件：") {
        (&normalized[..idx], true)
    } else if let Some(idx) = normalized.find("\n附件：") {
        (&normalized[..idx], true)
    } else if normalized.starts_with("附件：") {
        ("", true)
    } else {
        (normalized.as_str(), false)
    };
    let clean = crate::outline_rail::sanitize_outline_label(stripped);
    if clean.is_empty() && had_attachment_header {
        "[附件]".to_owned()
    } else {
        clean
    }
}

/// 为虚拟列表估算用户消息高度（不访问文件系统，避免长历史卡顿）。
pub fn estimate_user_message_height(text: &str) -> f32 {
    let parsed = parse_user_message_attachments(text);
    if parsed.attachments.is_empty() {
        let lines = text.chars().count().max(1).div_ceil(43) as f32;
        return 44.0 + lines * 22.0 + 22.0;
    }

    let img_count = parsed.attachments.iter().filter(|a| a.is_image).count();
    let file_count = parsed.attachments.len() - img_count;
    let mut h = 22.0; // meta row
    if img_count == 1 {
        h += 156.0 + 6.0;
    } else if img_count > 1 {
        let rows = img_count.div_ceil(4) as f32;
        h += rows * (GRID_IMG_SIZE + 6.0);
    }
    if file_count > 0 {
        h += file_count.div_ceil(2) as f32 * 30.0;
    }
    if !parsed.body.is_empty() {
        let lines = parsed.body.chars().count().max(1).div_ceil(43) as f32;
        h += 22.0 + lines * 22.0 + 6.0;
    }
    h + 12.0
}

fn with_dynamic_tooltip(
    el: Stateful<gpui::Div>,
    text: String,
    palette: &FmPalette,
) -> Stateful<gpui::Div> {
    let text: SharedString = text.into();
    let palette = *palette;
    el.tooltip(move |_window, cx| tooltip_view(cx, text.clone(), palette))
}

fn render_file_pill(
    id: SharedString,
    icon_kind: LucideIcon,
    label: String,
    tooltip_text: String,
    muted_suffix: Option<&'static str>,
    palette: &FmPalette,
) -> AnyElement {
    let pill = div()
        .id(id)
        .h(px(26.0))
        .max_w(px(360.0))
        .px(px(S_8))
        .rounded(px(R_8))
        .bg(palette.wash())
        .border_1()
        .border_color(palette.line())
        .flex()
        .items_center()
        .gap(px(S_6))
        .text_size(px(FS_12))
        .text_color(palette.text())
        .child(icon(icon_kind, 12.0, palette.text_muted()))
        .child(div().truncate().child(label))
        .when_some(muted_suffix, |el, s| {
            el.child(
                div()
                    .flex_shrink_0()
                    .text_color(palette.text_subtle())
                    .child(s),
            )
        });
    with_dynamic_tooltip(pill, tooltip_text, palette).into_any_element()
}

/// 渲染用户消息区内容（图片缩略图/网格 + 缺失降级 + 非图文件胶囊 + 正文气泡）。
pub fn render_user_message_content(
    mi: usize,
    parsed: &ParsedUserMessage,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let mut existing_images = Vec::new();
    let mut missing_images = Vec::new();
    let mut files = Vec::new();
    for att in &parsed.attachments {
        if att.is_image {
            if att.local_path.exists() {
                existing_images.push(att);
            } else {
                missing_images.push(att);
            }
        } else {
            files.push(att);
        }
    }

    let mut container = div().w_full().flex().flex_col().items_end().gap(px(S_6));

    if existing_images.len() == 1 {
        let att = existing_images[0];
        let path = att.local_path.clone();
        let label = att.label.clone();
        let tip = format!("{} · 点击查看大图", att.label);
        let card = div()
            .id(SharedString::from(format!("usr-img-{mi}-0")))
            .max_w(px(SINGLE_IMG_MAX_W))
            .max_h(px(SINGLE_IMG_MAX_H))
            .rounded(px(R_12))
            .overflow_hidden()
            .bg(palette.surface())
            .border_1()
            .border_color(palette.line())
            .shadow(palette.elev_float())
            .cursor_pointer()
            .hover(|s| s.border_color(palette.signal()))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.fm.overlay = Some(FmOverlay::ImageLightbox {
                    path: path.clone(),
                    label: label.clone(),
                });
                this.fm.menu_anchor = None;
                cx.notify();
            }))
            .child(
                img(att.local_path.clone())
                    .max_w(px(SINGLE_IMG_MAX_W))
                    .max_h(px(SINGLE_IMG_MAX_H))
                    .object_fit(ObjectFit::Contain),
            );
        container = container.child(with_dynamic_tooltip(card, tip, palette));
    } else if existing_images.len() > 1 {
        let grid = div()
            .max_w(px(560.0))
            .flex()
            .flex_wrap()
            .justify_end()
            .gap(px(S_6))
            .children(existing_images.iter().enumerate().map(|(idx, att)| {
                let path = att.local_path.clone();
                let label = att.label.clone();
                let tip = format!("{} · 点击查看大图", att.label);
                let thumb = div()
                    .id(SharedString::from(format!("usr-img-{mi}-{idx}")))
                    .size(px(GRID_IMG_SIZE))
                    .rounded(px(10.0))
                    .overflow_hidden()
                    .bg(palette.surface())
                    .border_1()
                    .border_color(palette.line())
                    .cursor_pointer()
                    .hover(|s| s.border_color(palette.signal()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.fm.overlay = Some(FmOverlay::ImageLightbox {
                            path: path.clone(),
                            label: label.clone(),
                        });
                        this.fm.menu_anchor = None;
                        cx.notify();
                    }))
                    .child(
                        img(att.local_path.clone())
                            .size_full()
                            .object_fit(ObjectFit::Cover),
                    );
                with_dynamic_tooltip(thumb, tip, palette)
            }));
        container = container.child(grid);
    }

    if !missing_images.is_empty() || !files.is_empty() {
        let mut pills = div()
            .max_w(px(560.0))
            .flex()
            .flex_wrap()
            .justify_end()
            .gap(px(S_6));
        for (idx, att) in missing_images.iter().enumerate() {
            pills = pills.child(render_file_pill(
                SharedString::from(format!("usr-missing-img-{mi}-{idx}")),
                LucideIcon::Palette,
                att.label.clone(),
                att.raw_path.clone(),
                Some("（图片已移除）"),
                palette,
            ));
        }
        for (idx, att) in files.iter().enumerate() {
            pills = pills.child(render_file_pill(
                SharedString::from(format!("usr-file-{mi}-{idx}")),
                LucideIcon::FileText,
                att.label.clone(),
                att.raw_path.clone(),
                None,
                palette,
            ));
        }
        container = container.child(pills);
    }

    if !parsed.body.is_empty() {
        container = container.child(
            div()
                .max_w(px(560.0))
                .px(px(16.0))
                .py(px(10.0))
                .rounded(px(14.0))
                .bg(palette.wash_strong())
                .text_size(px(FS_15))
                .text_color(palette.text())
                .child(parsed.body.clone()),
        );
    }

    container.into_any_element()
}

/// 渲染输入框上方的待发送附件条（图片升级为 `52×52` 缩略图并支持点击灯箱预览）。
pub fn render_composer_attachment_strip(
    prefix: &str,
    attachments: &[ComposerAttachment],
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let prefix = prefix.to_owned();
    div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(S_6))
        .pb(px(S_4))
        .children(attachments.iter().map(|att| {
            let att_id = att.id;
            let att_label = att.label.clone();
            let att_path = att.path.clone();
            if att.is_image && att.path.exists() {
                let open_path = att_path.clone();
                let open_label = att_label.clone();
                let tip = format!("{} · 点击预览大图", att_label);
                let rm_btn = div()
                    .id(SharedString::from(format!("{prefix}-att-rm-{att_id}")))
                    .absolute()
                    .top(px(2.0))
                    .right(px(2.0))
                    .size(px(16.0))
                    .rounded(px(R_FULL))
                    .bg(palette.surface().alpha(0.92))
                    .border_1()
                    .border_color(palette.line())
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.border_color(palette.danger).text_color(palette.danger))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.fm.composer_attachments.retain(|a| a.id != att_id);
                        cx.notify();
                    }))
                    .child(icon(LucideIcon::X, 10.0, palette.text_muted()));
                let thumb = div()
                    .id(SharedString::from(format!("{prefix}-att-open-{att_id}")))
                    .relative()
                    .size(px(COMPOSER_THUMB_SIZE))
                    .rounded(px(R_8))
                    .overflow_hidden()
                    .bg(palette.surface())
                    .border_1()
                    .border_color(palette.line())
                    .cursor_pointer()
                    .hover(|s| s.border_color(palette.signal()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.fm.overlay = Some(FmOverlay::ImageLightbox {
                            path: open_path.clone(),
                            label: open_label.clone(),
                        });
                        this.fm.menu_anchor = None;
                        cx.notify();
                    }))
                    .child(img(att_path).size_full().object_fit(ObjectFit::Cover))
                    .child(rm_btn);
                with_dynamic_tooltip(thumb, tip, palette).into_any_element()
            } else {
                let att_icon = if att.is_image {
                    LucideIcon::Palette
                } else {
                    LucideIcon::FileText
                };
                div()
                    .h(px(26.0))
                    .max_w(px(260.0))
                    .px(px(S_8))
                    .rounded(px(R_8))
                    .bg(palette.wash())
                    .border_1()
                    .border_color(palette.line())
                    .flex()
                    .items_center()
                    .gap(px(S_4))
                    .text_size(px(FS_12))
                    .text_color(palette.text())
                    .child(icon(att_icon, 12.0, palette.text_muted()))
                    .child(div().truncate().child(att_label))
                    .child(
                        div()
                            .id(SharedString::from(format!("{prefix}-att-rm-{att_id}")))
                            .flex_shrink_0()
                            .cursor_pointer()
                            .text_color(palette.text_subtle())
                            .hover(|s| s.text_color(palette.danger))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.fm.composer_attachments.retain(|a| a.id != att_id);
                                cx.notify();
                            }))
                            .child(icon(LucideIcon::X, 11.0, palette.text_subtle())),
                    )
                    .into_any_element()
            }
        }))
        .into_any_element()
}

/// 渲染应用内图片大图灯箱（自适应窗口尺寸，支持 `Esc` 或点击遮罩关闭）。
pub fn render_image_lightbox(
    path: &Path,
    label: &str,
    viewport_w: f32,
    viewport_h: f32,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let max_w = (viewport_w - LIGHTBOX_MARGIN).clamp(320.0, LIGHTBOX_MAX_W);
    let max_h = (viewport_h - LIGHTBOX_MARGIN).clamp(240.0, LIGHTBOX_MAX_H);
    let img_max_w = (max_w - 32.0).max(200.0);
    let img_max_h = (max_h - 104.0).max(160.0);
    let path_display = path.to_string_lossy().into_owned();
    let label_owned = label.to_owned();

    let close_btn = crate::right_panel::with_tooltip(
        icon_button(
            "img-lightbox-close",
            LucideIcon::X,
            IconButtonSize::Compact,
            false,
            true,
            palette,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.fm.overlay = None;
            this.fm.menu_anchor = None;
            cx.notify();
        })),
        "关闭 (Esc)",
        palette,
    );

    div()
        .max_w(px(max_w))
        .max_h(px(max_h))
        .min_w(px(320.0))
        .rounded(px(R_12))
        .bg(palette.surface())
        .border_1()
        .border_color(palette.line_strong())
        .shadow(palette.elev_float())
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(
            div()
                .w_full()
                .px(px(S_16))
                .py(px(S_8))
                .border_b_1()
                .border_color(palette.line())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_12))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .child(icon(LucideIcon::Palette, 14.0, palette.text_muted()))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(FS_14))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child(label_owned),
                        ),
                )
                .child(close_btn),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .p(px(S_12))
                .bg(palette.frame())
                .flex()
                .items_center()
                .justify_center()
                .child(if path.exists() {
                    img(path.to_path_buf())
                        .max_w(px(img_max_w))
                        .max_h(px(img_max_h))
                        .object_fit(ObjectFit::Contain)
                        .rounded(px(R_8))
                        .into_any_element()
                } else {
                    div()
                        .text_size(px(FS_14))
                        .text_color(palette.text_muted())
                        .child("图片文件不存在或已被移除")
                        .into_any_element()
                }),
        )
        .child(
            div()
                .w_full()
                .px(px(S_16))
                .py(px(S_6))
                .border_t_1()
                .border_color(palette.line())
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .truncate()
                .child(path_display),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_extension_detection_is_case_insensitive() {
        assert!(is_image_attachment_path(r"C:\tmp\a.png"));
        assert!(is_image_attachment_path("/mnt/c/Users/x/shot.BMP"));
        assert!(is_image_attachment_path("photo.JpEg"));
        assert!(is_image_attachment_path("anim.webp"));
        assert!(is_image_attachment_path("icon.gif"));
        assert!(!is_image_attachment_path("notes.txt"));
        assert!(!is_image_attachment_path("/tmp/noext"));
        assert!(!is_image_attachment_path("/dir.png/readme.md"));
    }

    #[test]
    fn wsl_mnt_paths_resolve_to_windows_drive_paths() {
        assert_eq!(
            resolve_attachment_local_path(
                "/mnt/c/Users/ITBY20260307/AppData/Local/ArcPi/attachments/paste-1.bmp"
            ),
            PathBuf::from(r"C:\Users\ITBY20260307\AppData\Local\ArcPi\attachments\paste-1.bmp")
        );
        assert_eq!(
            resolve_attachment_local_path("/mnt/d"),
            PathBuf::from(r"D:\")
        );
        // 多字符目录名不能误判为盘符
        assert_eq!(
            resolve_attachment_local_path("/mnt/custom/data.png"),
            PathBuf::from("/mnt/custom/data.png")
        );
        assert_eq!(
            resolve_attachment_local_path(r"E:\bio_inf\a.png"),
            PathBuf::from(r"E:\bio_inf\a.png")
        );
    }

    #[test]
    fn parses_plain_single_multi_image_only_and_mixed_messages() {
        // 纯文本
        let plain = parse_user_message_attachments("你好世界");
        assert_eq!(plain.body, "你好世界");
        assert!(plain.attachments.is_empty());

        // 单张 Windows 图片
        let single = parse_user_message_attachments("看下这个报错\n\n附件：\n- C:\\tmp\\err.png\n");
        assert_eq!(single.body, "看下这个报错");
        assert_eq!(single.attachments.len(), 1);
        assert!(single.attachments[0].is_image);
        assert_eq!(single.attachments[0].label, "err.png");
        assert_eq!(
            single.attachments[0].local_path,
            PathBuf::from(r"C:\tmp\err.png")
        );

        // 多张 WSL 路径图片
        let multi = parse_user_message_attachments(
            "对比两张图\n\n附件：\n- /mnt/c/tmp/a.bmp\n- /mnt/d/work/b.JPG\n",
        );
        assert_eq!(multi.body, "对比两张图");
        assert_eq!(multi.attachments.len(), 2);
        assert_eq!(
            multi.attachments[0].local_path,
            PathBuf::from(r"C:\tmp\a.bmp")
        );
        assert_eq!(
            multi.attachments[1].local_path,
            PathBuf::from(r"D:\work\b.JPG")
        );
        assert!(multi.attachments.iter().all(|a| a.is_image));

        // 纯图片无正文
        let img_only = parse_user_message_attachments("附件：\n- /mnt/c/tmp/only.png\n");
        assert_eq!(img_only.body, "");
        assert_eq!(img_only.attachments.len(), 1);
        assert_eq!(img_only.attachments[0].label, "only.png");

        // 图文 + 非图混合
        let mixed = parse_user_message_attachments(
            "请核对\n\n附件：\n- C:\\tmp\\shot.png\n- C:\\tmp\\report.pdf\n",
        );
        assert_eq!(mixed.body, "请核对");
        assert_eq!(mixed.attachments.len(), 2);
        assert!(mixed.attachments[0].is_image);
        assert!(!mixed.attachments[1].is_image);
        assert_eq!(mixed.attachments[1].label, "report.pdf");

        // 普通文本含“附件：”但不符合 bullet 格式时不能误解析
        let prose = "请帮我写一段说明\n\n附件：\n这里是普通描述文本，不是路径列表。";
        let unchanged = parse_user_message_attachments(prose);
        assert_eq!(unchanged.body, prose);
        assert!(unchanged.attachments.is_empty());
    }

    #[test]
    fn height_estimate_grows_with_images_and_files() {
        let plain_h = estimate_user_message_height("短文本");
        let one_img_h =
            estimate_user_message_height("短文本\n\n附件：\n- /mnt/c/tmp/paste-1.bmp\n");
        let six_img_h = estimate_user_message_height(
            "短文本\n\n附件：\n- /mnt/c/1.png\n- /mnt/c/2.png\n- /mnt/c/3.png\n- /mnt/c/4.png\n- /mnt/c/5.png\n- /mnt/c/6.png\n",
        );
        assert!(one_img_h > plain_h);
        assert!(six_img_h > one_img_h);
    }

    #[test]
    fn outline_preview_label_strips_attachments_and_collapses_lines() {
        assert_eq!(
            outline_preview_label("接下来修改外协件跟踪界面：\n1.流程节点：下推开工"),
            "接下来修改外协件跟踪界面： 1.流程节点：下推开工"
        );
        assert_eq!(
            outline_preview_label("悬浮显示卡片看不清\n\n附件：\n- /mnt/c/Users/x/paste-1.bmp\n"),
            "悬浮显示卡片看不清"
        );
        // 已被上游截断的残留附件段
        assert_eq!(
            outline_preview_label("悬浮显示卡片看不清\n\n附件：\n- /mnt/c/Us"),
            "悬浮显示卡片看不清"
        );
        assert_eq!(
            outline_preview_label("附件：\n- /mnt/c/tmp/a.png\n"),
            "[图片]"
        );
        assert_eq!(
            outline_preview_label("附件：\n- /mnt/c/tmp/a.png\n- /mnt/c/tmp/b.bmp\n"),
            "[图片 ×2]"
        );
        assert_eq!(
            outline_preview_label("附件：\n- /mnt/c/tmp/doc.pdf\n"),
            "[附件]"
        );
        assert_eq!(outline_preview_label("附件：\n- /mnt/c/Us"), "[附件]");
    }
}
