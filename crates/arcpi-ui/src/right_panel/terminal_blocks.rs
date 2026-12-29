//! 终端命令块（OSC 133）装饰绘制：左侧色带、结束状态/耗时、折叠占位行与 Sticky Command。
//!
//! 从 `terminal_canvas.rs` 拆出，使网格渲染主模块保持简洁。

use arcpi_contract::TerminalScreenSnapshot;
use gpui::{fill, font, point, px, App, FontWeight, Pixels, Rgba, TextAlign, TextRun, Window};

use crate::theme::FmPalette;

use super::terminal_canvas::{cell_bounds, shape_line};
use super::terminal_pty::{char_display_width, PAD_X};

pub(super) struct RowMetrics {
    pub(super) origin: gpui::Point<Pixels>,
    pub(super) y: f32,
    pub(super) cols: usize,
    pub(super) cell_w: f32,
    pub(super) cell_h: f32,
    pub(super) font_size: f32,
}

fn block_band_color(block: &arcpi_contract::TerminalBlock, palette: &FmPalette) -> Option<Rgba> {
    block.output?;
    if block.running() {
        return Some(palette.text_subtle().alpha(0.6));
    }
    match block.exit {
        Some(0) => Some(palette.success.alpha(0.65)),
        Some(_) => Some(palette.danger.alpha(0.8)),
        None => Some(palette.text_subtle().alpha(0.6)),
    }
}

pub(super) fn paint_block_bands(
    window: &mut Window,
    snap: &TerminalScreenSnapshot,
    origin: gpui::Point<Pixels>,
    y: f32,
    abs_line: u64,
    cell_h: f32,
    palette: &FmPalette,
) {
    if snap.alt_screen || snap.blocks.is_empty() {
        return;
    }
    let line = abs_line;
    for block in &snap.blocks {
        let end = block.end.unwrap_or(u64::MAX);
        if line < block.prompt || line > end {
            continue;
        }
        let Some(color) = block_band_color(block, palette) else {
            continue;
        };
        let top = if line == block.prompt { 2.0 } else { 0.0 };
        let bottom = if block.end == Some(line) { 2.0 } else { 0.0 };
        let height = (cell_h - top - bottom).max(0.0);
        window.paint_quad(fill(cell_bounds(origin, 2.0, y + top, 2.0, height), color));
    }
}

fn format_duration_ms(ms: u32) -> String {
    if ms < 1000 {
        format!("{ms}ms")
    } else if ms < 60_000 {
        format!("{:.1}s", ms as f32 / 1000.0)
    } else {
        format!("{}m{}s", ms / 60_000, (ms % 60_000) / 1000)
    }
}

/// 命令块结束时在命令行右侧显示退出状态与耗时（对齐 Winc `draw_outcome`）。
pub(super) fn paint_block_outcome(
    window: &mut Window,
    cx: &mut App,
    snap: &TerminalScreenSnapshot,
    row_idx: usize,
    abs_line: u64,
    metrics: &RowMetrics,
    palette: &FmPalette,
) {
    if snap.alt_screen || snap.blocks.is_empty() {
        return;
    }
    let line_no = abs_line;
    let Some(block) = snap.blocks.iter().find(|block| block.command == line_no) else {
        return;
    };
    let Some(exit) = block.exit.filter(|_| block.output.is_some()) else {
        return;
    };
    let duration = block
        .duration_ms
        .filter(|&ms| exit != 0 || ms >= 1000)
        .map(format_duration_ms);
    if exit == 0 && duration.is_none() {
        return;
    }
    let used_cells: usize = snap
        .lines
        .get(row_idx)
        .map(|row| {
            row.runs
                .iter()
                .flat_map(|run| run.text.chars())
                .map(char_display_width)
                .sum()
        })
        .unwrap_or(0);
    let mut label = if exit == 0 {
        "✓".to_owned()
    } else {
        format!("✗ {exit}")
    };
    if let Some(duration) = duration {
        label.push(' ');
        label.push_str(&duration);
    }
    let color = if exit == 0 {
        palette.success
    } else {
        palette.danger
    };
    let mut text_font = font(crate::theme::WINDOWS_MONO_FONT);
    text_font.weight = FontWeight::BOLD;
    let run = TextRun {
        len: label.len(),
        font: text_font,
        color: color.into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = shape_line(window, &label, metrics.font_size, &run);
    let width = f32::from(shaped.width());
    let x = metrics.cols as f32 * metrics.cell_w - width - 2.0 * metrics.cell_w;
    if x < PAD_X + used_cells as f32 * metrics.cell_w + 2.0 * metrics.cell_w {
        return;
    }
    let _ = shaped.paint(
        point(metrics.origin.x + px(x), metrics.origin.y + px(metrics.y)),
        px(metrics.cell_h),
        TextAlign::Left,
        None,
        window,
        cx,
    );
}

pub(super) fn paint_fold_row(
    window: &mut Window,
    cx: &mut App,
    block: Option<&arcpi_contract::TerminalBlock>,
    hidden: usize,
    metrics: &RowMetrics,
    palette: &FmPalette,
) {
    let width = metrics.cols as f32 * metrics.cell_w;
    window.paint_quad(fill(
        cell_bounds(metrics.origin, PAD_X, metrics.y, width, metrics.cell_h),
        palette.wash(),
    ));
    if let Some(block) = block {
        if let Some(color) = block_band_color(block, palette) {
            window.paint_quad(fill(
                cell_bounds(metrics.origin, 2.0, metrics.y, 2.0, metrics.cell_h),
                color,
            ));
        }
    }
    let label = format!("⋯ {hidden} 行（点击展开）");
    let run = TextRun {
        len: label.len(),
        font: font(crate::theme::WINDOWS_MONO_FONT),
        color: palette.text_subtle().into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = shape_line(window, &label, metrics.font_size, &run);
    let _ = line.paint(
        point(
            metrics.origin.x + px(PAD_X + metrics.cell_w),
            metrics.origin.y + px(metrics.y),
        ),
        px(metrics.cell_h),
        TextAlign::Left,
        None,
        window,
        cx,
    );
}

/// 当屏幕第一行落在命令输出中时，在第一行叠加显示该命令（Winc sticky command）。
pub(super) fn paint_sticky_command(
    window: &mut Window,
    cx: &mut App,
    block: &arcpi_contract::TerminalBlock,
    metrics: &RowMetrics,
    palette: &FmPalette,
) {
    if block.text.trim().is_empty() {
        return;
    }
    let width = metrics.cols as f32 * metrics.cell_w;
    window.paint_quad(fill(
        cell_bounds(metrics.origin, PAD_X, metrics.y, width, metrics.cell_h),
        palette.overlay(),
    ));
    window.paint_quad(fill(
        cell_bounds(
            metrics.origin,
            PAD_X,
            metrics.y + metrics.cell_h - 1.0,
            width,
            1.0,
        ),
        palette.line(),
    ));
    let run = TextRun {
        len: block.text.len(),
        font: font(crate::theme::WINDOWS_MONO_FONT),
        color: palette.text().into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = shape_line(window, &block.text, metrics.font_size, &run);
    let _ = line.paint(
        point(
            metrics.origin.x + px(PAD_X + metrics.cell_w),
            metrics.origin.y + px(metrics.y),
        ),
        px(metrics.cell_h),
        TextAlign::Left,
        None,
        window,
        cx,
    );
}
