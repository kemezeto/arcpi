//! 终端内联图片（Kitty 图形协议）的解码、缓存与放置状态。
//!
//! 对齐 Winc `app/terminal/images.rs` 的主要行为：直接/压缩传输、RGB/RGBA/PNG 解码、
//! 16 MiB 位图上限与 LRU 淘汰、按 `z` 排序的放置列表以及各类删除操作。

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Read;
use std::sync::Arc;

use arcpi_contract::{
    TerminalGraphicsEvent, TerminalImageDelete, TerminalImageFormat, TerminalImagePlacement,
};
use gpui::RenderImage;

/// 单个终端标签最多保留的解码后位图字节数（16 MiB）。
const MAX_TAB_IMAGE_BYTES: usize = 16 << 20;
/// 单个终端标签最多保留的放置条目数。
const MAX_PLACEMENTS: usize = 2048;
/// 单张图片解压后的最大原始字节数（64 MiB）。
const MAX_INFLATED_BYTES: u64 = 64 << 20;
/// 解码后保留的最大边长（像素）。
const MAX_EDGE: u32 = 1600;

type ScaledThumb = ((u32, u32), Arc<RenderImage>);

/// 解码后缓存的终端图片。
#[derive(Clone)]
pub(crate) struct TermImage {
    pub render: Arc<RenderImage>,
    /// 与 `render` 一致的 BGRA8 像素缓冲，供缩略图缩放复用，避免重新解压 PNG/zlib。
    bgra: image::RgbaImage,
    /// 原始图片像素宽高（解码时可能已按 [`MAX_EDGE`] 等比缩小）。
    pub original: (u32, u32),
    /// 缩小绘制时按目标物理像素尺寸懒缓存的一份缩略图。
    scaled: RefCell<Option<ScaledThumb>>,
    used: u64,
}

impl std::fmt::Debug for TermImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TermImage")
            .field("original", &self.original)
            .field("bytes", &self.byte_len())
            .field("scaled_bytes", &self.scaled_bytes())
            .finish()
    }
}

impl TermImage {
    fn byte_len(&self) -> usize {
        let size = self.render.size(0);
        (size.width.0.max(0) as usize)
            .saturating_mul(size.height.0.max(0) as usize)
            .saturating_mul(4)
    }

    fn scaled_bytes(&self) -> usize {
        self.scaled.borrow().as_ref().map_or(0, |((w, h), _)| {
            (*w as usize).saturating_mul(*h as usize).saturating_mul(4)
        })
    }

    fn drop_scaled(&self) -> usize {
        let freed = self.scaled_bytes();
        *self.scaled.borrow_mut() = None;
        freed
    }

    #[cfg(test)]
    fn total_bytes(&self) -> usize {
        self.byte_len().saturating_add(self.scaled_bytes())
    }

    /// 返回适配物理像素尺寸 `(phys_w, phys_h)` 的位图；两边都不大于原图时按需缓存一份缩略图。
    pub(crate) fn render_for_size(&self, phys_w: u32, phys_h: u32) -> Arc<RenderImage> {
        let (w, h) = self.bgra.dimensions();
        if phys_w == 0 || phys_h == 0 || (phys_w, phys_h) == (w, h) || phys_w > w || phys_h > h {
            return self.render.clone();
        }
        let mut slot = self.scaled.borrow_mut();
        if let Some((cached_size, cached_img)) = slot.as_ref() {
            if *cached_size == (phys_w, phys_h) {
                return cached_img.clone();
            }
        }
        let resized = image::imageops::resize(
            &self.bgra,
            phys_w,
            phys_h,
            image::imageops::FilterType::Triangle,
        );
        let render = Arc::new(RenderImage::new(vec![image::Frame::new(resized)]));
        *slot = Some(((phys_w, phys_h), render.clone()));
        render
    }
}

