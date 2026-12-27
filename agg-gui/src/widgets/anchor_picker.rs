//! `AnchorPicker` — a compact 3 × 3 grid of small square cells, one of them
//! filled, that picks a horizontal and a vertical anchor at once: which side
//! of something stays put (a part growing from its centre, a side or a
//! corner), or how text aligns in a box.
//!
//! The value is an [`AnchorChoice`]: an [`AnchorSide`] (start / center /
//! end) on each axis. Columns run left to right: `h = Start` is the left
//! column, `End` the right. Rows follow agg-gui's Y-up convention: `v =
//! Start` is the **bottom** row and `v = End` the **top** row. A caller
//! picking a side of a part in a top view (screen up = +Y = back) therefore
//! maps front to `Start` and back to `End`.
//!
//! Selection is bound to an `Rc<Cell<AnchorChoice>>` the caller owns, the
//! same bidirectional-cell pattern as [`SegmentedControl`] and
//! `RadioGroup::with_selected_cell`: the cell is read every paint and written
//! when the user picks a cell, so an external write (an undo) shows on the
//! next frame without rebuilding the widget. [`AnchorPicker::on_change`]
//! fires once per user change, never for external writes.
//!
//! Input follows `SegmentedControl`: a cell is picked when the left button is
//! released over the cell it was pressed on (touch arrives as the same
//! events), each cell's hit area is a full third of the widget on each axis
//! so the gaps between cells never miss, and the focused picker moves its
//! selection with the arrow keys (Up toward the top row), clamped at the
//! edges with no wrap; an arrow at an edge is consumed so it does not scroll
//! an enclosing view.
//!
//! Each cell carries a caller-supplied tooltip, the cell's spoken name
//! ("Front Left", "Center", worded and localized by the app). The hovered
//! cell's tooltip is the widget's [`Widget::tooltip_text`], keyed by cell
//! through [`Widget::tooltip_key`] so moving to another cell re-arms the tip.
//! GUI automation finds a cell by its name ([`AnchorPicker::with_cell_name`],
//! else its tooltip) through [`Widget::find_named_targets`].
//!
//! Sizes are logical units, so the picker scales with the UI scale like every
//! other control; the default side fits a 24-unit property row.
//!
//! [`SegmentedControl`]: crate::widgets::SegmentedControl
//!
//! Unit tests live in `anchor_picker_tests.rs`, pulled in as a child module.

#[cfg(test)]
#[path = "anchor_picker_tests.rs"]
mod tests;

use std::cell::Cell;
use std::rc::Rc;

use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult, Key, MouseButton};
use crate::geometry::{Point, Rect, Size};
use crate::layout_props::{HAnchor, Insets, VAnchor, WidgetBase};
use crate::theme::Visuals;
use crate::widget::Widget;
use crate::NamedTarget;

/// Default side of the square picker: one property-panel row.
const DEFAULT_SIDE: f64 = 24.0;
/// Space between the widget edge and the outer cells; holds the focus ring.
const PAD: f64 = 1.0;
/// Space between neighbouring cells.
const GAP: f64 = 2.0;
/// Corner radius of each cell.
const CELL_RADIUS: f64 = 1.5;

/// One axis of an anchor: the start side, the middle, or the end side.
/// Horizontally start is left; vertically (Y-up) start is the bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AnchorSide {
    Start,
    Center,
    End,
}

impl AnchorSide {
    /// The three sides in axis order: start, center, end.
    pub const ALL: [AnchorSide; 3] = [AnchorSide::Start, AnchorSide::Center, AnchorSide::End];

    /// 0 for start, 1 for center, 2 for end.
    pub fn index(self) -> usize {
        match self {
            AnchorSide::Start => 0,
            AnchorSide::Center => 1,
            AnchorSide::End => 2,
        }
    }

    /// The side at `index` (0, 1, 2); any larger index is the end.
    pub fn from_index(index: usize) -> Self {
        match index {
            0 => AnchorSide::Start,
            1 => AnchorSide::Center,
            _ => AnchorSide::End,
        }
    }

    /// One step toward the end (`dir > 0`) or the start, clamped.
    fn step(self, dir: i32) -> Self {
        match (self, dir.signum()) {
            (AnchorSide::Start, 1) => AnchorSide::Center,
            (AnchorSide::Center, 1) => AnchorSide::End,
            (AnchorSide::End, -1) => AnchorSide::Center,
            (AnchorSide::Center, -1) => AnchorSide::Start,
            (side, _) => side,
        }
    }
}

