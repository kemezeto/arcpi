//! FLIP 网格/列表拖拽重排引擎（参考 `Arke-main/crates/ui/src/{motion,reorder}.rs`）：
//! 拖起卡片后原位留空、浮空预览跟随指针，经过其他卡片时立即更新顺序并让其余项
//! 2D 平滑滑移让位，松手后从指针位置丝滑落入新格。

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::Hash;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    point, px, AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId,
    IntoElement, Pixels, Point, Styled, Window,
};

const SLIDE_DURATION_SECS: f32 = 0.18;

fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

#[derive(Clone, Copy, Debug)]
struct Slide2d {
    from: (f32, f32),
    started: Instant,
}

impl Slide2d {
    fn live(&self, now: Instant) -> bool {
        !crate::motion::reduce_motion()
            && now.duration_since(self.started).as_secs_f32() < SLIDE_DURATION_SECS
    }

    fn left(&self, now: Instant) -> (f32, f32) {
        if crate::motion::reduce_motion() {
            return (0.0, 0.0);
        }
        let elapsed = now.duration_since(self.started).as_secs_f32();
        let t = (elapsed / SLIDE_DURATION_SECS).clamp(0.0, 1.0);
        let remain = 1.0 - ease_out_cubic(t);
        (self.from.0 * remain, self.from.1 * remain)
    }
}

#[derive(Clone, Copy, Debug)]
struct Settle {
    mouse: Point<Pixels>,
    grab: Point<Pixels>,
    scale: f32,
}

type Spots<K> = HashMap<K, (f32, f32)>;

struct FlipState<K> {
    on: bool,
    drawn: Spots<K>,
    before: Option<(Spots<K>, bool)>,
    slides: HashMap<K, Slide2d>,
    settle: Option<(K, Settle, bool)>,
}

impl<K> Default for FlipState<K> {
    fn default() -> Self {
        Self {
            on: false,
            drawn: HashMap::new(),
            before: None,
            slides: HashMap::new(),
            settle: None,
        }
    }
}

/// 计算松手时拖拽预览中心相对目标格中心的 `(dx, dy)` 初始滑入偏移。
pub fn settle_offset(
    mouse: Point<Pixels>,
    grab: Point<Pixels>,
    home: Bounds<Pixels>,
    scale: f32,
) -> (f32, f32) {
    let axis = |mouse: Pixels, grab: Pixels, start: Pixels, len: Pixels| -> f32 {
        let (mouse, grab, start, len) = (
            f32::from(mouse),
            f32::from(grab),
            f32::from(start),
            f32::from(len),
        );
        let lifted = scale.mul_add(len / 2.0 - grab, mouse);
        lifted - (start + len / 2.0)
    };
    (
        axis(mouse.x, grab.x, home.origin.x, home.size.width),
        axis(mouse.y, grab.y, home.origin.y, home.size.height),
    )
}

/// 跟踪单个网格/列表的 FLIP 位置快照与滑移动画。
pub struct Flip<K> {
    state: RefCell<FlipState<K>>,
}

impl<K> Default for Flip<K> {
    fn default() -> Self {
        Self {
            state: RefCell::new(FlipState::default()),
        }
    }
}

impl<K: Eq + Hash + Clone + 'static> Flip<K> {
    pub fn start(&self) {
        let mut st = self.state.borrow_mut();
        st.on = true;
        st.drawn.clear();
        st.before = None;
        st.slides.clear();
        st.settle = None;
    }

    pub fn stop(&self) {
        self.state.borrow_mut().on = false;
    }

    pub fn moved(&self) {
        if crate::motion::reduce_motion() {
            return;
        }
        let mut st = self.state.borrow_mut();
        if !st.drawn.is_empty() {
            st.before = Some((st.drawn.clone(), false));
        }
    }

    pub fn settle(&self, key: K, mouse: Point<Pixels>, grab: Point<Pixels>, scale: f32) {
        if crate::motion::reduce_motion() {
            return;
        }
        let mut st = self.state.borrow_mut();
        if let Some((before, _)) = st.before.as_mut() {
            before.remove(&key);
        }
        st.settle = Some((key, Settle { mouse, grab, scale }, false));
    }

    pub fn frame(&self) {
        let mut st = self.state.borrow_mut();
        match &mut st.before {
            Some((_, seen)) if *seen => st.before = None,
            Some((_, seen)) => *seen = true,
            None => {}
        }
        match &mut st.settle {
            Some((_, _, seen)) if *seen => st.settle = None,
            Some((_, _, seen)) => *seen = true,
            None => {}
        }
        let now = Instant::now();
        st.slides.retain(|_, s| s.live(now));
        if !st.on && st.before.is_none() && st.slides.is_empty() && st.settle.is_none() {
            st.drawn.clear();
        }
    }

    pub fn wanted(&self) -> bool {
        let st = self.state.borrow();
        st.on || st.before.is_some() || !st.slides.is_empty() || st.settle.is_some()
    }

    pub fn row(self: &Rc<Self>, key: K, child: AnyElement) -> AnyElement {
        if !self.wanted() {
            return child;
        }
        FlipRow {
            key,
            flip: Rc::clone(self),
            child,
        }
        .into_any_element()
    }

    fn place(&self, key: &K, bounds: Bounds<Pixels>) -> (f32, f32) {
        let (x, y) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
        let now = Instant::now();
        let mut st = self.state.borrow_mut();
        let was = st
            .before
            .as_mut()
            .and_then(|(before, _)| before.remove(key));
        if let Some((wx, wy)) = was {
            if (wx - x).abs() > 0.5 || (wy - y).abs() > 0.5 {
                st.slides.insert(
                    key.clone(),
                    Slide2d {
                        from: (wx - x, wy - y),
                        started: now,
                    },
                );
            } else {
                st.slides.remove(key);
            }
        }
        if st.settle.as_ref().is_some_and(|(k, ..)| k == key) {
            if let Some((_, settle, _)) = st.settle.take() {
                let from = settle_offset(settle.mouse, settle.grab, bounds, settle.scale);
                if from.0.abs() > 0.5 || from.1.abs() > 0.5 {
                    st.slides
                        .insert(key.clone(), Slide2d { from, started: now });
                }
            }
        }
        let (dx, dy) = st
            .slides
            .get(key)
            .filter(|s| s.live(now))
            .map_or((0.0, 0.0), |s| s.left(now));
        if st.on {
            st.drawn.insert(key.clone(), (x + dx, y + dy));
        }
        (dx, dy)
    }
}