/// 图片放置在折叠视图中的显示偏移与可绘制行区间。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ResolvedImagePlacement {
    /// 放置左上角相对视口第 0 行的行偏移（当图片顶部滚出视口上方时为负数）。
    pub start_display_row: isize,
    /// 实际允许绘制的显示行区间 `[clip_top_row, clip_bottom_row)`（遇折叠行截断，不覆盖折叠条）。
    pub clip_top_row: usize,
    pub clip_bottom_row: usize,
}

/// 将图片放置映射到折叠后的显示视图；若完全落在折叠块内或视口外则返回 `None`。
pub(crate) fn resolve_image_placement_display(
    placement: &TerminalImagePlacement,
    snap_first_line: u64,
    view: &[super::terminal_canvas::TerminalViewRow],
) -> Option<ResolvedImagePlacement> {
    use super::terminal_canvas::TerminalViewRow;

    let rows = u64::from(placement.rows.max(1));
    let anchor = if placement.alt {
        snap_first_line.saturating_add(placement.line)
    } else {
        placement.line
    };
    let img_end = anchor.saturating_add(rows);

    if anchor >= snap_first_line {
        let display_row = view.iter().position(
            |row| matches!(row, TerminalViewRow::Line { abs_line, .. } if *abs_line == anchor),
        )?;
        let mut visible_rows = 0usize;
        for (offset, row) in view[display_row..].iter().enumerate() {
            let expected = anchor.saturating_add(offset as u64);
            if expected >= img_end {
                break;
            }
            match *row {
                TerminalViewRow::Line { abs_line, .. } if abs_line == expected => {
                    visible_rows += 1;
                }
                _ => break,
            }
        }
        (visible_rows > 0).then_some(ResolvedImagePlacement {
            start_display_row: display_row as isize,
            clip_top_row: display_row,
            clip_bottom_row: display_row + visible_rows,
        })
    } else {
        if placement.alt || img_end <= snap_first_line {
            return None;
        }
        if !matches!(
            view.first(),
            Some(TerminalViewRow::Line { abs_line, .. }) if *abs_line == snap_first_line
        ) {
            return None;
        }
        let hidden_top = isize::try_from(snap_first_line - anchor).ok()?;
        let mut visible_rows = 0usize;
        for (offset, row) in view.iter().enumerate() {
            let expected = snap_first_line.saturating_add(offset as u64);
            if expected >= img_end {
                break;
            }
            match *row {
                TerminalViewRow::Line { abs_line, .. } if abs_line == expected => {
                    visible_rows += 1;
                }
                _ => break,
            }
        }
        (visible_rows > 0).then_some(ResolvedImagePlacement {
            start_display_row: -hidden_top,
            clip_top_row: 0,
            clip_bottom_row: visible_rows,
        })
    }
}

/// 一个终端标签的图片与放置状态。
#[derive(Clone, Default, Debug)]
pub struct TerminalImages {
    images: HashMap<u32, TermImage>,
    placements: Vec<TerminalImagePlacement>,
    bytes: usize,
    clock: u64,
}

impl TerminalImages {
    pub(crate) fn is_empty(&self) -> bool {
        self.placements.is_empty()
    }

    /// 回滚缓冲推进时淘汰已完全滚出历史顶部的图片放置（对齐 Winc `prune_history`）。
    pub(crate) fn prune_history(&mut self, oldest_line: u64) {
        if self.placements.is_empty() {
            return;
        }
        let before = self.placements.len();
        self.placements
            .retain(|p| p.alt || p.line.saturating_add(u64::from(p.rows.max(1))) > oldest_line);
        if self.placements.len() != before {
            self.prune_unreferenced();
        }
    }

    /// 处理一条 Kitty 图形协议事件。
    pub(crate) fn apply(&mut self, event: TerminalGraphicsEvent) {
        match event {
            TerminalGraphicsEvent::Transmit {
                id,
                format,
                compressed,
                width,
                height,
                data,
                placement,
            } => {
                if let Some((render, bgra, original)) =
                    decode_image(format, compressed, width, height, &data)
                {
                    self.insert_image(id, render, bgra, original);
                    if let Some(placement) = placement {
                        self.insert_placement(placement);
                    }
                }
            }
            TerminalGraphicsEvent::Place(placement) => {
                if self.images.contains_key(&placement.image_id) {
                    self.insert_placement(placement);
                }
            }
            TerminalGraphicsEvent::Delete(delete) => self.delete(delete),
        }
    }

