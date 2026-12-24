//! 输入框增强辅助：输入历史回溯（`↑/↓`）、列表回车续号、拖拽调高与粘贴图片/文件附件。

use std::path::{Path, PathBuf};

/// 输入框拖拽高度上下限（像素）。
pub const COMPOSER_MIN_H: f32 = 72.0;
pub const COMPOSER_MAX_H: f32 = 360.0;

pub fn clamp_composer_height(raw: f32) -> f32 {
    raw.clamp(COMPOSER_MIN_H, COMPOSER_MAX_H)
}

/// 当前会话输入框的发送历史回溯状态（保留未发送草稿，对齐 Kettu `use-input-history.ts`）。
#[derive(Debug, Clone, Default)]
pub struct InputHistoryState {
    items: Vec<String>,
    cursor: Option<usize>,
    saved_draft: String,
}

impl InputHistoryState {
    pub fn push_sent(&mut self, text: &str) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        if self.items.last().map(String::as_str) != Some(trimmed) {
            self.items.push(trimmed.to_owned());
            if self.items.len() > 100 {
                self.items.remove(0);
            }
        }
        self.cursor = None;
        self.saved_draft.clear();
    }

    /// 按 `↑` 向前翻阅历史提示词；首次翻阅时保存当前未发送草稿。
    pub fn recall_prev(&mut self, current_text: &str) -> Option<String> {
        if self.items.is_empty() {
            return None;
        }
        let next_idx = match self.cursor {
            None => {
                self.saved_draft = current_text.to_owned();
                self.items.len() - 1
            }
            Some(0) => 0,
            Some(i) => i - 1,
        };
        self.cursor = Some(next_idx);
        self.items.get(next_idx).cloned()
    }

    /// 按 `↓` 向后返回；越过最新历史时恢复之前保存的草稿。
    pub fn recall_next(&mut self) -> Option<String> {
        let idx = self.cursor?;
        if idx + 1 < self.items.len() {
            let next_idx = idx + 1;
            self.cursor = Some(next_idx);
            self.items.get(next_idx).cloned()
        } else {
            self.cursor = None;
            Some(std::mem::take(&mut self.saved_draft))
        }
    }

    pub fn is_recalling(&self) -> bool {
        self.cursor.is_some()
    }

    pub fn reset_cursor(&mut self) {
        self.cursor = None;
        self.saved_draft.clear();
    }
}

/// 列表回车续号决策（对齐 Kettu `ordered-list.ts`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListContinuation {
    None,
    /// 在光标处插入换行及续号前缀（例如 `"\n2. "` 或 `"\n- "`）。
    Insert(String),
    /// 当前行仅含空列表标记，清除该前缀字节数以结束列表。
    ClearEmptyPrefix(usize),
}

/// 分析光标前的当前行文本并返回列表续号方案。
pub fn list_continuation_for_line(line: &str) -> ListContinuation {
    let indent_len = line
        .bytes()
        .take_while(|b| *b == b' ' || *b == b'\t')
        .count();
    let indent = &line[..indent_len];
    let rest = &line[indent_len..];

    // 任务清单：`- [ ] ` / `- [x] ` / `* [ ] `
    for marker in ["- [ ] ", "- [x] ", "- [X] ", "* [ ] ", "* [x] ", "* [X] "] {
        if let Some(after) = rest.strip_prefix(marker) {
            return if after.trim().is_empty() {
                ListContinuation::ClearEmptyPrefix(indent_len + marker.len())
            } else {
                let next_marker = if marker.starts_with('*') {
                    "* [ ] "
                } else {
                    "- [ ] "
                };
                ListContinuation::Insert(format!("\n{indent}{next_marker}"))
            };
        }
    }

    // 无序列表：`- ` / `* ` / `+ `
    for marker in ["- ", "* ", "+ "] {
        if let Some(after) = rest.strip_prefix(marker) {
            return if after.trim().is_empty() {
                ListContinuation::ClearEmptyPrefix(indent_len + marker.len())
            } else {
                ListContinuation::Insert(format!("\n{indent}{marker}"))
            };
        }
    }

    // 有序列表：`1. ` / `42. ` / `3) `
    let digit_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_len > 0 {
        let after_digits = &rest[digit_len..];
        let delim = if after_digits.starts_with(". ") {
            Some(". ")
        } else if after_digits.starts_with(") ") {
            Some(") ")
        } else {
            None
        };
        if let Some(delim) = delim {
            if let Ok(num) = rest[..digit_len].parse::<u64>() {
                let after = &after_digits[delim.len()..];
                return if after.trim().is_empty() {
                    ListContinuation::ClearEmptyPrefix(indent_len + digit_len + delim.len())
                } else {
                    ListContinuation::Insert(format!("\n{indent}{}{delim}", num + 1))
                };
            }
        }
    }

    ListContinuation::None
}