struct FlipRow<K> {
    key: K,
    flip: Rc<Flip<K>>,
    child: AnyElement,
}

impl<K: Eq + Hash + Clone + 'static> Element for FlipRow<K> {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::LayoutId, Self::RequestLayoutState) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let (dx, dy) = self.flip.place(&self.key, bounds);
        if dx != 0.0 || dy != 0.0 {
            window.request_animation_frame();
        }
        window.with_element_offset(point(px(dx), px(dy)), |window| {
            self.child.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

/// 单个列表或网格的拖拽重排状态控制器。
pub struct Reorder<K> {
    flip: Rc<Flip<K>>,
    lifted: RefCell<Option<K>>,
    active: Cell<bool>,
    grab: Cell<Point<Pixels>>,
}

impl<K> Default for Reorder<K> {
    fn default() -> Self {
        Self {
            flip: Rc::new(Flip::default()),
            lifted: RefCell::new(None),
            active: Cell::new(false),
            grab: Cell::new(Point::default()),
        }
    }
}

impl<K: Eq + Hash + Clone + 'static> Reorder<K> {
    pub fn lift(&self, key: K, grab: Point<Pixels>) {
        self.flip.start();
        self.active.set(true);
        self.grab.set(grab);
        *self.lifted.borrow_mut() = Some(key);
    }

    pub fn end(&self) {
        if self.active.replace(false) {
            *self.lifted.borrow_mut() = None;
            self.flip.stop();
        }
    }

    pub fn frame(&self, dragging: bool) {
        if !dragging {
            self.end();
        }
        self.flip.frame();
    }

    pub fn is_lifted<Q>(&self, key: &Q) -> bool
    where
        K: std::borrow::Borrow<Q>,
        Q: PartialEq + ?Sized,
    {
        self.lifted
            .borrow()
            .as_ref()
            .is_some_and(|lifted| <K as std::borrow::Borrow<Q>>::borrow(lifted) == key)
    }

    pub fn moving(&self) {
        self.flip.moved();
    }

    pub fn settle(&self, key: K, mouse: Point<Pixels>, scale: f32) {
        self.flip.settle(key, mouse, self.grab.get(), scale);
    }

    pub fn item(&self, key: K, item: AnyElement) -> AnyElement {
        self.flip.row(key, item)
    }
}

/// 标记可拖拽排序元素：静止显示手型光标，被提起期间原地隐藏留出空位。
pub fn draggable<E: Styled>(el: E, lifted: bool) -> E {
    let el = el.cursor_pointer();
    if lifted {
        el.invisible()
    } else {
        el
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    #[test]
    fn settle_offset_computes_center_delta() {
        let home = Bounds::new(point(px(100.0), px(200.0)), size(px(80.0), px(60.0)));
        // 指针抓住正中心且与 home 重合、scale=1.0 时偏移为 0
        let (dx, dy) = settle_offset(
            point(px(140.0), px(230.0)),
            point(px(40.0), px(30.0)),
            home,
            1.0,
        );
        assert!(dx.abs() < 1e-4 && dy.abs() < 1e-4);

        // 指针右移 25px、上移 15px 时，偏移对应 (+25, -15)
        let (dx, dy) = settle_offset(
            point(px(165.0), px(215.0)),
            point(px(40.0), px(30.0)),
            home,
            1.0,
        );
        assert!((dx - 25.0).abs() < 1e-4);
        assert!((dy + 15.0).abs() < 1e-4);
    }

    #[test]
    fn reorder_tracks_lift_and_end_lifecycle() {
        let reorder: Reorder<String> = Reorder::default();
        assert!(!reorder.is_lifted("a"));

        reorder.lift("a".to_owned(), point(px(10.0), px(12.0)));
        assert!(reorder.is_lifted("a"));
        assert!(!reorder.is_lifted("b"));

        reorder.frame(true);
        assert!(reorder.is_lifted("a"));

        reorder.frame(false);
        assert!(!reorder.is_lifted("a"));
    }
}
