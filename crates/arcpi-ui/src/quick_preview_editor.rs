//! 文件快速预览编辑器（基于 `gpui_component::input::Editor`）：
//! 支持只读浏览、行号显示、一键切换编辑与保存回写磁盘。

use std::path::PathBuf;

use gpui::{div, img, prelude::*, px, AnyElement, Context, Entity, Window};
use gpui_component::input::{Editor, EditorState};

use crate::components::{dialog_surface, icon_button_labeled, IconButtonSize};
use crate::fm_state::{FmOverlay, MockEntry, ToastNotice};
use crate::fm_views::render_entry_icon;
use crate::icons::LucideIcon;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, UiFont as _, DIALOG_W, FS_12, FS_14, FS_15, FW_STRONG, R_8, S_12, S_16, S_20, S_6,
    S_8,
};

pub(crate) struct QuickPreviewEditorSlot {
    pub path: String,
    pub state: Entity<EditorState>,
    pub applied_target: Option<(usize, usize)>,
}

/// 将 1-based 的目标行列钳位到编辑器可接受的 0-based `(line, col)`。
pub(crate) fn clamp_editor_position(
    text: &str,
    line_1based: usize,
    col_1based: usize,
) -> (u32, u32) {
    let line_idx = line_1based.saturating_sub(1);
    let col_idx = col_1based.saturating_sub(1);
    let lines: Vec<&str> = text.split('\n').collect();
    let line_count = lines.len().max(1);
    let clamped_line = line_idx.min(line_count - 1);
    let line_text = lines
        .get(clamped_line)
        .copied()
        .unwrap_or("")
        .strip_suffix('\r')
        .unwrap_or_else(|| lines.get(clamped_line).copied().unwrap_or(""));
    let line_chars = line_text.chars().count();
    let clamped_col = col_idx.min(line_chars);
    (clamped_line as u32, clamped_col as u32)
}

pub(crate) fn is_preview_image(name: &str) -> bool {
    name.rsplit_once('.')
        .map(|(_, ext)| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp"
            )
        })
        .unwrap_or(false)
}

pub(crate) fn language_for_filename(name: &str) -> &'static str {
    let Some((_, ext)) = name.rsplit_once('.') else {
        return "";
    };
    match ext.to_ascii_lowercase().as_str() {
        "rs" => "rust",
        "ts" | "tsx" => "typescript",
        "js" | "jsx" | "mjs" => "javascript",
        "py" => "python",
        "json" => "json",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "md" => "markdown",
        "html" | "htm" => "html",
        "css" => "css",
        "sh" | "bash" | "zsh" => "bash",
        "ps1" => "powershell",
        "kt" | "kts" => "kotlin",
        "java" => "java",
        "go" => "go",
        "c" | "h" => "c",
        "cpp" | "cc" | "hpp" => "cpp",
        "sql" => "sql",
        "xml" => "xml",
        _ => "",
    }
}

