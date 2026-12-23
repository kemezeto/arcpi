//! 对话文本截断等纯文本辅助逻辑。

/// 按字符边界截断长回复的多段内容，超出部分以省略号结尾。
pub fn truncate_parts_for_display(
    parts: &[(bool, String)],
    max_chars: usize,
) -> Vec<(bool, String)> {
    let mut remaining = max_chars;
    let mut out = Vec::new();
    for (is_code, text) in parts {
        if remaining == 0 {
            break;
        }
        let count = text.chars().count();
        if count <= remaining {
            out.push((*is_code, text.clone()));
            remaining -= count;
        } else {
            let clipped: String = text.chars().take(remaining).collect();
            out.push((*is_code, format!("{clipped}\n…")));
            remaining = 0;
        }
    }
    out
}