/// A picked cell: the horizontal and the vertical anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AnchorChoice {
    /// Column: start = left.
    pub h: AnchorSide,
    /// Row: start = bottom, end = top (Y-up).
    pub v: AnchorSide,
}

impl AnchorChoice {
    /// The middle cell.
    pub const CENTER: AnchorChoice = AnchorChoice::new(AnchorSide::Center, AnchorSide::Center);

    /// Every cell in reading order: the top row left to right, then the
    /// middle row, then the bottom row.
    pub const ALL: [AnchorChoice; 9] = {
        use AnchorSide::{Center as C, End as E, Start as S};
        [
            AnchorChoice::new(S, E),
            AnchorChoice::new(C, E),
            AnchorChoice::new(E, E),
            AnchorChoice::new(S, C),
            AnchorChoice::new(C, C),
            AnchorChoice::new(E, C),
            AnchorChoice::new(S, S),
            AnchorChoice::new(C, S),
            AnchorChoice::new(E, S),
        ]
    };

    pub const fn new(h: AnchorSide, v: AnchorSide) -> Self {
        Self { h, v }
    }

    /// Storage slot of this cell: `v * 3 + h` by axis index.
    fn slot(self) -> usize {
        self.v.index() * 3 + self.h.index()
    }
}

impl Default for AnchorChoice {
    fn default() -> Self {
        Self::CENTER
    }
}

/// A 3 × 3 anchor picker. See the module docs.
pub struct AnchorPicker {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    base: WidgetBase,
    /// Shared selection cell — the source of truth for the picked cell.
    selected: Rc<Cell<AnchorChoice>>,
    side: f64,
    /// Per-cell tooltip by [`AnchorChoice::slot`].
    tooltips: [Option<String>; 9],
    /// Per-cell automation name by slot; a cell without one answers to its
    /// tooltip.
    names: [Option<String>; 9],
    on_change: Option<Box<dyn FnMut(AnchorChoice)>>,
    /// Live enabled gate (`None` = enabled).
    enabled_fn: Option<Rc<dyn Fn() -> bool>>,
    hovered: Option<AnchorChoice>,
    pressed: Option<AnchorChoice>,
    focused: bool,
}

impl AnchorPicker {
    /// A picker bound to `selected`.
    pub fn new(selected: Rc<Cell<AnchorChoice>>) -> Self {
        Self {
            bounds: Rect::default(),
            children: Vec::new(),
            base: WidgetBase::new(),
            selected,
            side: DEFAULT_SIDE,
            tooltips: Default::default(),
            names: Default::default(),
            on_change: None,
            enabled_fn: None,
            hovered: None,
            pressed: None,
            focused: false,
        }
    }

    /// Side of the square picker in logical units (default 24, one property
    /// row). The cells share what is left after the padding and gaps.
    pub fn with_side(mut self, side: f64) -> Self {
        self.side = side.max(3.0 + 2.0 * PAD + 2.0 * GAP);
        self
    }

    /// The tooltip, and spoken name, of one cell.
    pub fn with_cell_tooltip(mut self, cell: AnchorChoice, text: impl Into<String>) -> Self {
        self.tooltips[cell.slot()] = Some(text.into());
        self
    }

    /// A stable automation name for one cell, for when its tooltip is
    /// localized. Without one, automation finds the cell by its tooltip.
    pub fn with_cell_name(mut self, cell: AnchorChoice, name: impl Into<String>) -> Self {
        self.names[cell.slot()] = Some(name.into());
        self
    }

    /// Called with the new choice whenever the user changes the selection
    /// (pointer or keyboard). Not called for external cell writes, nor for
    /// a pick of the cell already selected.
    pub fn on_change(mut self, cb: impl FnMut(AnchorChoice) + 'static) -> Self {
        self.on_change = Some(Box::new(cb));
        self
    }

