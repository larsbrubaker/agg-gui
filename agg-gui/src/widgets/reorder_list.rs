//! `ReorderList` — a vertical list of caller rows the user reorders by
//! dragging, with the mouse or a finger.
//!
//! Rows stack top to bottom with a gap, each at the list's full width and
//! its own height. Each row sits in a `ReorderRow` wrapper (`row.rs`), so the
//! list's children are the wrappers and the caller's rows are one level
//! below them.
//!
//! # Gestures (`drag.rs`)
//!
//! Events reach the deepest widget first and bubble up, so a row's own
//! controls (a remove button) keep their clicks: the list acts only on
//! presses its rows did not take.
//!
//! - **Mouse.** A left press on a row that moves more than
//!   [`DRAG_THRESHOLD`] logical px lifts the row; with
//!   [`ReorderList::with_handle_width`] only presses within that many px of
//!   the row's left edge do. A press released before the threshold is a tap,
//!   reported through [`ReorderList::on_tap`].
//! - **Touch.** agg-gui's touch emulation (`crate::touch_emulation`) turns a
//!   finger drag past the tap tolerance into a middle press at the touch-down
//!   point, which the nearest `ScrollView` takes to pan unless something under
//!   the finger takes it first. The list takes that press only on the handle
//!   strip ([`ReorderList::with_handle_width`], else
//!   [`DEFAULT_TOUCH_HANDLE_WIDTH`]): a finger on the handle reorders, a
//!   finger elsewhere still scrolls the page. A finger tap is a tap. A finger
//!   drag outside the handle never reorders, even where nothing scrolls (the
//!   emulator ends such a drag by cancelling its press, so a drop could not
//!   be told from a cancel).
//! - **While dragging** the lifted row follows the pointer (kept within the
//!   list), paints above the others on a shadow, and the others slide out of
//!   its way to open the slot it would land in, the slot whose top is nearest
//!   the lifted row's top. Rows slide with an exponential ease timed on the UI
//!   clock, stepped each layout ([`SLIDE_TIME_CONSTANT`]).
//! - **Release** in a new slot reorders the list's own children (so a caller
//!   that does not rebuild shows the new order) and calls
//!   [`ReorderList::on_reorder`] with `(from, to)`: remove the row at `from`,
//!   then insert it at `to`. A lost pointer capture, Escape, or a touch drag
//!   ended by a second finger or a cancel instead of a lift, puts the row
//!   back without calling it.
//! - **Keyboard.** With focus inside a row, Alt+Up / Alt+Down moves that row
//!   one place, reported through `on_reorder` like a drag.
//!
//! # Auto-scroll
//!
//! Dragging near the top or bottom of an ancestor `ScrollView`'s visible area
//! scrolls it, with no wiring by the caller: the list asks for it through
//! [`edge_scroll`](crate::widgets::scroll_view::edge_scroll), and the
//! innermost `ScrollView` on the pointer's path scrolls itself and
//! re-delivers the pointer to the drag, so the lifted row stays under the
//! pointer and its landing slot follows the moving content. The request is a
//! framework capability rather than list code because any drag inside a
//! scrolling page needs it, and only the `ScrollView` knows its viewport.

use std::cell::Cell;

use web_time::Instant;

use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult, Key, Modifiers};
use crate::geometry::{Point, Rect, Size};
use crate::layout_props::{HAnchor, Insets, VAnchor, WidgetBase};
use crate::widget::Widget;

mod drag;
mod row;

use row::ReorderRow;

/// Logical px a mouse press must travel before it lifts the row.
pub const DRAG_THRESHOLD: f64 = 4.0;

/// The handle strip a finger drags from when no
/// [`ReorderList::with_handle_width`] is set: the common minimum touch
/// target, so a row's leading picture or grip icon is the handle.
pub const DEFAULT_TOUCH_HANDLE_WIDTH: f64 = 48.0;

/// Default gap between rows (logical px).
pub const DEFAULT_REORDER_GAP: f64 = 8.0;

/// Time constant (seconds) of the rows' slide toward their slots: each
/// layout closes `1 - e^(-dt / τ)` of the remaining distance.
pub const SLIDE_TIME_CONSTANT: f64 = 0.05;

/// Distance (px) under which a sliding row snaps to its slot.
const SNAP_DISTANCE: f64 = 0.5;

