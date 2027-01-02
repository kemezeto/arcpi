//! 会话内查找（`Ctrl+F`）与左侧大纲导航轨命中联动（借鉴 Kettu `find/` + `outline/found.ts`）。

use gpui::{div, prelude::*, px, AnyElement, Context};

use crate::components::icon;
use crate::fm_state::{ChatMessageItem, NavCheckpoint};
use crate::icons::LucideIcon;
use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, FS_12, FS_13, R_4, R_8, S_12, S_4, S_6, S_8};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindMatch {
    pub item_idx: usize,
    pub count: usize,
}

/// 当前打开的会话查找状态。
#[derive(Debug, Clone, Default)]
pub struct SessionFindState {
    pub open: bool,
    pub query: String,
    pub active_match_idx: usize,
}

impl SessionFindState {
    pub fn open_bar(&mut self) {
        self.open = true;
    }

    pub fn close_bar(&mut self) {
        self.open = false;
        self.query.clear();
        self.active_match_idx = 0;
    }

    pub fn set_query(&mut self, query: String) {
        self.query = query;
        self.active_match_idx = 0;
    }

    pub fn step(&mut self, delta: isize, total_matches: usize) -> Option<usize> {
        if total_matches == 0 {
            self.active_match_idx = 0;
            return None;
        }
        let len = total_matches as isize;
        let next = ((self.active_match_idx as isize + delta).rem_euclid(len)) as usize;
        self.active_match_idx = next;
        Some(next)
    }
}

fn count_occurrences_ci(haystack: &str, needle_lower: &str) -> usize {
    if needle_lower.is_empty() {
        return 0;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let hay = haystack.as_bytes();
        let nb = needle_lower.as_bytes();
        if nb.len() > hay.len() {
            return 0;
        }
        let mut count = 0usize;
        let mut start = 0usize;
        while start + nb.len() <= hay.len() {
            if hay[start..start + nb.len()].eq_ignore_ascii_case(nb) {
                count += 1;
                start += nb.len();
            } else {
                start += 1;
            }
        }
        return count;
    }
    let hay_lower = haystack.to_lowercase();
    let mut count = 0usize;
    let mut start = 0usize;
    while let Some(pos) = hay_lower[start..].find(needle_lower) {
        count += 1;
        start += pos + needle_lower.len();
    }
    count
}

fn count_matches_in_item(
    item: &ChatMessageItem,
    needle_lower: &str,
    scratch: &mut String,
) -> usize {
    match item {
        ChatMessageItem::User { text, .. } => count_occurrences_ci(text, needle_lower),
        ChatMessageItem::Assistant { parts, .. } => {
            if parts.len() == 1 {
                return count_occurrences_ci(&parts[0].1, needle_lower);
            }
            scratch.clear();
            for (_, seg) in parts {
                scratch.push_str(seg);
            }
            count_occurrences_ci(scratch, needle_lower)
        }
        ChatMessageItem::Trace(group) => {
            scratch.clear();
            scratch.push_str(&group.summary);
            for step in &group.steps {
                scratch.push(' ');
                scratch.push_str(&step.label);
                scratch.push(' ');
                scratch.push_str(&step.detail);
            }
            count_occurrences_ci(scratch, needle_lower)
        }
    }
}

/// 扫描会话消息列表返回全部命中消息及其出现次数（大小写不敏感）。
pub fn find_matches_in_thread(items: &[ChatMessageItem], query: &str) -> Vec<FindMatch> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut scratch = String::new();
    items
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            let count = count_matches_in_item(item, &needle, &mut scratch);
            (count > 0).then_some(FindMatch {
                item_idx: idx,
                count,
            })
        })
        .collect()
}

/// 将查找命中汇总到每轮 `NavCheckpoint`（供 `outline_rail` 刻度长度编码）。
pub fn hit_counts_by_nav_turn(nav_items: &[NavCheckpoint], matches: &[FindMatch]) -> Vec<usize> {
    if nav_items.is_empty() {
        return Vec::new();
    }
    let mut hits = vec![0usize; nav_items.len()];
    let is_sorted = nav_items
        .windows(2)
        .all(|pair| pair[0].item_idx <= pair[1].item_idx);
    if is_sorted {
        for m in matches {
            let turn_idx = nav_items
                .partition_point(|nav| nav.item_idx <= m.item_idx)
                .saturating_sub(1);
            hits[turn_idx] += m.count;
        }
        return hits;
    }
    for m in matches {
        let mut turn_idx = 0usize;
        for (i, nav) in nav_items.iter().enumerate() {
            if nav.item_idx <= m.item_idx {
                turn_idx = i;
            } else {
                break;
            }
        }
        hits[turn_idx] += m.count;
    }
    hits
}