    /// Gate the picker on a live predicate: while it returns `false` the
    /// picker paints disabled and ignores input.
    pub fn with_enabled_fn(mut self, f: impl Fn() -> bool + 'static) -> Self {
        self.enabled_fn = Some(Rc::new(f));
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

    /// The picked cell.
    pub fn selected(&self) -> AnchorChoice {
        self.selected.get()
    }

    /// Programmatic selection: writes the cell, does NOT fire `on_change`.
    pub fn set_selected(&mut self, choice: AnchorChoice) {
        self.selected.set(choice);
        crate::animation::request_draw();
    }

    /// Shared selection cell.
    pub fn selected_cell(&self) -> Rc<Cell<AnchorChoice>> {
        Rc::clone(&self.selected)
    }

    /// The tooltip of `cell`, if the caller gave one.
    pub fn cell_tooltip(&self, cell: AnchorChoice) -> Option<&str> {
        self.tooltips[cell.slot()].as_deref()
    }

    /// The name automation finds `cell` by: its name, else its tooltip.
    pub fn cell_name(&self, cell: AnchorChoice) -> Option<&str> {
        self.names[cell.slot()]
            .as_deref()
            .or_else(|| self.cell_tooltip(cell))
    }

    /// Side of one cell's square.
    fn cell_side(&self) -> f64 {
        ((self.side - 2.0 * PAD - 2.0 * GAP) / 3.0).max(1.0)
    }

    /// The drawn square of `cell`, widget-local, Y-up.
    pub fn cell_rect(&self, cell: AnchorChoice) -> Rect {
        let s = self.cell_side();
        let x = PAD + cell.h.index() as f64 * (s + GAP);
        let y = PAD + cell.v.index() as f64 * (s + GAP);
        Rect::new(x, y, s, s)
    }

    /// The cell whose third of the widget holds `pos`, if `pos` is inside.
    fn cell_at(&self, pos: Point) -> Option<AnchorChoice> {
        let side = self.side;
        if pos.x < 0.0 || pos.y < 0.0 || pos.x >= side || pos.y >= side {
            return None;
        }
        // `pos` is inside, so each third index is 0, 1 or 2.
        let third = |c: f64| ((c * 3.0 / side).floor() as usize).min(2);
        Some(AnchorChoice::new(
            AnchorSide::from_index(third(pos.x)),
            AnchorSide::from_index(third(pos.y)),
        ))
    }

    /// Pick `choice` as a user action: writes the cell and fires `on_change`
    /// when the value actually changed.
    fn choose(&mut self, choice: AnchorChoice) {
        let was = self.selected.get();
        self.selected.set(choice);
        if was != choice {
            if let Some(cb) = self.on_change.as_mut() {
                cb(choice);
            }
        }
        crate::animation::request_draw();
    }

    fn handle_key(&mut self, key: &Key) -> EventResult {
        let cur = self.selected.get();
        let next = match key {
            Key::ArrowLeft => AnchorChoice::new(cur.h.step(-1), cur.v),
            Key::ArrowRight => AnchorChoice::new(cur.h.step(1), cur.v),
            Key::ArrowUp => AnchorChoice::new(cur.h, cur.v.step(1)),
            Key::ArrowDown => AnchorChoice::new(cur.h, cur.v.step(-1)),
            _ => return EventResult::Ignored,
        };
        if next != cur {
            self.choose(next);
        }
        EventResult::Consumed
    }

    /// Fill and outline colours of one cell for the current state.
    fn cell_colors(&self, v: &Visuals, cell: AnchorChoice, enabled: bool) -> (Color, Color) {
        let selected = cell == self.selected.get();
        if !enabled {
            let fill = if selected { v.text_dim } else { v.track_bg };
            return (fill, v.widget_stroke.with_alpha(0.45));
        }
        if selected {
            let fill = if self.pressed == Some(cell) {
                v.accent_pressed
            } else if self.hovered == Some(cell) {
                v.accent_hovered
            } else {
                v.accent
            };
            (fill, fill)
        } else if self.pressed == Some(cell) {
            (v.accent_pressed, v.widget_stroke_active)
        } else if self.hovered == Some(cell) {
            (v.widget_bg_hovered, v.widget_stroke_active)
        } else {
            (v.widget_bg, v.widget_stroke)
        }
    }
}

impl Widget for AnchorPicker {
    crate::widgets::widget_as_any!();
    fn type_name(&self) -> &'static str {
        "AnchorPicker"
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
    fn is_enabled(&self) -> bool {
        self.enabled_fn.as_ref().map(|f| f()).unwrap_or(true)
    }
    fn try_set_enabled(&mut self, enabled: bool) -> bool {
        self.enabled_fn = Some(Rc::new(move || enabled));
        true
    }
    fn is_focusable(&self) -> bool {
        self.is_enabled()
    }
    fn margin(&self) -> Insets {
        self.base.margin
    }
    fn widget_base(&self) -> Option<&WidgetBase> {
        Some(&self.base)
    }
    fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
        Some(&mut self.base)
    }
    fn h_anchor(&self) -> HAnchor {
        self.base.h_anchor
    }
    fn v_anchor(&self) -> VAnchor {
        self.base.v_anchor
    }

    /// The hovered cell's tooltip, else the picker's own.
    fn tooltip_text(&self) -> Option<&str> {
        self.hovered
            .and_then(|cell| self.cell_tooltip(cell))
            .or(self.base.tooltip.as_deref())
    }