/// The step assumed for a slide's first layout, which has no previous
/// layout to time from.
const FIRST_SLIDE_SECS: f64 = 1.0 / 60.0;

/// A press that may still become a drag (or a tap).
#[derive(Clone, Copy, Debug)]
struct Press {
    row: usize,
    /// Where it went down, in world space, for the threshold.
    start_world: Point,
    /// Where it went down, measured down from the list's top.
    start_depth: f64,
    /// Whether moving past the threshold lifts the row (a mouse press on
    /// the handle strip, or anywhere without one).
    can_drag: bool,
}

/// The lifted row and where it would land.
#[derive(Clone, Copy, Debug)]
struct Drag {
    from: usize,
    /// Pointer depth minus the row's top at the moment it lifted.
    grab: f64,
    /// The lifted row's top, measured down from the list's top.
    lifted_top: f64,
    /// The index it lands at on release.
    target: usize,
    /// The button whose release drops it.
    button: crate::event::MouseButton,
}

type ReorderCallback = Box<dyn FnMut(usize, usize)>;
type TapCallback = Box<dyn FnMut(usize)>;

pub struct ReorderList {
    bounds: Rect,
    base: WidgetBase,
    /// One `ReorderRow` per caller row, in list order.
    children: Vec<Box<dyn Widget>>,
    gap: f64,
    handle_width: Option<f64>,
    lift_fill: Option<Color>,
    on_reorder: Option<ReorderCallback>,
    on_tap: Option<TapCallback>,

    /// Each row's height and natural top (down from the list's top), and the
    /// list's height, from the last layout.
    heights: Vec<f64>,
    tops: Vec<f64>,
    content_h: f64,

    press: Option<Press>,
    drag: Option<Drag>,
    /// Rows are sliding to their slots after a drop, cancel or key move.
    settling: bool,
    /// When the last slide step ran.
    last_slide: Option<Instant>,
    /// The row a key on its way through the list is going to, with the
    /// serial of that key's dispatch (`Widget::preview_event`).
    key_row: Cell<Option<(usize, u64)>>,
}

impl ReorderList {
    pub fn new(rows: Vec<Box<dyn Widget>>) -> Self {
        Self {
            bounds: Rect::default(),
            base: WidgetBase::new(),
            children: rows
                .into_iter()
                .map(|r| Box::new(ReorderRow::new(r)) as Box<dyn Widget>)
                .collect(),
            gap: DEFAULT_REORDER_GAP,
            handle_width: None,
            lift_fill: None,
            on_reorder: None,
            on_tap: None,
            heights: Vec::new(),
            tops: Vec::new(),
            content_h: 0.0,
            press: None,
            drag: None,
            settling: false,
            last_slide: None,
            key_row: Cell::new(None),
        }
    }

    /// Space between rows (logical px).
    pub fn with_gap(mut self, gap: f64) -> Self {
        self.gap = gap.max(0.0);
        self
    }

    /// Only presses within `width` logical px of a row's left edge start a
    /// drag, with the mouse and with a finger. Without it the mouse drags
    /// from anywhere on a row and a finger from the leftmost
    /// [`DEFAULT_TOUCH_HANDLE_WIDTH`].
    pub fn with_handle_width(mut self, width: f64) -> Self {
        self.handle_width = Some(width.max(0.0));
        self
    }

    /// The lifted row's card colour; default the theme's window fill. Set it
    /// to the page's background when the list sits on another colour.
    pub fn with_lift_fill(mut self, fill: Color) -> Self {
        self.lift_fill = Some(fill);
        self
    }

    /// Called after the user moved a row: remove the row at `from`, then
    /// insert it at `to`. The list has already reordered its own rows.
    pub fn on_reorder(mut self, cb: impl FnMut(usize, usize) + 'static) -> Self {
        self.on_reorder = Some(Box::new(cb));
        self
    }

    /// Called when a row is tapped or clicked without being dragged (and
    /// none of its own controls took the press).
    pub fn on_tap(mut self, cb: impl FnMut(usize) + 'static) -> Self {
        self.on_tap = Some(Box::new(cb));
        self
    }

    pub fn with_margin(mut self, m: Insets) -> Self {
        self.base.margin = m;
        self
    }
    pub fn with_h_anchor(mut self, h: HAnchor) -> Self {
        self.base.h_anchor = h;
        self
    }
    pub fn with_v_anchor(mut self, v: VAnchor) -> Self {
        self.base.v_anchor = v;
        self
    }

