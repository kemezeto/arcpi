//! 长会话消息窗口化：把连续 (Trace, Assistant) 合并为显示块，并按估算高度只渲染视口附近的消息。

use std::collections::HashMap;

use crate::fm_state::{ChatMessageItem, ChatThread, FileChangeSet, TraceGroup, TraceKind};

pub(crate) const WINDOW_THRESHOLD: usize = 120;
pub(crate) const WINDOW_OVERSCAN_PX: f32 = 360.0;
const BLOCK_BOTTOM_GAP: f32 = 20.0;

pub(crate) enum DisplayItem {
    User {
        mi: usize,
        text: String,
        source: String,
        timestamp: String,
    },
    AssistantTurn {
        trace: Option<TraceGroup>,
        asst_mi: usize,
        parts: Vec<(bool, String)>,
        meta: String,
        changes: Option<FileChangeSet>,
    },
    TraceOnly(TraceGroup),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ChatWindowRange {
    pub start: usize,
    pub end: usize,
    pub top_spacer: f32,
    pub bottom_spacer: f32,
    pub total_height: f32,
    pub windowed: bool,
}

/// 将原始消息合并为显示块（Trace 紧邻 Assistant 时合并成同一回答块）。
pub(crate) fn build_display_items(items: Vec<ChatMessageItem>) -> (Vec<DisplayItem>, Vec<usize>) {
    let raw_count = items.len();
    let mut item_to_display_idx = vec![0usize; raw_count];
    let mut display_items: Vec<DisplayItem> = Vec::with_capacity(raw_count);
    let mut iter = items.into_iter().enumerate().peekable();
    while let Some((mi, item)) = iter.next() {
        let disp_idx = display_items.len();
        item_to_display_idx[mi] = disp_idx;
        match item {
            ChatMessageItem::User {
                text,
                source,
                timestamp,
            } => display_items.push(DisplayItem::User {
                mi,
                text,
                source,
                timestamp,
            }),
            ChatMessageItem::Trace(group) => {
                if matches!(iter.peek(), Some((_, ChatMessageItem::Assistant { .. }))) {
                    if let Some((
                        asst_mi,
                        ChatMessageItem::Assistant {
                            parts,
                            meta,
                            changes,
                        },
                    )) = iter.next()
                    {
                        item_to_display_idx[asst_mi] = disp_idx;
                        display_items.push(DisplayItem::AssistantTurn {
                            trace: Some(group),
                            asst_mi,
                            parts,
                            meta,
                            changes,
                        });
                    }
                } else {
                    display_items.push(DisplayItem::TraceOnly(group));
                }
            }
            ChatMessageItem::Assistant {
                parts,
                meta,
                changes,
            } => display_items.push(DisplayItem::AssistantTurn {
                trace: None,
                asst_mi: mi,
                parts,
                meta,
                changes,
            }),
        }
    }
    (display_items, item_to_display_idx)
}

fn estimate_text_height(parts: &[(bool, String)]) -> f32 {
    let mut total_lines = 0usize;
    for (_, text) in parts {
        for line in text.lines() {
            let chars = line.chars().count().max(1);
            total_lines += chars.div_ceil(56);
        }
    }
    (total_lines.max(1) as f32) * 22.0 + 28.0
}

fn estimate_trace_height(group: &TraceGroup) -> f32 {
    let mut height = 42.0;
    for step in &group.steps {
        height += 38.0;
        if step.expanded {
            height += match step.kind {
                TraceKind::Thought => 60.0 + step.thought_body.len() as f32 * 30.0,
                TraceKind::EditFile | TraceKind::ReadFile => 50.0 + step.lines.len() as f32 * 22.0,
                TraceKind::RunCommand => 70.0 + step.lines.len() as f32 * 20.0,
                _ => 60.0 + step.lines.len() as f32 * 18.0,
            };
        }
    }
    height
}

fn estimate_changes_height(changes: &FileChangeSet) -> f32 {
    if changes.files.is_empty() {
        return 0.0;
    }
    let expanded_lines: usize = changes
        .files
        .iter()
        .filter(|file| file.expanded)
        .map(|file| file.lines.len())
        .sum();
    44.0 + changes.files.len() as f32 * 30.0 + expanded_lines as f32 * 22.0
}

pub(crate) fn estimate_display_heights(items: &[DisplayItem]) -> Vec<f32> {
    items
        .iter()
        .map(|item| {
            let body = match item {
                DisplayItem::User { text, .. } => {
                    let lines = text.chars().count().max(1).div_ceil(43) as f32;
                    44.0 + lines * 22.0 + 22.0
                }
                DisplayItem::TraceOnly(group) => estimate_trace_height(group),
                DisplayItem::AssistantTurn {
                    trace,
                    parts,
                    changes,
                    ..
                } => {
                    let trace_h = trace.as_ref().map(estimate_trace_height).unwrap_or(0.0);
                    let changes_h = changes.as_ref().map(estimate_changes_height).unwrap_or(0.0);
                    trace_h + estimate_text_height(parts) + changes_h + 28.0
                }
            };
            body + BLOCK_BOTTOM_GAP
        })
        .collect()
}

/// 不克隆消息内容，按与 `build_display_items` 相同的合并规则估算每个显示块高度。
pub(crate) fn estimate_thread_display_heights(thread: &ChatThread) -> Vec<f32> {
    let mut heights = Vec::new();
    let mut idx = 0usize;
    while idx < thread.items.len() {
        match &thread.items[idx] {
            ChatMessageItem::User { text, .. } => {
                let lines = text.chars().count().max(1).div_ceil(43) as f32;
                heights.push(44.0 + lines * 22.0 + 22.0 + BLOCK_BOTTOM_GAP);
                idx += 1;
            }
            ChatMessageItem::Trace(group) => {
                if let Some(ChatMessageItem::Assistant { parts, changes, .. }) =
                    thread.items.get(idx + 1)
                {
                    let trace_h = estimate_trace_height(group);
                    let changes_h = changes.as_ref().map(estimate_changes_height).unwrap_or(0.0);
                    heights.push(
                        trace_h + estimate_text_height(parts) + changes_h + 28.0 + BLOCK_BOTTOM_GAP,
                    );
                    idx += 2;
                } else {
                    heights.push(estimate_trace_height(group) + BLOCK_BOTTOM_GAP);
                    idx += 1;
                }
            }
            ChatMessageItem::Assistant { parts, changes, .. } => {
                let changes_h = changes.as_ref().map(estimate_changes_height).unwrap_or(0.0);
                heights.push(estimate_text_height(parts) + changes_h + 28.0 + BLOCK_BOTTOM_GAP);
                idx += 1;
            }
        }
    }
    heights
}

/// 合并估算高度与真实测量高度，得到锚点校正/窗口计算使用的最终高度序列。
pub(crate) fn effective_heights(estimates: &[f32], measured: &HashMap<usize, f32>) -> Vec<f32> {
    estimates
        .iter()
        .enumerate()
        .map(|(idx, estimate)| {
            measured
                .get(&idx)
                .copied()
                .filter(|height| *height >= 1.0)
                .unwrap_or(*estimate)
        })
        .collect()
}

/// 按线程估算并使用探针中的真实高度。
pub(crate) fn effective_thread_display_heights(
    thread: &ChatThread,
    measured: &HashMap<usize, f32>,
) -> Vec<f32> {
    let estimates = estimate_thread_display_heights(thread);
    effective_heights(&estimates, measured)
}

/// 会话窗口锚点状态：记录上次高度、锚定显示块与偏移，用于在高度测量更新后保持视口稳定。
#[derive(Debug, Clone, Default)]
pub(crate) struct ChatAnchorState {
    heights: Vec<f32>,
    anchor_idx: usize,
    anchor_offset: f32,
    last_applied_offset: f32,
    initialized: bool,
}

impl ChatAnchorState {
    /// 计算锚点校正后的滚动偏移；无需校正时返回 None。
    pub(crate) fn reconcile(&mut self, new_heights: Vec<f32>, current_offset: f32) -> Option<f32> {
        let new_heights: Vec<f32> = new_heights.into_iter().map(|h| h.max(1.0)).collect();
        if !self.initialized || self.heights.is_empty() || self.anchor_idx >= new_heights.len() {
            let (idx, within) = anchor_for_offset(&new_heights, current_offset);
            self.heights = new_heights;
            self.anchor_idx = idx;
            self.anchor_offset = within;
            self.last_applied_offset = current_offset;
            self.initialized = true;
            return None;
        }
        if (current_offset - self.last_applied_offset).abs() > 2.0 {
            // 用户滚动或跳转：重新锚定当前视口顶部。
            let (idx, within) = anchor_for_offset(&new_heights, current_offset);
            self.heights = new_heights;
            self.anchor_idx = idx;
            self.anchor_offset = within;
            self.last_applied_offset = current_offset;
            return None;
        }
        let old_offset = anchored_offset(&self.heights, self.anchor_idx, self.anchor_offset);
        let new_offset = anchored_offset(&new_heights, self.anchor_idx, self.anchor_offset);
        let delta = new_offset - old_offset;
        self.heights = new_heights;
        if delta.abs() <= 0.75 {
            self.last_applied_offset = current_offset;
            return None;
        }
        let target = current_offset + delta;
        self.last_applied_offset = target;
        Some(target)
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
}

/// 滚动偏移对应的视口顶部显示块与块内偏移。
pub(crate) fn anchor_for_offset(heights: &[f32], offset_y: f32) -> (usize, f32) {
    if heights.is_empty() {
        return (0, 0.0);
    }
    let (prefixes, _) = prefix_heights(heights);
    let top = (-offset_y).max(0.0);
    let pos = prefixes
        .iter()
        .position(|prefix| *prefix > top)
        .unwrap_or(heights.len());
    let idx = pos.saturating_sub(1).min(heights.len() - 1);
    let within = (top - prefixes[idx]).max(0.0);
    (idx, within)
}

/// 由显示块索引与块内偏移反算滚动偏移（负值）。
pub(crate) fn anchored_offset(heights: &[f32], item_idx: usize, within: f32) -> f32 {
    let idx = item_idx.min(heights.len().saturating_sub(1));
    let top: f32 = heights.iter().take(idx).sum::<f32>() + within.max(0.0);
    -top.max(0.0)
}

fn prefix_heights(heights: &[f32]) -> (Vec<f32>, f32) {
    let mut prefixes = Vec::with_capacity(heights.len() + 1);
    let mut total = 0.0;
    prefixes.push(0.0);
    for height in heights {
        total += height.max(1.0);
        prefixes.push(total);
    }
    (prefixes, total)
}

/// 根据当前滚动偏移与视口高度计算需要渲染的显示块区间与上下占位高度。
pub(crate) fn compute_window(
    heights: &[f32],
    offset_y: f32,
    viewport_h: f32,
    force_all: bool,
) -> ChatWindowRange {
    let count = heights.len();
    let (prefixes, total_height) = prefix_heights(heights);
    if count == 0 {
        return ChatWindowRange {
            start: 0,
            end: 0,
            top_spacer: 0.0,
            bottom_spacer: 0.0,
            total_height: 0.0,
            windowed: false,
        };
    }
    if force_all || count <= WINDOW_THRESHOLD {
        return ChatWindowRange {
            start: 0,
            end: count,
            top_spacer: 0.0,
            bottom_spacer: 0.0,
            total_height,
            windowed: false,
        };
    }
    let viewport_h = viewport_h.max(120.0);
    let scroll_top = (-offset_y).max(0.0);
    let visible_top = (scroll_top - WINDOW_OVERSCAN_PX).max(0.0);
    let visible_bottom = (scroll_top + viewport_h + WINDOW_OVERSCAN_PX).min(total_height);
    let start = prefixes
        .iter()
        .position(|prefix| *prefix >= visible_top)
        .map(|idx| idx.saturating_sub(1))
        .unwrap_or(0);
    let end = prefixes
        .iter()
        .position(|prefix| *prefix >= visible_bottom)
        .unwrap_or(count)
        .min(count);
    let end = end.max(start + 1).min(count);
    let top_spacer = prefixes[start];
    let bottom_spacer = (total_height - prefixes[end]).max(0.0);
    ChatWindowRange {
        start,
        end,
        top_spacer,
        bottom_spacer,
        total_height,
        windowed: true,
    }
}

/// 目标显示块顶部对应的滚动偏移（负值），用于大纲/查找跳转。
pub(crate) fn target_offset_for_item(heights: &[f32], item_idx: usize) -> Option<f32> {
    if heights.is_empty() {
        return None;
    }
    let idx = item_idx.min(heights.len().saturating_sub(1));
    let top: f32 = heights.iter().take(idx).sum();
    Some(-top.max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_user(text: &str) -> ChatMessageItem {
        ChatMessageItem::User {
            text: text.to_owned(),
            source: "本机".to_owned(),
            timestamp: "刚刚".to_owned(),
        }
    }

    #[test]
    fn display_items_merge_adjacent_trace_and_assistant() {
        let items = vec![
            make_user("hi"),
            ChatMessageItem::Trace(TraceGroup {
                id: 1,
                summary: "执行过程".to_owned(),
                expanded: false,
                steps: Vec::new(),
            }),
            ChatMessageItem::Assistant {
                parts: vec![(false, "done".to_owned())],
                meta: String::new(),
                changes: None,
            },
        ];
        let (display, mapping) = build_display_items(items);
        assert_eq!(display.len(), 2);
        assert_eq!(mapping, vec![0, 1, 1]);
    }

    #[test]
    fn window_renders_slice_with_spacers_for_long_history() {
        let heights = vec![100.0; 300];
        let all = compute_window(&heights, 0.0, 600.0, false);
        assert!(all.windowed);
        assert_eq!(all.start, 0);
        assert!(all.end < 300);
        assert!(all.bottom_spacer > 0.0);

        let middle = compute_window(&heights, -10_000.0, 600.0, false);
        assert!(middle.start > 0);
        assert!(middle.end < 300);
        assert!(middle.top_spacer > 0.0);
        assert!(middle.bottom_spacer > 0.0);
        assert!((middle.top_spacer + middle.bottom_spacer) < middle.total_height);
    }

    #[test]
    fn anchor_reconcile_compensates_measured_height_growth_above_viewport() {
        let mut state = ChatAnchorState::default();
        let initial = vec![100.0, 200.0, 300.0, 400.0];
        // 视口顶部位于第 3 个显示块内部 50px 处：offset = -(100+200+300+50)
        assert!(state.reconcile(initial, -650.0).is_none());
        assert_eq!((state.anchor_idx, state.anchor_offset), (3, 50.0));

        // 上方第 2 块真实高度从 200 变为 260（+60），应向下多滚 60px 保持锚点。
        let target = state
            .reconcile(vec![100.0, 260.0, 300.0, 400.0], -650.0)
            .expect("anchor correction");
        assert!((target - (-710.0)).abs() < 0.01);

        // 用户主动滚动后重新锚定，不强行拉回。
        assert!(state
            .reconcile(vec![100.0, 260.0, 300.0, 400.0], -300.0)
            .is_none());
    }

    #[test]
    fn short_history_renders_all_and_target_offset_is_estimated() {
        let heights = vec![50.0, 100.0, 50.0];
        let short = compute_window(&heights, 0.0, 600.0, false);
        assert!(!short.windowed);
        assert_eq!((short.start, short.end), (0, 3));
        assert_eq!(target_offset_for_item(&heights, 2), Some(-150.0));
    }
}