    /// The hovered cell while it has a tooltip, so moving to another cell
    /// re-arms the tip.
    fn tooltip_key(&self) -> Option<u64> {
        self.hovered
            .filter(|cell| self.cell_tooltip(*cell).is_some())
            .map(|cell| cell.slot() as u64)
    }

    fn find_named_targets(&self, name: &str, out: &mut Vec<NamedTarget>) {
        let enabled = self.is_enabled();
        for cell in AnchorChoice::ALL {
            if self.cell_name(cell) == Some(name) {
                out.push(
                    NamedTarget::new(self.cell_rect(cell))
                        .with_enabled(enabled)
                        .with_object(Rc::new(cell)),
                );
            }
        }
    }

    fn measure_min_height(&self, _available_w: f64) -> f64 {
        self.side
    }

    fn layout(&mut self, _available: Size) -> Size {
        let size = Size::new(self.side, self.side);
        self.bounds = Rect::new(self.bounds.x, self.bounds.y, size.width, size.height);
        size
    }

    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        let v = ctx.visuals();
        let enabled = self.is_enabled();
        if enabled && self.focused {
            // Inside the bounds, in the padding, as Button draws its ring.
            ctx.set_stroke_color(v.accent_focus);
            ctx.set_line_width(1.0);
            ctx.begin_path();
            let s = self.side;
            ctx.rounded_rect(
                0.5,
                0.5,
                (s - 1.0).max(0.0),
                (s - 1.0).max(0.0),
                CELL_RADIUS + 1.0,
            );
            ctx.stroke();
        }
        for cell in AnchorChoice::ALL {
            let r = self.cell_rect(cell);
            let (fill, stroke) = self.cell_colors(&v, cell, enabled);
            ctx.set_fill_color(fill);
            ctx.begin_path();
            ctx.rounded_rect(r.x, r.y, r.width, r.height, CELL_RADIUS);
            ctx.fill();
            ctx.set_stroke_color(stroke);
            ctx.set_line_width(1.0);
            ctx.begin_path();
            ctx.rounded_rect(
                r.x + 0.5,
                r.y + 0.5,
                (r.width - 1.0).max(0.0),
                (r.height - 1.0).max(0.0),
                CELL_RADIUS,
            );
            ctx.stroke();
        }
    }

    fn on_event(&mut self, event: &Event) -> EventResult {
        if !self.is_enabled() {
            if self.hovered.is_some() || self.pressed.is_some() {
                self.hovered = None;
                self.pressed = None;
                crate::animation::request_draw();
            }
            return EventResult::Ignored;
        }
        match event {
            Event::MouseMove { pos } => {
                let was = self.hovered;
                self.hovered = self.cell_at(*pos);
                if was != self.hovered {
                    crate::animation::request_draw();
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }
            Event::MouseLeave => {
                if self.hovered.take().is_some() {
                    crate::animation::request_draw();
                }
                EventResult::Ignored
            }
            Event::MouseDown {
                button: MouseButton::Left,
                pos,
                ..
            } => match self.cell_at(*pos) {
                Some(cell) => {
                    self.pressed = Some(cell);
                    crate::animation::request_draw();
                    EventResult::Consumed
                }
                None => EventResult::Ignored,
            },
            Event::MouseUp {
                button: MouseButton::Left,
                pos,
                ..
            } => match self.pressed.take() {
                Some(cell) => {
                    // Like Button: pick only when the release lands on the
                    // pressed cell, so sliding off cancels.
                    if self.cell_at(*pos) == Some(cell) {
                        self.choose(cell);
                    }
                    crate::animation::request_draw();
                    EventResult::Consumed
                }
                None => EventResult::Ignored,
            },
            // The press ended without a release: nothing is chosen.
            Event::MouseCaptureLost => {
                if self.pressed.take().is_some() {
                    crate::animation::request_draw();
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }
            Event::KeyDown { key, .. } => self.handle_key(key),
            Event::FocusGained => {
                if !self.focused {
                    self.focused = true;
                    crate::animation::request_draw();
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }
            Event::FocusLost => {
                let was = self.focused || self.pressed.is_some();
                self.focused = false;
                self.pressed = None;
                if was {
                    crate::animation::request_draw();
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }
            _ => EventResult::Ignored,
        }
    }

    fn properties(&self) -> Vec<(&'static str, String)> {
        let s = self.selected.get();
        vec![
            ("selected", format!("{:?} {:?}", s.h, s.v)),
            ("side", self.side.to_string()),
        ]
    }
}