    /// How many rows the list holds.
    pub fn row_count(&self) -> usize {
        self.children.len()
    }

    /// The caller's row at `index`, in the list's current order.
    pub fn row(&self, index: usize) -> Option<&dyn Widget> {
        self.wrapper(index).map(|w| w.row())
    }

    /// The caller's row at `index`, mutably.
    pub fn row_mut(&mut self, index: usize) -> Option<&mut dyn Widget> {
        self.wrapper_mut(index).map(|w| w.row_mut())
    }

    /// Whether a row is lifted right now.
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    fn wrapper(&self, index: usize) -> Option<&ReorderRow> {
        self.children
            .get(index)?
            .as_any()?
            .downcast_ref::<ReorderRow>()
    }

    fn wrapper_mut(&mut self, index: usize) -> Option<&mut ReorderRow> {
        self.children
            .get_mut(index)?
            .as_any_mut()?
            .downcast_mut::<ReorderRow>()
    }

    /// A local Y-up position's depth below the list's top.
    fn depth_of(&self, pos: Point) -> f64 {
        self.content_h - pos.y
    }

    /// The row whose band holds `depth` (gaps hold none).
    fn row_at_depth(&self, depth: f64) -> Option<usize> {
        (0..self.tops.len())
            .find(|&i| depth >= self.tops[i] && depth <= self.tops[i] + self.heights[i])
    }

    /// Where each row belongs now: its natural top, or while a row is lifted
    /// the top that leaves its landing slot open (the lifted row's own entry
    /// is its slot).
    fn target_tops(&self) -> Vec<f64> {
        match self.drag {
            Some(d) => tops_with_gap_at(&self.heights, self.gap, d.from, d.target),
            None => self.tops.clone(),
        }
    }

    /// Put row `index` at `top` (down from the list's top).
    fn place(&mut self, index: usize, top: f64) {
        let width = self.bounds.width.max(0.0);
        let content_h = self.content_h;
        let height = self.heights.get(index).copied().unwrap_or(0.0);
        if let Some(w) = self.wrapper_mut(index) {
            w.shown_top = Some(top);
            w.set_bounds(Rect::new(0.0, content_h - top - height, width, height));
        }
    }

    /// One layout's slide: every row eases toward its target (the lifted row
    /// stays under the pointer). Rows snap when nothing is sliding.
    fn slide_rows(&mut self) {
        let targets = self.target_tops();
        let animating = self.drag.is_some() || self.settling;
        let now = crate::clock::now();
        let dt = match (animating, self.last_slide) {
            (false, _) => 0.0,
            (true, None) => FIRST_SLIDE_SECS,
            (true, Some(t)) => now.saturating_duration_since(t).as_secs_f64().min(0.1),
        };
        self.last_slide = animating.then_some(now);
        let k = 1.0 - (-dt / SLIDE_TIME_CONSTANT).exp();
        let lifted = self.drag.map(|d| (d.from, d.lifted_top));
        let mut moving = false;
        for (i, &target) in targets.iter().enumerate() {
            let shown = self.wrapper(i).and_then(|w| w.shown_top);
            let top = match (lifted, shown) {
                (Some((from, top)), _) if from == i => top,
                (_, Some(shown)) if animating => {
                    let next = shown + (target - shown) * k;
                    if (target - next).abs() < SNAP_DISTANCE {
                        target
                    } else {
                        moving = true;
                        next
                    }
                }
                _ => target,
            };
            self.place(i, top);
        }
        if self.drag.is_none() && !moving {
            self.settling = false;
            self.last_slide = None;
            for i in 0..self.children.len() {
                if let Some(w) = self.wrapper_mut(i) {
                    w.raised = false;
                }
            }
        }
        if moving || self.drag.is_some() {
            crate::animation::request_layout();
        }
    }
}

impl Drop for ReorderList {
    fn drop(&mut self) {
        if self.drag.is_some() {
            crate::widgets::scroll_view::edge_scroll::end_edge_scroll();
        }
    }
}

impl Widget for ReorderList {
    crate::widgets::widget_as_any!();