    /// 按 `z` 升序遍历当前屏幕（`alt`）且匹配层级的有效放置。
    pub(crate) fn iter_visible(
        &self,
        alt: bool,
        below_text: bool,
    ) -> impl Iterator<Item = (&TerminalImagePlacement, &TermImage)> {
        self.placements
            .iter()
            .filter(move |p| p.alt == alt && (p.z < 0) == below_text)
            .filter_map(|p| self.images.get(&p.image_id).map(|img| (p, img)))
    }

    fn tick(&mut self) -> u64 {
        self.clock = self.clock.wrapping_add(1);
        self.clock
    }

    fn insert_image(
        &mut self,
        id: u32,
        render: Arc<RenderImage>,
        bgra: image::RgbaImage,
        original: (u32, u32),
    ) {
        let used = self.tick();
        let image = TermImage {
            render,
            bgra,
            original,
            scaled: RefCell::new(None),
            used,
        };
        let added = image.byte_len();
        if let Some(old) = self.images.insert(id, image) {
            self.bytes = self.bytes.saturating_sub(old.byte_len());
        }
        self.bytes = self.bytes.saturating_add(added);
        self.evict_lru(id);
    }

    fn total_bytes(&self) -> usize {
        let scaled_total: usize = self.images.values().map(TermImage::scaled_bytes).sum();
        self.bytes.saturating_add(scaled_total)
    }

    fn insert_placement(&mut self, placement: TerminalImagePlacement) {
        if placement.placement_id != 0 {
            self.placements.retain(|p| {
                !(p.image_id == placement.image_id && p.placement_id == placement.placement_id)
            });
        }
        let used = self.tick();
        if let Some(img) = self.images.get_mut(&placement.image_id) {
            img.used = used;
        }
        let pos = self.placements.partition_point(|p| p.z <= placement.z);
        self.placements.insert(pos, placement);
        if self.placements.len() > MAX_PLACEMENTS {
            let overflow = self.placements.len() - MAX_PLACEMENTS;
            self.placements.drain(..overflow);
            self.prune_unreferenced();
        }
    }

    fn delete(&mut self, delete: TerminalImageDelete) {
        let mut affected = Vec::new();
        let mut retain = |keep: &mut dyn FnMut(&TerminalImagePlacement) -> bool| {
            self.placements.retain(|p| {
                let ok = keep(p);
                if !ok {
                    affected.push(p.image_id);
                }
                ok
            });
        };
        match delete {
            TerminalImageDelete::All { alt, free } => {
                retain(&mut |p| p.alt != alt);
                if free {
                    self.prune_unreferenced();
                }
            }
            TerminalImageDelete::ById {
                id,
                placement_id,
                free,
            } => {
                retain(&mut |p| {
                    !(p.image_id == id && (placement_id == 0 || p.placement_id == placement_id))
                });
                if free {
                    affected.push(id);
                    self.prune_ids(&affected);
                }
            }
            TerminalImageDelete::AtCursor {
                alt,
                line,
                col,
                free,
            } => {
                retain(&mut |p| !covers_cell(p, alt, line, col));
                if free {
                    self.prune_ids(&affected);
                }
            }
            TerminalImageDelete::AtCell {
                alt,
                line,
                col,
                z,
                free,
            } => {
                retain(&mut |p| {
                    !(covers_cell(p, alt, line, col) && z.is_none_or(|target| p.z == target))
                });
                if free {
                    self.prune_ids(&affected);
                }
            }
            TerminalImageDelete::ByCol { alt, col, free } => {
                retain(&mut |p| !covers_col(p, alt, col));
                if free {
                    self.prune_ids(&affected);
                }
            }
            TerminalImageDelete::ByRow { alt, line, free } => {
                retain(&mut |p| !covers_row(p, alt, line));
                if free {
                    self.prune_ids(&affected);
                }
            }
            TerminalImageDelete::ByZ { alt, z, free } => {
                retain(&mut |p| !(p.alt == alt && p.z == z));
                if free {
                    self.prune_ids(&affected);
                }
            }
            TerminalImageDelete::ClearScreen { alt } => {
                retain(&mut |p| p.alt != alt);
                self.prune_ids(&affected);
            }
        }
    }

