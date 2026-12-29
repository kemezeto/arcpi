//! 终端纯字符分类与几何自绘辅助（方块元素 U+2580–259F、Powerline U+E0B0–E0BF）。
//!
//! 从 `terminal_canvas.rs` 拆出，使网格渲染主模块保持在合理行数内；
//! 这些函数只依赖 `gpui` 基本绘图原语，对齐 Winc `grid.rs` 与 `powerline.rs`。

use gpui::{fill, point, px, size, Bounds, PathBuilder, Pixels, Rgba, Window};

/// 盒绘 / 方块 / Powerline 拼接字符：保持原始字色，不做对比度偏移。
pub(crate) fn is_shape_char(ch: char) -> bool {
    matches!(ch as u32, 0x2500..=0x259f | 0xe0b0..=0xe0d7)
}

/// 方块元素 U+2580–259F：由渲染器拆成矩形绘制（对齐 Winc `grid.rs::draw_block_element`）。
pub(crate) fn is_block_element(ch: char) -> bool {
    matches!(ch as u32, 0x2580..=0x259f)
}

/// Powerline 分隔符 U+E0B0–E0BF：由渲染器自绘，避免字体字形在行高内留下缝隙。
pub(crate) fn is_powerline_char(ch: char) -> bool {
    matches!(ch as u32, 0xe0b0..=0xe0bf)
}

/// Nerd Font 等私有区图标：不参与对比度偏移，避免破坏图标原始观感。
pub(crate) fn is_private_use(ch: char) -> bool {
    matches!(ch as u32, 0xe000..=0xf8ff | 0xf0000..=0xffffd | 0x100000..=0x10fffd)
}

/// 把方块元素（U+2580–259F）拆成矩形，依次交给 `part`；其他字符返回假。
///
/// 对齐 Winc `grid.rs::block_parts`：每个矩形是占格子的比例（左，上，右，下）和不透明度。
/// 浅、中、深阴影的不透明度取 Unicode 字符表标注的 25%、50%、75%。
pub(crate) fn block_parts(c: char, mut part: impl FnMut([f32; 4], f32)) -> bool {
    const UPPER_LEFT: [f32; 4] = [0.0, 0.0, 0.5, 0.5];
    const UPPER_RIGHT: [f32; 4] = [0.5, 0.0, 1.0, 0.5];
    const LOWER_LEFT: [f32; 4] = [0.0, 0.5, 0.5, 1.0];
    const LOWER_RIGHT: [f32; 4] = [0.5, 0.5, 1.0, 1.0];
    const FULL: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
    let eighths = |n: u32| n as f32 / 8.0;
    let code = u32::from(c);
    let quadrants: &[[f32; 4]] = match c {
        '\u{2580}' => &[[0.0, 0.0, 1.0, 0.5]],
        '\u{2581}'..='\u{2588}' => {
            part([0.0, 1.0 - eighths(code - 0x2580), 1.0, 1.0], 1.0);
            return true;
        }
        '\u{2589}'..='\u{258F}' => {
            part([0.0, 0.0, eighths(0x2590 - code), 1.0], 1.0);
            return true;
        }
        '\u{2590}' => &[[0.5, 0.0, 1.0, 1.0]],
        '\u{2591}'..='\u{2593}' => {
            part(FULL, (code - 0x2590) as f32 * 0.25);
            return true;
        }
        '\u{2594}' => &[[0.0, 0.0, 1.0, 0.125]],
        '\u{2595}' => &[[0.875, 0.0, 1.0, 1.0]],
        '\u{2596}' => &[LOWER_LEFT],
        '\u{2597}' => &[LOWER_RIGHT],
        '\u{2598}' => &[UPPER_LEFT],
        '\u{2599}' => &[UPPER_LEFT, LOWER_LEFT, LOWER_RIGHT],
        '\u{259A}' => &[UPPER_LEFT, LOWER_RIGHT],
        '\u{259B}' => &[UPPER_LEFT, UPPER_RIGHT, LOWER_LEFT],
        '\u{259C}' => &[UPPER_LEFT, UPPER_RIGHT, LOWER_RIGHT],
        '\u{259D}' => &[UPPER_RIGHT],
        '\u{259E}' => &[UPPER_RIGHT, LOWER_LEFT],
        '\u{259F}' => &[UPPER_RIGHT, LOWER_LEFT, LOWER_RIGHT],
        _ => return false,
    };
    for &quadrant in quadrants {
        part(quadrant, 1.0);
    }
    true
}