/// 待随消息发送的本地附件（粘贴的截图或文件路径）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposerAttachment {
    pub id: u64,
    pub label: String,
    pub path: PathBuf,
    pub is_image: bool,
}

/// 保存剪贴板图片原始字节到 `%LOCALAPPDATA%\ArcPi\attachments\`。
pub fn save_pasted_image_bytes(bytes: &[u8], ext: &str) -> std::io::Result<PathBuf> {
    let dir = crate::settings_extras::arcpi_app_dir().join("attachments");
    std::fs::create_dir_all(&dir)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let safe_ext = match ext {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" => ext,
        _ => "png",
    };
    let path = dir.join(format!("paste-{stamp}.{safe_ext}"));
    std::fs::write(&path, bytes)?;
    Ok(path)
}

/// 从文件路径构造展示用短标签。
pub fn attachment_label(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// 将附件路径附加到 outgoing prompt 末尾（零协议破坏，Agent CLI 可直接读取本地图片/文件）。
pub fn format_prompt_with_attachments(prompt: &str, attachments: &[ComposerAttachment]) -> String {
    format_prompt_with_attachments_for_host(prompt, attachments, None)
}

/// 宿主感知的附件路径格式化：WSL 会话将 Windows 附件路径转换为发行版内 POSIX 路径。
pub fn format_prompt_with_attachments_for_host(
    prompt: &str,
    attachments: &[ComposerAttachment],
    wsl_distro: Option<&str>,
) -> String {
    if attachments.is_empty() {
        return prompt.to_owned();
    }
    let mut out = prompt.to_owned();
    out.push_str("\n\n附件：\n");
    for att in attachments {
        let raw = att.path.to_string_lossy();
        let display = wsl_distro
            .and_then(|distro| arcpi_contract::map_windows_path_to_wsl(&raw, distro))
            .unwrap_or_else(|| raw.into_owned());
        out.push_str(&format!("- {display}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_history_recalls_and_restores_unsent_draft() {
        let mut h = InputHistoryState::default();
        assert_eq!(h.recall_prev("draft"), None);
        h.push_sent("first");
        h.push_sent("second");
        h.push_sent("second"); // consecutive dup ignored

        assert_eq!(h.recall_prev("my draft"), Some("second".to_owned()));
        assert_eq!(h.recall_prev("ignored"), Some("first".to_owned()));
        assert_eq!(h.recall_prev("ignored"), Some("first".to_owned()));
        assert_eq!(h.recall_next(), Some("second".to_owned()));
        assert_eq!(h.recall_next(), Some("my draft".to_owned()));
        assert_eq!(h.recall_next(), None);
        assert!(!h.is_recalling());
    }

    #[test]
    fn list_continuation_handles_ordered_unordered_tasks_and_empty_items() {
        assert_eq!(
            list_continuation_for_line("plain text"),
            ListContinuation::None
        );
        assert_eq!(
            list_continuation_for_line("1. item one"),
            ListContinuation::Insert("\n2. ".to_owned())
        );
        assert_eq!(
            list_continuation_for_line("  9) item"),
            ListContinuation::Insert("\n  10) ".to_owned())
        );
        assert_eq!(
            list_continuation_for_line("  2.   "),
            ListContinuation::ClearEmptyPrefix(5)
        );
        assert_eq!(
            list_continuation_for_line("- bullet"),
            ListContinuation::Insert("\n- ".to_owned())
        );
        assert_eq!(
            list_continuation_for_line("- "),
            ListContinuation::ClearEmptyPrefix(2)
        );
        assert_eq!(
            list_continuation_for_line("  - [x] done task"),
            ListContinuation::Insert("\n  - [ ] ".to_owned())
        );
    }

    #[test]
    fn format_prompt_appends_attachment_paths_and_clamps_height() {
        assert_eq!(clamp_composer_height(10.0), COMPOSER_MIN_H);
        assert_eq!(clamp_composer_height(999.0), COMPOSER_MAX_H);
        assert_eq!(format_prompt_with_attachments("hi", &[]), "hi");
        let atts = vec![ComposerAttachment {
            id: 1,
            label: "paste-1.png".to_owned(),
            path: PathBuf::from(r"C:\tmp\paste-1.png"),
            is_image: true,
        }];
        let out = format_prompt_with_attachments("看下这张图", &atts);
        assert!(out.contains("看下这张图"));
        assert!(out.contains(r"- C:\tmp\paste-1.png"));

        let wsl =
            format_prompt_with_attachments_for_host("看下这张图", &atts, Some("Ubuntu-24.04"));
        assert!(wsl.contains("- /mnt/c/tmp/paste-1.png"));
    }
}