    fn prune_ids(&mut self, ids: &[u32]) {
        for &id in ids {
            if !self.placements.iter().any(|p| p.image_id == id) {
                if let Some(removed) = self.images.remove(&id) {
                    self.bytes = self.bytes.saturating_sub(removed.byte_len());
                }
            }
        }
    }

    fn evict_lru(&mut self, keep: u32) {
        if self.total_bytes() <= MAX_TAB_IMAGE_BYTES {
            return;
        }
        // 阶段 1：优先按最近使用顺序释放其他图片的缩略图缓存，尽量保留原图与放置。
        let mut scaled_candidates: Vec<(u64, u32)> = self
            .images
            .iter()
            .filter(|&(&id, img)| id != keep && img.scaled_bytes() > 0)
            .map(|(&id, img)| (img.used, id))
            .collect();
        scaled_candidates.sort_by_key(|(used, _)| *used);
        for (_, id) in scaled_candidates {
            if self.total_bytes() <= MAX_TAB_IMAGE_BYTES {
                return;
            }
            if let Some(img) = self.images.get(&id) {
                let _ = img.drop_scaled();
            }
        }
        // 阶段 2：若仍超预算，再按 LRU 淘汰最旧整图及其放置。
        while self.total_bytes() > MAX_TAB_IMAGE_BYTES && self.images.len() > 1 {
            let Some((&oldest_id, _)) = self
                .images
                .iter()
                .filter(|&(&id, _)| id != keep)
                .min_by_key(|(_, img)| img.used)
            else {
                break;
            };
            if let Some(removed) = self.images.remove(&oldest_id) {
                self.bytes = self.bytes.saturating_sub(removed.byte_len());
                self.placements.retain(|p| p.image_id != oldest_id);
            }
        }
    }

    fn prune_unreferenced(&mut self) {
        let mut live = std::collections::HashSet::with_capacity(self.placements.len());
        for p in &self.placements {
            live.insert(p.image_id);
        }
        self.images.retain(|id, img| {
            let keep = live.contains(id);
            if !keep {
                self.bytes = self.bytes.saturating_sub(img.byte_len());
            }
            keep
        });
    }
}

fn covers_row(p: &TerminalImagePlacement, alt: bool, line: u64) -> bool {
    p.alt == alt && line >= p.line && line < p.line.saturating_add(u64::from(p.rows.max(1)))
}

fn covers_col(p: &TerminalImagePlacement, alt: bool, col: u16) -> bool {
    p.alt == alt && col >= p.col && col < p.col.saturating_add(p.cols.max(1))
}

fn covers_cell(p: &TerminalImagePlacement, alt: bool, line: u64, col: u16) -> bool {
    covers_row(p, alt, line) && covers_col(p, alt, col)
}