impl ArcPiShell {
    /// 与当前 `FmOverlay::QuickPreview` 同步 `EditorState` 生命周期。
    pub(crate) fn sync_quick_preview_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (full_path, name, text_ref) = match self.fm.overlay.as_ref() {
            Some(FmOverlay::QuickPreview {
                entry,
                preview: Some(text),
            }) if !is_preview_image(&entry.name) => (entry.full_path(), entry.name.as_str(), text),
            _ => {
                if self.quick_preview_editor.is_some() {
                    self.quick_preview_editor = None;
                    self.quick_preview_editable = false;
                    self.preview_target_line = None;
                }
                return;
            }
        };
        let target_pos = self
            .preview_target_line
            .as_ref()
            .filter(|(path, _, _)| {
                path == &full_path || std::path::Path::new(path) == std::path::Path::new(&full_path)
            })
            .map(|(_, line, col)| (*line, *col));
        let needs_init = self
            .quick_preview_editor
            .as_ref()
            .is_none_or(|slot| slot.path != full_path);
        let needs_jump = match (target_pos, self.quick_preview_editor.as_ref()) {
            (Some(pos), Some(slot)) if !needs_init => slot.applied_target != Some(pos),
            (Some(_), _) => true,
            (None, _) => false,
        };
        if !needs_init && !needs_jump {
            return;
        }
        let lang = language_for_filename(name);
        let text = text_ref.clone();
        if needs_init {
            let state = cx.new(|cx| {
                let s = EditorState::new(window, cx);
                let s = if lang.is_empty() { s } else { s.language(lang) };
                s.default_value(&text)
            });
            self.quick_preview_editor = Some(QuickPreviewEditorSlot {
                path: full_path,
                state,
                applied_target: None,
            });
            self.quick_preview_editable = false;
        }
        if let (Some((target_line, target_col)), Some(slot)) =
            (target_pos, self.quick_preview_editor.as_mut())
        {
            if slot.applied_target != Some((target_line, target_col)) {
                let (pos_line, pos_col) = clamp_editor_position(&text, target_line, target_col);
                slot.state.update(cx, |state, cx| {
                    state.set_cursor_position(
                        gpui_component::input::Position::new(pos_line, pos_col),
                        window,
                        cx,
                    );
                });
                slot.applied_target = Some((target_line, target_col));
            }
        }
    }

    pub(crate) fn render_quick_preview_dialog(
        &self,
        entry: &MockEntry,
        preview: Option<&str>,
        palette: &FmPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_image = is_preview_image(&entry.name);
        let full_path = entry.full_path();
        let editor_slot = if !is_image && preview.is_some() {
            self.quick_preview_editor
                .as_ref()
                .filter(|slot| slot.path == full_path)
        } else {
            None
        };
        let has_editor = editor_slot.is_some();
        let editable = has_editor && self.quick_preview_editable;
        let dialog_w = if has_editor { 760.0 } else { DIALOG_W };
        let image_path = PathBuf::from(&full_path);
        let title_prefix = if editable { "编辑" } else { "快速预览" };
        let save_path = full_path.clone();
        let save_name = entry.name.clone();

        let target_line = self
            .preview_target_line
            .as_ref()
            .filter(|(path, _, _)| path == &full_path)
            .map(|(_, line, col)| (*line, *col));
        dialog_surface(dialog_w, palette)
            .p(px(S_20))
            .gap(px(S_16))
            .when_some(target_line, |el, (line, col)| {
                el.child(
                    div()
                        .px(px(S_8))
                        .py(px(4.0))
                        .rounded(px(R_8))
                        .bg(palette.signal_wash())
                        .text_size(px(FS_12))
                        .text_color(palette.signal())
                        .child(format!("定位：第 {line} 行 · 第 {col} 列")),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(S_8))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(FS_15))
                                    .font_weight(FW_STRONG)
                                    .text_color(palette.text())
                                    .truncate()
                                    .child(format!("{title_prefix} · {}", entry.name)),
                            )
                            .when(has_editor, |el| {
                                el.child(
                                    div()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_muted())
                                        .truncate()
                                        .child(format!("{} · {}", entry.summary, full_path)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(S_6))
                            .when(has_editor, |el| {
                                el.child(
                                    div()
                                        .id("qp-toggle-edit")
                                        .px(px(S_8))
                                        .py(px(4.0))
                                        .rounded(px(R_8))
                                        .bg(if editable {
                                            palette.wash_strong()
                                        } else {
                                            palette.wash()
                                        })
                                        .border_1()
                                        .border_color(palette.line())
                                        .text_size(px(FS_12))
                                        .text_color(palette.text())
                                        .cursor_pointer()
                                        .hover(|s| s.bg(palette.wash_strong()))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.quick_preview_editable =
                                                !this.quick_preview_editable;
                                            cx.notify();
                                        }))
                                        .child(if editable { "只读" } else { "编辑" }),
                                )
                            })
                            .when(editable, |el| {
                                el.child(
                                    div()
                                        .id("qp-save")
                                        .px(px(S_8))
                                        .py(px(4.0))
                                        .rounded(px(R_8))
                                        .bg(palette.signal())
                                        .text_size(px(FS_12))
                                        .text_color(palette.on_accent)
                                        .cursor_pointer()
                                        .hover(|s| s.opacity(0.9))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let Some(slot) = this
                                                .quick_preview_editor
                                                .as_ref()
                                                .filter(|s| s.path == save_path)
                                            else {
                                                return;
                                            };
                                            let content = slot.state.read(cx).value().to_string();
                                            match std::fs::write(&save_path, content.as_bytes()) {
                                                Ok(()) => {
                                                    if let Some(FmOverlay::QuickPreview {
                                                        preview,
                                                        ..
                                                    }) = this.fm.overlay.as_mut()
                                                    {
                                                        *preview = Some(content);
                                                    }
                                                    this.fm.toast = Some(ToastNotice {
                                                        message: format!("已保存：{save_name}"),
                                                        can_undo: false,
                                                    });
                                                }
                                                Err(err) => {
                                                    this.fm.toast = Some(ToastNotice {
                                                        message: format!(
                                                            "保存失败：{save_name}（{err}）"
                                                        ),
                                                        can_undo: false,
                                                    });
                                                }
                                            }
                                            cx.notify();
                                        }))
                                        .child("保存"),
                                )
                            })
                            .child(
                                icon_button_labeled(
                                    "qp-close",
                                    LucideIcon::X,
                                    "关闭快速预览",
                                    IconButtonSize::Compact,
                                    false,
                                    true,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.fm.overlay = None;
                                        this.quick_preview_editor = None;
                                        this.quick_preview_editable = false;
                                        this.preview_target_line = None;
                                        cx.notify();
                                    },
                                )),
                            ),
                    ),
            )
            .when(!has_editor, |el| {
                el.child(
                    div()
                        .py(px(S_20))
                        .rounded(px(R_8))
                        .bg(palette.surface())
                        .border_1()
                        .border_color(palette.line())
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(render_entry_icon(entry, palette, 64.0)),
                )
                .child(
                    div()
                        .text_size(px(FS_14))
                        .text_color(palette.text_muted())
                        .child(entry.summary.clone()),
                )
            })
            .when(is_image, |el| {
                el.child(
                    div()
                        .w_full()
                        .max_h(px(300.0))
                        .rounded(px(R_8))
                        .bg(palette.surface())
                        .border_1()
                        .border_color(palette.line())
                        .p(px(S_8))
                        .flex()
                        .items_center()
                        .justify_center()
                        .overflow_hidden()
                        .child(img(image_path.clone()).max_w(px(440.0)).max_h(px(280.0))),
                )
            })
            .when(!is_image, |el| {
                if let Some(slot) = editor_slot {
                    el.child(
                        div()
                            .id("quick-preview-editor-wrap")
                            .w_full()
                            .h(px(460.0))
                            .min_h_0()
                            .rounded(px(R_8))
                            .border_1()
                            .border_color(palette.line())
                            .overflow_hidden()
                            .child(
                                Editor::new(&slot.state)
                                    .h(px(460.0))
                                    .bordered(false)
                                    .readonly(!editable),
                            ),
                    )
                } else {
                    el.when_some(preview.map(str::to_owned), |el, text| {
                        el.child(
                            div()
                                .id("quick-preview-scroll")
                                .max_h(px(260.0))
                                .w_full()
                                .overflow_y_scroll()
                                .p(px(S_12))
                                .rounded(px(R_8))
                                .bg(palette.wash())
                                .border_1()
                                .border_color(palette.line())
                                .mono_font()
                                .text_size(px(FS_12))
                                .line_height(px(18.0))
                                .text_color(palette.text())
                                .child(text),
                        )
                    })
                    .when(preview.is_none() && !entry.is_dir, |el| {
                        el.child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .child("二进制文件或超过 256KB，不提供文本预览"),
                        )
                    })
                }
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{clamp_editor_position, language_for_filename};

    #[test]
    fn language_for_filename_maps_common_extensions() {
        assert_eq!(language_for_filename("main.rs"), "rust");
        assert_eq!(language_for_filename("app.TSX"), "typescript");
        assert_eq!(language_for_filename("script.py"), "python");
        assert_eq!(language_for_filename("config.json"), "json");
        assert_eq!(language_for_filename("README.md"), "markdown");
        assert_eq!(language_for_filename("Makefile"), "");
        assert_eq!(language_for_filename("data.unknownext"), "");
    }

    #[test]
    fn clamp_editor_position_handles_bounds_crlf_and_empty() {
        let text = "abc\r\n中文行\nlast";
        assert_eq!(clamp_editor_position(text, 1, 2), (0, 1));
        assert_eq!(clamp_editor_position(text, 2, 3), (1, 2));
        assert_eq!(clamp_editor_position(text, 0, 0), (0, 0));
        assert_eq!(clamp_editor_position(text, 99, 1), (2, 0));
        assert_eq!(clamp_editor_position(text, 1, 99), (0, 3));
        assert_eq!(clamp_editor_position(text, 2, 99), (1, 3));
        assert_eq!(clamp_editor_position("", 3, 5), (0, 0));
    }
}