/// 在格子 `at` 内绘制方块元素：相邻格/行之间没有缝隙，避免字体字形高度不足露出底色。
pub(crate) fn paint_block_element(window: &mut Window, c: char, at: Bounds<Pixels>, color: Rgba) {
    let width = f32::from(at.size.width);
    let height = f32::from(at.size.height);
    let origin = at.origin;
    block_parts(c, |[left, top, right, bottom], opacity| {
        let rect = Bounds::new(
            point(origin.x + px(left * width), origin.y + px(top * height)),
            size(px((right - left) * width), px((bottom - top) * height)),
        );
        window.paint_quad(fill(rect, color.alpha(color.a * opacity)));
    });
}

/// 绘制像素对齐的纯色矩形。
pub(crate) fn draw_rect_px(
    window: &mut Window,
    x: Pixels,
    y: Pixels,
    width: Pixels,
    height: Pixels,
    color: Rgba,
) {
    if width <= px(0.0) || height <= px(0.0) {
        return;
    }
    window.paint_quad(fill(Bounds::new(point(x, y), size(width, height)), color));
}

/// Powerline 分隔符：直接按格子画几何形状，对齐 Winc `powerline.rs::draw_powerline`。
pub(crate) fn paint_powerline(window: &mut Window, c: char, at: Bounds<Pixels>, color: Rgba) {
    let origin = at.origin;
    let width = f32::from(at.size.width);
    let height = f32::from(at.size.height);
    if let Some(points) = powerline_outline(c) {
        let mut builder = PathBuilder::stroke(px(1.0));
        for (index, (x, y)) in points.into_iter().enumerate() {
            let target = point(origin.x + px(x * width), origin.y + px(y * height));
            if index == 0 {
                builder.move_to(target);
            } else {
                builder.line_to(target);
            }
        }
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }
        return;
    }
    if powerline_filled_span(c, 0.5).is_none() {
        return;
    }
    let steps = 24usize;
    let mut builder = PathBuilder::fill();
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let (left, _) = powerline_filled_span(c, t).unwrap_or((0.0, 0.0));
        let target = point(origin.x + px(left * width), origin.y + px(t * height));
        if i == 0 {
            builder.move_to(target);
        } else {
            builder.line_to(target);
        }
    }
    for i in (0..=steps).rev() {
        let t = i as f32 / steps as f32;
        let (_, right) = powerline_filled_span(c, t).unwrap_or((0.0, 0.0));
        builder.line_to(point(
            origin.x + px(right * width),
            origin.y + px(t * height),
        ));
    }
    builder.close();
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

fn powerline_round(t: f32) -> f32 {
    (1.0 - (2.0 * t - 1.0).powi(2)).max(0.0).sqrt()
}

pub(crate) fn powerline_filled_span(c: char, t: f32) -> Option<(f32, f32)> {
    let wedge = 1.0 - (2.0 * t - 1.0).abs();
    Some(match c {
        '\u{e0b0}' => (0.0, wedge),
        '\u{e0b2}' => (1.0 - wedge, 1.0),
        '\u{e0b4}' => (0.0, powerline_round(t)),
        '\u{e0b6}' => (1.0 - powerline_round(t), 1.0),
        '\u{e0b8}' => (0.0, t),
        '\u{e0ba}' => (1.0 - t, 1.0),
        '\u{e0bc}' => (0.0, 1.0 - t),
        '\u{e0be}' => (t, 1.0),
        _ => return None,
    })
}

pub(crate) fn powerline_outline(c: char) -> Option<Vec<(f32, f32)>> {
    let arc = |x: fn(f32) -> f32| {
        let steps = 16usize;
        (0..=steps)
            .map(|i| {
                let t = i as f32 / steps as f32;
                (x(powerline_round(t)), t)
            })
            .collect()
    };
    Some(match c {
        '\u{e0b1}' => vec![(0.0, 0.0), (1.0, 0.5), (0.0, 1.0)],
        '\u{e0b3}' => vec![(1.0, 0.0), (0.0, 0.5), (1.0, 1.0)],
        '\u{e0b5}' => arc(|w| w),
        '\u{e0b7}' => arc(|w| 1.0 - w),
        '\u{e0b9}' | '\u{e0bf}' => vec![(0.0, 0.0), (1.0, 1.0)],
        '\u{e0bb}' | '\u{e0bd}' => vec![(1.0, 0.0), (0.0, 1.0)],
        _ => return None,
    })
}