    fn type_name(&self) -> &'static str {
        "ReorderList"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, b: Rect) {
        self.bounds = b;
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }
    fn widget_base(&self) -> Option<&WidgetBase> {
        Some(&self.base)
    }
    fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
        Some(&mut self.base)
    }
    fn margin(&self) -> Insets {
        self.base.margin
    }
    fn h_anchor(&self) -> HAnchor {
        self.base.h_anchor
    }
    fn v_anchor(&self) -> VAnchor {
        self.base.v_anchor
    }

    fn layout(&mut self, available: Size) -> Size {
        let width = available.width;
        self.heights.clear();
        self.tops.clear();
        let mut cursor = 0.0;
        let lift_fill = self.lift_fill;
        for (i, child) in self.children.iter_mut().enumerate() {
            if i > 0 {
                cursor += self.gap;
            }
            let h = child.layout(Size::new(width, available.height)).height;
            self.tops.push(cursor);
            self.heights.push(h);
            cursor += h;
            if let Some(w) = child
                .as_any_mut()
                .and_then(|a| a.downcast_mut::<ReorderRow>())
            {
                w.lift_fill = lift_fill;
            }
        }
        self.content_h = cursor;
        // Rows are placed at the list's width before the parent sets it.
        self.bounds.width = width;
        self.bounds.height = cursor;
        // A drag whose row went away (the caller rebuilt the rows) ends; one
        // whose row is still there lands among the rows measured now.
        if let Some(mut d) = self.drag {
            if d.from >= self.children.len() {
                self.cancel_drag();
            } else {
                let max_top = (cursor - self.heights[d.from]).max(0.0);
                d.lifted_top = d.lifted_top.clamp(0.0, max_top);
                d.target = landing_index(&self.heights, self.gap, d.from, d.lifted_top);
                self.drag = Some(d);
            }
        }
        self.slide_rows();
        Size::new(width, cursor)
    }

    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}

    fn preview_event(&mut self, event: &Event) -> EventResult {
        self.preview(event)
    }

    fn on_event(&mut self, event: &Event) -> EventResult {
        self.handle(event)
    }

    fn on_unconsumed_key(&mut self, key: &Key, _modifiers: Modifiers) -> EventResult {
        if *key == Key::Escape && (self.drag.is_some() || self.press.is_some()) {
            self.cancel_drag();
            return EventResult::Consumed;
        }
        EventResult::Ignored
    }

    fn properties(&self) -> Vec<(&'static str, String)> {
        vec![
            ("rows", self.children.len().to_string()),
            ("gap", format!("{:.1}", self.gap)),
            (
                "handle_width",
                self.handle_width
                    .map_or_else(|| "none".to_string(), |w| format!("{w:.1}")),
            ),
            ("dragging", self.drag.is_some().to_string()),
        ]
    }
}

/// The landing index for a row of `heights[from]` lifted to `lifted_top`:
/// the slot, among the other rows in order, whose top is nearest it.
fn landing_index(heights: &[f64], gap: f64, from: usize, lifted_top: f64) -> usize {
    let mut best = 0;
    let mut best_distance = f64::INFINITY;
    let mut slot_top = 0.0;
    let others = heights
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != from)
        .map(|(_, &h)| h);
    let mut slot = 0;
    for h in others.map(Some).chain(std::iter::once(None)) {
        let distance = (slot_top - lifted_top).abs();
        if distance < best_distance {
            best_distance = distance;
            best = slot;
        }
        if let Some(h) = h {
            slot_top += h + gap;
            slot += 1;
        }
    }
    best
}

/// The tops (down from the list's top, indexed like `heights`) of every row
/// when row `from` moves to index `target`; `from`'s entry is its slot.
fn tops_with_gap_at(heights: &[f64], gap: f64, from: usize, target: usize) -> Vec<f64> {
    let mut tops = vec![0.0; heights.len()];
    let mut cursor = 0.0;
    let mut slot = 0;
    for (i, &h) in heights.iter().enumerate() {
        if i == from {
            continue;
        }
        if slot == target {
            tops[from] = cursor;
            cursor += heights[from] + gap;
        }
        tops[i] = cursor;
        cursor += h + gap;
        slot += 1;
    }
    if slot == target && from < heights.len() {
        tops[from] = cursor;
    }
    tops
}

#[cfg(test)]
#[path = "reorder_list_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "reorder_list_touch_tests.rs"]
mod touch_tests;
