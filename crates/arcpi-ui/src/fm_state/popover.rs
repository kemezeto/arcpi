//! 浮层/弹窗定位与输入框坐标探测状态（自 `fm_state.rs` 拆分）。

use std::cell::Cell;
use std::rc::Rc;

/// 计算弹出菜单相对于触发按钮的窗口坐标，并在靠近边缘时自动内收/翻转。
pub fn clamp_menu_pos(
    anchor: (f32, f32),
    menu_size: (f32, f32),
    viewport: (f32, f32),
) -> (f32, f32) {
    let margin = 8.0;
    let mut x = anchor.0 + 4.0;
    let mut y = anchor.1 + 10.0;
    if x + menu_size.0 > viewport.0 - margin {
        x = (anchor.0 - menu_size.0 - 4.0).max(margin);
    }
    if y + menu_size.1 > viewport.1 - margin {
        y = (anchor.1 - menu_size.1 - 8.0).max(margin);
    }
    (
        x.clamp(margin, (viewport.0 - menu_size.0 - margin).max(margin)),
        y.clamp(margin, (viewport.1 - menu_size.1 - margin).max(margin)),
    )
}

/// 优先在锚点上方弹出菜单（贴近底部输入卡片按钮，参考图 1~5），空间不足时自动翻向下方。
pub fn clamp_menu_pos_above(
    anchor: (f32, f32),
    menu_size: (f32, f32),
    viewport: (f32, f32),
) -> (f32, f32) {
    let margin = 8.0;
    let mut x = anchor.0 - 8.0;
    if x + menu_size.0 + margin > viewport.0 {
        x = (anchor.0 - menu_size.0 + 16.0).max(margin);
    }
    let mut y = anchor.1 - menu_size.1 - 14.0;
    if y < margin {
        y = (anchor.1 + 14.0).min((viewport.1 - menu_size.1 - margin).max(margin));
    }
    (
        x.clamp(margin, (viewport.0 - menu_size.0 - margin).max(margin)),
        y.clamp(margin, (viewport.1 - menu_size.1 - margin).max(margin)),
    )
}

/// 优先在锚点上方弹出菜单并右对齐锚点（贴近底部右侧模型/速度/上下文按钮），空间不足时自动翻向下方。
pub fn clamp_menu_pos_above_right(
    anchor: (f32, f32),
    menu_size: (f32, f32),
    viewport: (f32, f32),
) -> (f32, f32) {
    let margin = 10.0;
    let x = anchor.0 - menu_size.0 + 28.0;
    let mut y = anchor.1 - menu_size.1 - 14.0;
    if y < margin {
        y = (anchor.1 + 14.0).min((viewport.1 - menu_size.1 - margin).max(margin));
    }
    (
        x.clamp(margin, (viewport.0 - menu_size.0 - margin).max(margin)),
        y.clamp(margin, (viewport.1 - menu_size.1 - margin).max(margin)),
    )
}

/// 输入框托盘与内部按钮行的实时窗口坐标探测句柄（零开销、无跨帧滞后）。
#[derive(Clone, Debug, Default)]
pub struct ComposerProbes {
    pub tray: Rc<Cell<Option<[f32; 4]>>>,
    pub card_bottom: Rc<Cell<Option<f32>>>,
    pub inner_bar_top: Rc<Cell<Option<f32>>>,
    /// 活跃对话回复输入区域（文本起点）窗口坐标，用于鼠标点击定位光标。
    pub reply_input: Rc<Cell<Option<[f32; 4]>>>,
    /// 新建对话输入区域窗口坐标，用于鼠标点击定位光标。
    pub new_chat_input: Rc<Cell<Option<[f32; 4]>>>,
}

/// 底部输入框弹窗水平对齐策略。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopoverAlign {
    /// 左边缘对齐输入框左侧（如 `+`、主机）。
    Left,
    /// 右边缘对齐输入框右侧（如模型、输出速度、上下文）。
    Right,
    /// 以点击位置为基准并在输入框宽度内夹紧（如权限、项目、Git 分支）。
    AnchorClamped,
}

/// 底部输入框弹窗垂直锚定基准线。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopoverBaseline {
    /// 输入框内部按钮行顶边上方一点点（用于 `+`、权限、模型，留出 6px 净空）。
    InnerBarTop,
    /// 输入框下边框上方一点点（用于托盘底栏按钮：本机、项目、Git、速度、上下文，留出 6px 净空）。
    CardBottom,
}

/// 基于输入框托盘真实边界计算「底部向上弹出」坐标 `(left, bottom)`。
/// 通过 GPUI `.bottom(px(bottom))` 锚定，`baseline_y` 取对应基准线 Y 坐标，弹窗底边永远停在其上方 `6px`。
pub fn composer_popover_pos(
    composer: [f32; 4],
    baseline_y: f32,
    anchor_x: f32,
    menu_w: f32,
    viewport: (f32, f32),
    align: PopoverAlign,
) -> (f32, f32) {
    let [comp_left, _comp_top, comp_right, _comp_bottom] = composer;
    let margin = 10.0;
    let gap = 6.0;

    let raw_x = match align {
        PopoverAlign::Left => comp_left,
        PopoverAlign::Right => comp_right - menu_w,
        PopoverAlign::AnchorClamped => {
            (anchor_x - 36.0).clamp(comp_left, (comp_right - menu_w).max(comp_left))
        }
    };
    let left = raw_x.clamp(margin, (viewport.0 - menu_w - margin).max(margin));

    let min_bottom = 16.0;
    let max_bottom = (viewport.1 - 80.0).max(min_bottom);
    let bottom = (viewport.1 - baseline_y + gap).clamp(min_bottom, max_bottom);
    (left, bottom)
}