fn decode_image(
    format: TerminalImageFormat,
    compressed: bool,
    width: u32,
    height: u32,
    data: &[u8],
) -> Option<(Arc<RenderImage>, image::RgbaImage, (u32, u32))> {
    let inflated;
    let raw = if compressed {
        let mut decoder = flate2::read::ZlibDecoder::new(data);
        let mut out = Vec::new();
        decoder
            .by_ref()
            .take(MAX_INFLATED_BYTES + 1)
            .read_to_end(&mut out)
            .ok()?;
        if out.len() as u64 > MAX_INFLATED_BYTES {
            return None;
        }
        inflated = out;
        &inflated[..]
    } else {
        data
    };
    let rgba = match format {
        TerminalImageFormat::Png => {
            image::load_from_memory_with_format(raw, image::ImageFormat::Png)
                .ok()?
                .to_rgba8()
        }
        TerminalImageFormat::Rgba => {
            let want = checked_image_len(width, height, 4)?;
            if raw.len() < want {
                return None;
            }
            image::RgbaImage::from_raw(width, height, raw[..want].to_vec())?
        }
        TerminalImageFormat::Rgb => {
            let want = checked_image_len(width, height, 3)?;
            if raw.len() < want {
                return None;
            }
            let mut out = Vec::with_capacity(want / 3 * 4);
            for px in raw[..want].as_chunks::<3>().0 {
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
            image::RgbaImage::from_raw(width, height, out)?
        }
    };
    let original = rgba.dimensions();
    let rgba = shrink_if_needed(rgba);
    let (w, h) = rgba.dimensions();
    let mut bytes = rgba.into_raw();
    // GPUI 的 RenderImage 按 BGRA 存放纹理数据。
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(w, h, bytes)?;
    let render = Arc::new(RenderImage::new(vec![image::Frame::new(buffer.clone())]));
    Some((render, buffer, original))
}

fn checked_image_len(width: u32, height: u32, channels: usize) -> Option<usize> {
    if width == 0 || height == 0 {
        return None;
    }
    usize::try_from(u64::from(width) * u64::from(height) * channels as u64).ok()
}

fn shrink_if_needed(rgba: image::RgbaImage) -> image::RgbaImage {
    let (w, h) = rgba.dimensions();
    if w <= MAX_EDGE && h <= MAX_EDGE {
        return rgba;
    }
    let scale = MAX_EDGE as f32 / w.max(h) as f32;
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    image::imageops::resize(&rgba, nw, nh, image::imageops::FilterType::Triangle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placements_cover_cells_and_delete_by_row() {
        let placement = TerminalImagePlacement {
            image_id: 1,
            line: 4,
            col: 3,
            cols: 2,
            rows: 2,
            z: -1,
            ..Default::default()
        };
        assert!(covers_row(&placement, false, 5));
        assert!(!covers_row(&placement, false, 6));
        assert!(covers_col(&placement, false, 4));
        assert!(covers_cell(&placement, false, 4, 3));
        assert!(!covers_cell(&placement, true, 4, 3));

        let mut images = TerminalImages::default();
        images.placements.push(placement);
        images.delete(TerminalImageDelete::ByRow {
            alt: false,
            line: 4,
            free: true,
        });
        assert!(images.placements.is_empty());
        assert!(images.images.is_empty());
    }

    #[test]
    fn transmit_raw_rgba_creates_visible_placement() {
        let mut images = TerminalImages::default();
        images.apply(TerminalGraphicsEvent::Transmit {
            id: 7,
            format: TerminalImageFormat::Rgba,
            compressed: false,
            width: 1,
            height: 1,
            data: vec![10, 20, 30, 255],
            placement: Some(TerminalImagePlacement {
                image_id: 7,
                line: 2,
                cols: 1,
                rows: 1,
                ..Default::default()
            }),
        });
        assert!(!images.is_empty());
        let visible: Vec<_> = images.iter_visible(false, false).collect();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].0.image_id, 7);
        assert_eq!(visible[0].1.original, (1, 1));
    }

    #[test]
    fn prune_history_drops_placements_scrolled_above_oldest_line() {
        let mut images = TerminalImages::default();
        images.placements.push(TerminalImagePlacement {
            image_id: 1,
            line: 2,
            rows: 2,
            ..Default::default()
        });
        images.placements.push(TerminalImagePlacement {
            image_id: 2,
            line: 10,
            rows: 2,
            ..Default::default()
        });
        images.prune_history(5);
        assert_eq!(images.placements.len(), 1);
        assert_eq!(images.placements[0].image_id, 2);
    }

    #[test]
    fn prune_history_treats_zero_rows_as_one_row() {
        let mut images = TerminalImages::default();
        images.placements.push(TerminalImagePlacement {
            image_id: 1,
            line: 5,
            rows: 0,
            ..Default::default()
        });
        images.prune_history(5);
        assert_eq!(images.placements.len(), 1);
        images.prune_history(6);
        assert!(images.placements.is_empty());
    }

    #[test]
    fn folded_image_placement_skips_hidden_clips_and_backfills_bottom() {
        use super::super::terminal_canvas::{build_terminal_view, folded_extra_lines_needed};
        use arcpi_contract::{TerminalBlock, TerminalRowSnapshot, TerminalScreenSnapshot};
        use std::collections::HashSet;

        let snap = TerminalScreenSnapshot {
            cols: 80,
            rows: 6,
            first_line: 10,
            scroll_offset: 5,
            lines: (0..8).map(|_| TerminalRowSnapshot::default()).collect(),
            blocks: vec![TerminalBlock {
                id: 1,
                prompt: 10,
                command: 11,
                output: Some(12),
                end: Some(15),
                exit: Some(0),
                duration_ms: None,
                text: "cmd".to_owned(),
                cwd: String::new(),
            }],
            ..Default::default()
        };
        let folded: HashSet<u32> = [1].into_iter().collect();
        assert_eq!(folded_extra_lines_needed(&snap, &folded), 2);
        let view = build_terminal_view(&snap, &folded);
        // 10, 11, Fold(12..15), 15, 16, 17
        assert_eq!(view.len(), 6);

        // 完全在折叠块内部：隐藏
        let inside = TerminalImagePlacement {
            image_id: 1,
            line: 13,
            rows: 2,
            ..Default::default()
        };
        assert_eq!(resolve_image_placement_display(&inside, 10, &view), None);

        // 起始于折叠块上方并跨入折叠块：在折叠条前截断
        let crossing = TerminalImagePlacement {
            image_id: 2,
            line: 11,
            rows: 4,
            ..Default::default()
        };
        assert_eq!(
            resolve_image_placement_display(&crossing, 10, &view),
            Some(ResolvedImagePlacement {
                start_display_row: 1,
                clip_top_row: 1,
                clip_bottom_row: 2,
            })
        );

        // 折叠补齐底部历史后，原视口外的第 16 行图片进入可见区（display_row = 4）
        let backfilled = TerminalImagePlacement {
            image_id: 3,
            line: 16,
            rows: 2,
            ..Default::default()
        };
        assert_eq!(
            resolve_image_placement_display(&backfilled, 10, &view),
            Some(ResolvedImagePlacement {
                start_display_row: 4,
                clip_top_row: 4,
                clip_bottom_row: 6,
            })
        );

        // 图片顶部滚出视口上方，遇折叠行截断
        let top_clipped = TerminalImagePlacement {
            image_id: 4,
            line: 8,
            rows: 6,
            ..Default::default()
        };
        assert_eq!(
            resolve_image_placement_display(&top_clipped, 10, &view),
            Some(ResolvedImagePlacement {
                start_display_row: -2,
                clip_top_row: 0,
                clip_bottom_row: 2,
            })
        );
    }

    #[test]
    fn delete_inside_folded_block_still_removes_placement_and_frees_image() {
        let mut images = TerminalImages::default();
        images.apply(TerminalGraphicsEvent::Transmit {
            id: 9,
            format: TerminalImageFormat::Rgba,
            compressed: false,
            width: 1,
            height: 1,
            data: vec![1, 2, 3, 255],
            placement: Some(TerminalImagePlacement {
                image_id: 9,
                line: 13,
                col: 2,
                cols: 2,
                rows: 2,
                ..Default::default()
            }),
        });
        assert!(!images.is_empty());
        images.delete(TerminalImageDelete::AtCell {
            alt: false,
            line: 14,
            col: 3,
            z: None,
            free: true,
        });
        assert!(images.is_empty());
        assert!(images.images.is_empty());
    }

    #[test]
    fn scaled_thumbnail_caches_downscale_rebuilds_on_resize_and_skips_upscale() {
        let mut images = TerminalImages::default();
        let raw = vec![120u8; 8 * 8 * 4];
        images.apply(TerminalGraphicsEvent::Transmit {
            id: 1,
            format: TerminalImageFormat::Rgba,
            compressed: false,
            width: 8,
            height: 8,
            data: raw,
            placement: Some(TerminalImagePlacement {
                image_id: 1,
                line: 0,
                cols: 2,
                rows: 2,
                ..Default::default()
            }),
        });
        let img = images.images.get(&1).expect("image stored");
        assert_eq!(img.scaled_bytes(), 0);
        assert_eq!(img.total_bytes(), 8 * 8 * 4);

        // 放大或等尺寸直接返回原图 Arc，不分配缩略图
        let same = img.render_for_size(8, 8);
        assert!(Arc::ptr_eq(&same, &img.render));
        let larger = img.render_for_size(16, 16);
        assert!(Arc::ptr_eq(&larger, &img.render));
        assert_eq!(img.scaled_bytes(), 0);

        // 缩小首次生成缓存，再次同尺寸命中同一 Arc
        let thumb_a = img.render_for_size(4, 4);
        assert!(!Arc::ptr_eq(&thumb_a, &img.render));
        assert_eq!(thumb_a.size(0).width.0, 4);
        assert_eq!(thumb_a.size(0).height.0, 4);
        assert_eq!(img.scaled_bytes(), 4 * 4 * 4);
        assert_eq!(img.total_bytes(), 8 * 8 * 4 + 4 * 4 * 4);
        let thumb_b = img.render_for_size(4, 4);
        assert!(Arc::ptr_eq(&thumb_a, &thumb_b));

        // 换目标尺寸重建缓存
        let thumb_c = img.render_for_size(2, 2);
        assert!(!Arc::ptr_eq(&thumb_a, &thumb_c));
        assert_eq!(img.scaled_bytes(), 2 * 2 * 4);

        // drop_scaled 释放对应字节
        assert_eq!(img.drop_scaled(), 2 * 2 * 4);
        assert_eq!(img.scaled_bytes(), 0);
    }

    #[test]
    fn evict_lru_drops_thumbnails_before_evicting_full_images() {
        let mut images = TerminalImages::default();
        // 插入 2 张 1600×1200 的图片，合计约 14.6 MiB（低于 16 MiB 原图上限）
        let raw_1600 = vec![42u8; 1600 * 1200 * 4];
        for id in [1u32, 2u32] {
            images.apply(TerminalGraphicsEvent::Transmit {
                id,
                format: TerminalImageFormat::Rgba,
                compressed: false,
                width: 1600,
                height: 1200,
                data: raw_1600.clone(),
                placement: Some(TerminalImagePlacement {
                    image_id: id,
                    line: u64::from(id),
                    cols: 4,
                    rows: 4,
                    ..Default::default()
                }),
            });
        }
        // 为图片 1 生成 1000×750 缩略图（约 2.86 MiB），总内存超过 16 MiB 预算
        {
            let img1 = images.images.get(&1).expect("img 1");
            let _ = img1.render_for_size(1000, 750);
            assert!(img1.scaled_bytes() > 0);
        }
        assert!(images.total_bytes() > MAX_TAB_IMAGE_BYTES);

        // 对新图 2 触发淘汰：阶段 1 应先释放图 1 的缩略图，保留两张原图不被误删
        images.evict_lru(2);
        assert_eq!(images.images.len(), 2);
        assert_eq!(images.images.get(&1).expect("img 1").scaled_bytes(), 0);
        assert!(images.total_bytes() <= MAX_TAB_IMAGE_BYTES);
    }
}
