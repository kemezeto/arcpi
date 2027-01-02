//! 长会话消息窗口化：把连续 (Trace, Assistant) 合并为显示块，并按估算高度只渲染视口附近的消息。

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use crate::fm_state::{ChatMessageItem, ChatThread, FileChangeSet, TraceGroup, TraceKind};

pub type ChatHeightProbe = Rc<RefCell<HashMap<usize, f32>>>;
pub type ChatTextBlockProbe = Rc<Cell<Option<[f32; 4]>>>;

pub(crate) const WINDOW_THRESHOLD: usize = 120;
pub(crate) const WINDOW_OVERSCAN_PX: f32 = 360.0;
const BLOCK_BOTTOM_GAP: f32 = 20.0;

#[derive(Clone)]
pub enum DisplayItem {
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
pub struct ChatWindowRange {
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

fn estimate_single_display_height(item: &DisplayItem) -> f32 {
    let body = match item {
        DisplayItem::User { text, .. } => {
            crate::chat_attachments::estimate_user_message_height(text)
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
}

pub(crate) fn estimate_display_heights(items: &[DisplayItem]) -> Vec<f32> {
    items.iter().map(estimate_single_display_height).collect()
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

/// 会话窗口锚点状态：记录锚定显示块与块内偏移，在真实高度更新后保持视口稳定。
#[derive(Debug, Clone, Default)]
pub(crate) struct ChatAnchorState {
    anchor_idx: usize,
    anchor_offset: f32,
    anchor_scroll_offset: f32,
    last_applied_offset: f32,
    initialized: bool,
}

impl ChatAnchorState {
    /// 基于缓存前缀结构计算锚点校正后的滚动偏移；无需校正时返回 None。
    pub(crate) fn reconcile_index(
        &mut self,
        index: &ChatWindowIndex,
        current_offset: f32,
    ) -> Option<f32> {
        let count = index.item_count();
        if count == 0 || !self.initialized || self.anchor_idx >= count {
            let (idx, within) = index.anchor_at_offset(current_offset);
            self.anchor_idx = idx;
            self.anchor_offset = within;
            self.anchor_scroll_offset = index.anchored_offset(idx, within);
            self.last_applied_offset = current_offset;
            self.initialized = true;
            return None;
        }
        if (current_offset - self.last_applied_offset).abs() > 2.0 {
            // 用户滚动或跳转：重新锚定当前视口顶部。
            let (idx, within) = index.anchor_at_offset(current_offset);
            self.anchor_idx = idx;
            self.anchor_offset = within;
            self.anchor_scroll_offset = index.anchored_offset(idx, within);
            self.last_applied_offset = current_offset;
            return None;
        }
        let new_offset = index.anchored_offset(self.anchor_idx, self.anchor_offset);
        let delta = new_offset - self.anchor_scroll_offset;
        self.anchor_scroll_offset = new_offset;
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

#[derive(Debug, Clone, Default)]
struct Fenwick {
    tree: Vec<f32>,
    n: usize,
}

impl Fenwick {
    fn build(heights: &[f32]) -> Self {
        let n = heights.len();
        let mut fenwick = Self {
            tree: vec![0.0; n + 1],
            n,
        };
        for (idx, height) in heights.iter().enumerate() {
            fenwick.add(idx, height.max(1.0));
        }
        fenwick
    }

    fn add(&mut self, idx: usize, delta: f32) {
        if idx >= self.n {
            return;
        }
        let mut i = idx + 1;
        while i <= self.n {
            self.tree[i] += delta;
            i += i.isolate_lowest_one();
        }
    }

    fn prefix_sum(&self, count: usize) -> f32 {
        let mut i = count.min(self.n);
        let mut sum = 0.0;
        while i > 0 {
            sum += self.tree[i];
            i &= i - 1;
        }
        sum
    }

    /// 返回满足 prefix_sum(count) <= target 的最大 count。
    fn lower_bound_prefix_le(&self, target: f32) -> usize {
        if self.n == 0 {
            return 0;
        }
        let mut idx = 0usize;
        let mut remaining = target;
        let mut bit = 1usize << (usize::BITS - 1 - self.n.leading_zeros());
        while bit > 0 {
            let next = idx + bit;
            if next <= self.n && self.tree[next] <= remaining {
                idx = next;
                remaining -= self.tree[next];
            }
            bit >>= 1;
        }
        idx
    }
}

/// 线程级渲染缓存：显示块、索引映射与可增量更新的高度/前缀结构。
pub struct ChatWindowIndex {
    pub revision: u64,
    pub tail_revision: u64,
    pub display_items: Vec<DisplayItem>,
    pub item_to_display_idx: Vec<usize>,
    heights: Vec<f32>,
    fenwick: Fenwick,
    last_window: Range<usize>,
}

impl Default for ChatWindowIndex {
    fn default() -> Self {
        Self {
            revision: 0,
            tail_revision: 0,
            display_items: Vec::new(),
            item_to_display_idx: Vec::new(),
            heights: Vec::new(),
            fenwick: Fenwick::default(),
            last_window: 0..0,
        }
    }
}

impl ChatWindowIndex {
    fn rebuild(&mut self, thread: &ChatThread, measured: &HashMap<usize, f32>) {
        let (display_items, item_to_display_idx) = build_display_items(thread.items.clone());
        let estimates = estimate_display_heights(&display_items);
        let heights = effective_heights(&estimates, measured);
        self.fenwick = Fenwick::build(&heights);
        self.heights = heights;
        self.display_items = display_items;
        self.item_to_display_idx = item_to_display_idx;
        self.revision = thread.view_revision;
        self.tail_revision = thread.tail_revision;
        self.last_window = 0..self.display_items.len();
    }

    /// 线程版本变化时重建缓存；末尾流式增量变化时 O(1) 就地更新尾项；否则仅增量应用当前窗口内的真实高度更新。
    pub fn sync(&mut self, thread: &ChatThread, measured: &HashMap<usize, f32>) {
        let needs_rebuild = self.revision != thread.view_revision
            || self.item_to_display_idx.len() != thread.items.len();
        if needs_rebuild {
            self.rebuild(thread, measured);
            return;
        }
        if self.tail_revision != thread.tail_revision {
            let updated_in_place = match (self.display_items.last_mut(), thread.items.last()) {
                (
                    Some(DisplayItem::AssistantTurn {
                        parts,
                        meta,
                        changes,
                        ..
                    }),
                    Some(ChatMessageItem::Assistant {
                        parts: new_parts,
                        meta: new_meta,
                        changes: new_changes,
                    }),
                ) => {
                    parts.clone_from(new_parts);
                    meta.clone_from(new_meta);
                    changes.clone_from(new_changes);
                    true
                }
                (Some(DisplayItem::TraceOnly(group)), Some(ChatMessageItem::Trace(new_group))) => {
                    group.clone_from(new_group);
                    true
                }
                _ => false,
            };
            if updated_in_place {
                let last_idx = self.display_items.len() - 1;
                let est = estimate_single_display_height(&self.display_items[last_idx]);
                let new_h = measured
                    .get(&last_idx)
                    .copied()
                    .filter(|h| *h >= 1.0)
                    .unwrap_or(est)
                    .max(1.0);
                let old_h = self.heights[last_idx];
                if (new_h - old_h).abs() > f32::EPSILON {
                    self.heights[last_idx] = new_h;
                    self.fenwick.add(last_idx, new_h - old_h);
                }
                self.tail_revision = thread.tail_revision;
            } else {
                self.rebuild(thread, measured);
                return;
            }
        }
        let start = self.last_window.start.min(self.heights.len());
        let end = self.last_window.end.min(self.heights.len());
        for idx in start..end {
            let Some(&height) = measured.get(&idx) else {
                continue;
            };
            let height = height.max(1.0);
            if (self.heights[idx] - height).abs() > 0.5 {
                let delta = height - self.heights[idx];
                self.heights[idx] = height;
                self.fenwick.add(idx, delta);
            }
        }
    }

    pub fn len(&self) -> usize {
        self.display_items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.display_items.is_empty()
    }

    pub fn item_count(&self) -> usize {
        self.heights.len()
    }

    pub fn total_height(&self) -> f32 {
        self.fenwick.prefix_sum(self.heights.len())
    }

    pub fn window(&mut self, offset_y: f32, viewport_h: f32, force_all: bool) -> ChatWindowRange {
        let count = self.display_items.len();
        let total_height = self.total_height();
        if count == 0 {
            self.last_window = 0..0;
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
            self.last_window = 0..count;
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
        let start = if visible_top <= 0.0 {
            0
        } else {
            self.fenwick
                .lower_bound_prefix_le(visible_top)
                .min(count.saturating_sub(1))
        };
        let end = if visible_bottom >= total_height {
            count
        } else {
            (self.fenwick.lower_bound_prefix_le(visible_bottom) + 1).min(count)
        };
        let end = end.max(start + 1).min(count);
        let top_spacer = self.fenwick.prefix_sum(start);
        let bottom_spacer = (total_height - self.fenwick.prefix_sum(end)).max(0.0);
        self.last_window = start..end;
        ChatWindowRange {
            start,
            end,
            top_spacer,
            bottom_spacer,
            total_height,
            windowed: true,
        }
    }

    pub fn target_offset(&self, item_idx: usize) -> Option<f32> {
        if self.heights.is_empty() {
            return None;
        }
        let idx = item_idx.min(self.heights.len().saturating_sub(1));
        Some(-self.fenwick.prefix_sum(idx))
    }

    pub fn anchor_at_offset(&self, offset_y: f32) -> (usize, f32) {
        let count = self.heights.len();
        if count == 0 {
            return (0, 0.0);
        }
        let top = (-offset_y).max(0.0);
        let idx = self
            .fenwick
            .lower_bound_prefix_le(top)
            .min(count.saturating_sub(1));
        let within = (top - self.fenwick.prefix_sum(idx)).max(0.0);
        (idx, within)
    }

    pub fn anchored_offset(&self, item_idx: usize, within: f32) -> f32 {
        let count = self.heights.len();
        if count == 0 {
            return 0.0;
        }
        let idx = item_idx.min(count.saturating_sub(1));
        -(self.fenwick.prefix_sum(idx) + within.max(0.0)).max(0.0)
    }
}

#[cfg(test)]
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
#[cfg(test)]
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
#[cfg(test)]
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

    fn index_from_heights(heights: Vec<f32>) -> ChatWindowIndex {
        let len = heights.len();
        let fenwick = Fenwick::build(&heights);
        ChatWindowIndex {
            revision: 0,
            tail_revision: 0,
            display_items: Vec::new(),
            item_to_display_idx: Vec::new(),
            heights,
            fenwick,
            last_window: 0..len,
        }
    }

    #[test]
    fn anchor_reconcile_compensates_measured_height_growth_above_viewport() {
        let mut state = ChatAnchorState::default();
        let initial = index_from_heights(vec![100.0, 200.0, 300.0, 400.0]);
        // 视口顶部位于第 3 个显示块内部 50px 处：offset = -(100+200+300+50)
        assert!(state.reconcile_index(&initial, -650.0).is_none());
        assert_eq!((state.anchor_idx, state.anchor_offset), (3, 50.0));

        // 上方第 2 块真实高度从 200 变为 260（+60），应向下多滚 60px 保持锚点。
        let grown = index_from_heights(vec![100.0, 260.0, 300.0, 400.0]);
        let target = state
            .reconcile_index(&grown, -650.0)
            .expect("anchor correction");
        assert!((target - (-710.0)).abs() < 0.01);

        // 用户主动滚动后重新锚定，不强行拉回。
        assert!(state.reconcile_index(&grown, -300.0).is_none());
    }

    #[test]
    fn window_index_updates_measured_height_and_finds_window_by_fenwick() {
        let mut thread = ChatThread::live_for("");
        thread.items.clear();
        thread.view_revision = 1;
        for idx in 0..150 {
            thread.items.push(make_user(&format!("message {idx}")));
        }
        let mut index = ChatWindowIndex::default();
        index.sync(&thread, &HashMap::new());
        assert_eq!(index.len(), 150);
        let total_before = index.total_height();
        let window = index.window(-8_000.0, 600.0, false);
        assert!(window.windowed);
        assert!(window.start > 0);
        assert!(window.top_spacer > 0.0);

        let mut measured = HashMap::new();
        measured.insert(window.start, 500.0);
        index.last_window = window.start..window.start + 1;
        index.sync(&thread, &measured);
        assert!(index.total_height() > total_before);
        let target = index.target_offset(window.start + 1).expect("target");
        assert!(target < 0.0);
    }

    #[test]
    fn short_history_renders_all_and_target_offset_is_estimated() {
        let heights = vec![50.0, 100.0, 50.0];
        let short = compute_window(&heights, 0.0, 600.0, false);
        assert!(!short.windowed);
        assert_eq!((short.start, short.end), (0, 3));
        assert_eq!(target_offset_for_item(&heights, 2), Some(-150.0));
    }

    #[test]
    fn sync_tail_only_updates_last_display_item_and_fenwick_in_place() {
        let mut thread = ChatThread::live_for("hi");
        thread.items.push(ChatMessageItem::Assistant {
            parts: vec![(false, "第一段".to_owned())],
            meta: "Claude Code · 流式生成中…".to_owned(),
            changes: None,
        });
        thread.touch_view();

        let mut incremental = ChatWindowIndex::default();
        incremental.sync(&thread, &HashMap::new());
        let old_total = incremental.total_height();

        if let Some(ChatMessageItem::Assistant { parts, .. }) = thread.items.last_mut() {
            parts[0].1.push_str(&"\n追加行".repeat(40));
        }
        thread.touch_tail();
        incremental.sync(&thread, &HashMap::new());

        let mut fresh = ChatWindowIndex::default();
        fresh.sync(&thread, &HashMap::new());

        assert!(incremental.total_height() > old_total);
        assert_eq!(incremental.heights, fresh.heights);
        assert!((incremental.total_height() - fresh.total_height()).abs() < 0.01);
        assert_eq!(incremental.display_items.len(), fresh.display_items.len());
        match (incremental.display_items.last(), fresh.display_items.last()) {
            (
                Some(DisplayItem::AssistantTurn {
                    parts: a_parts,
                    meta: a_meta,
                    ..
                }),
                Some(DisplayItem::AssistantTurn {
                    parts: b_parts,
                    meta: b_meta,
                    ..
                }),
            ) => {
                assert_eq!(a_parts, b_parts);
                assert_eq!(a_meta, b_meta);
            }
            _ => panic!("expected AssistantTurn at tail"),
        }
    }
}