/// 渲染会话右上角紧凑查找条。
pub fn render_session_find_bar(
    tab_key: &str,
    find: &SessionFindState,
    matches: &[FindMatch],
    item_to_display_idx: &[usize],
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    if !find.open {
        return div().into_any_element();
    }
    let total_hits: usize = matches.iter().map(|m| m.count).sum();
    let total_msgs = matches.len();
    let count_label = if find.query.trim().is_empty() {
        "输入关键字".to_owned()
    } else if total_msgs == 0 {
        "无匹配".to_owned()
    } else {
        format!(
            "{}/{} · {} 处",
            find.active_match_idx.min(total_msgs - 1) + 1,
            total_msgs,
            total_hits
        )
    };
    let jump_prev_targets: Vec<usize> = matches
        .iter()
        .map(|m| item_to_display_idx.get(m.item_idx).copied().unwrap_or(0))
        .collect();
    let jump_next_targets = jump_prev_targets.clone();
    let key_prev = tab_key.to_owned();
    let key_next = tab_key.to_owned();

    div()
        .id("ac-find-bar")
        .absolute()
        .top(px(S_12))
        .right(px(124.0))
        .w(px(280.0))
        .px(px(S_8))
        .py(px(S_4))
        .rounded(px(R_8))
        .bg(palette.overlay())
        .border_1()
        .border_color(palette.line_strong())
        .shadow(palette.elev_menu())
        .flex()
        .items_center()
        .gap(px(S_6))
        .child(icon(LucideIcon::Search, 13.0, palette.text_subtle()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(FS_13))
                .text_color(if find.query.is_empty() {
                    palette.text_subtle()
                } else {
                    palette.text()
                })
                .truncate()
                .child(if find.query.is_empty() {
                    "在当前会话中查找…".to_owned()
                } else {
                    find.query.clone()
                }),
        )
        .child(
            div()
                .flex_none()
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child(count_label),
        )
        .child(
            div()
                .id("ac-find-prev")
                .p(px(2.0))
                .rounded(px(R_4))
                .cursor_pointer()
                .hover(|s| s.bg(palette.wash_strong()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(idx) = this.session_find.step(-1, jump_prev_targets.len()) {
                        if let Some(&disp) = jump_prev_targets.get(idx) {
                            this.scroll_tab_to_item(&key_prev, disp);
                        }
                    }
                    cx.notify();
                }))
                .child(icon(LucideIcon::ChevronUp, 13.0, palette.text_muted())),
        )
        .child(
            div()
                .id("ac-find-next")
                .p(px(2.0))
                .rounded(px(R_4))
                .cursor_pointer()
                .hover(|s| s.bg(palette.wash_strong()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(idx) = this.session_find.step(1, jump_next_targets.len()) {
                        if let Some(&disp) = jump_next_targets.get(idx) {
                            this.scroll_tab_to_item(&key_next, disp);
                        }
                    }
                    cx.notify();
                }))
                .child(icon(LucideIcon::ChevronDown, 13.0, palette.text_muted())),
        )
        .child(
            div()
                .id("ac-find-close")
                .p(px(2.0))
                .rounded(px(R_4))
                .cursor_pointer()
                .hover(|s| s.bg(palette.wash_strong()))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.session_find.close_bar();
                    cx.notify();
                }))
                .child(icon(LucideIcon::X, 13.0, palette.text_subtle())),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_matches_and_maps_hit_counts_to_nav_turns() {
        let items = vec![
            ChatMessageItem::User {
                text: "检查 Cargo.toml".to_owned(),
                source: "local".to_owned(),
                timestamp: "10:00".to_owned(),
            },
            ChatMessageItem::Assistant {
                parts: vec![(false, "Cargo.toml 依赖 cargo 与 GPUI".to_owned())],
                meta: String::new(),
                changes: None,
            },
            ChatMessageItem::User {
                text: "再看看 README".to_owned(),
                source: "local".to_owned(),
                timestamp: "10:01".to_owned(),
            },
        ];
        let nav = vec![
            NavCheckpoint {
                label: "检查 Cargo.toml".to_owned(),
                date: "10:00".to_owned(),
                item_idx: 0,
            },
            NavCheckpoint {
                label: "再看看 README".to_owned(),
                date: "10:01".to_owned(),
                item_idx: 2,
            },
        ];
        let matches = find_matches_in_thread(&items, "cargo");
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].count, 1);
        assert_eq!(matches[1].count, 2);

        let hits = hit_counts_by_nav_turn(&nav, &matches);
        assert_eq!(hits, vec![3, 0]);
    }

    #[test]
    fn ascii_non_overlapping_and_multi_part_assistant_and_unicode_work() {
        let items = vec![
            ChatMessageItem::User {
                text: "aaaa Café".to_owned(),
                source: "local".to_owned(),
                timestamp: "10:00".to_owned(),
            },
            ChatMessageItem::Assistant {
                parts: vec![(false, "hel".to_owned()), (true, "lo HELLO".to_owned())],
                meta: String::new(),
                changes: None,
            },
        ];
        assert_eq!(find_matches_in_thread(&items, "aa")[0].count, 2);
        assert_eq!(find_matches_in_thread(&items, "café").len(), 1);
        let cross = find_matches_in_thread(&items, "hello");
        assert_eq!(cross.len(), 1);
        assert_eq!(cross[0].count, 2);
    }
}
