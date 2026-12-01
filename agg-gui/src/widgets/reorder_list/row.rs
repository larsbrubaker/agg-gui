//! `ReorderRow` — the wrapper [`ReorderList`](super::ReorderList) puts around
//! each caller row.
//!
//! The list's direct children are these wrappers, so the list can say things
//! about a row the row itself does not know: where it is shown while rows
//! slide (`shown_top`, animated by the list's layout), and whether it is the
//! lifted row, which paints above its siblings
//! ([`Widget::draw_on_top_of_siblings`]) on a soft shadow and a filled card so
//! the rows it passes over do not show through it. The wrapper moves with its
//! row when the list reorders, carrying its shown position along, so a drop
//! or a keyboard move slides from where the row was seen.
//!
//! Events pass straight through: the wrapper hits where its row's bounds
//! are and handles nothing itself.

use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult};
use crate::geometry::{Rect, Size};
use crate::widget::Widget;

/// Corner radius of the lifted row's card.
const LIFT_RADIUS: f64 = 6.0;
/// How far the lifted row's shadow spreads past the card.
const SHADOW_SPREAD: f64 = 6.0;
/// How far below the card the shadow sits, so the row reads as raised.
const SHADOW_DROP: f64 = 3.0;
/// Rings the soft shadow is drawn with.
const SHADOW_RINGS: usize = 5;

pub(super) struct ReorderRow {
    bounds: Rect,
    /// Always exactly one: the caller's row.
    children: Vec<Box<dyn Widget>>,
    /// The row's shown top, measured down from the list's top; `None` until
    /// the first layout places it.
    pub(super) shown_top: Option<f64>,
    /// Painted lifted: while dragged, and while it settles into its slot.
    pub(super) raised: bool,
    /// The lifted card's fill; `None` uses the theme's window fill.
    pub(super) lift_fill: Option<Color>,
}

impl ReorderRow {
    pub(super) fn new(row: Box<dyn Widget>) -> Self {
        Self {
            bounds: Rect::default(),
            children: vec![row],
            shown_top: None,
            raised: false,
            lift_fill: None,
        }
    }

    /// The caller's row.
    pub(super) fn row(&self) -> &dyn Widget {
        self.children[0].as_ref()
    }

    /// The caller's row, mutably.
    pub(super) fn row_mut(&mut self) -> &mut dyn Widget {
        self.children[0].as_mut()
    }
}

impl Widget for ReorderRow {
    crate::widgets::widget_as_any!();

    fn type_name(&self) -> &'static str {
        "ReorderRow"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }

    /// The row at the offered width and its own height.
    fn layout(&mut self, available: Size) -> Size {
        let width = available.width;
        let row = &mut self.children[0];
        let size = row.layout(Size::new(width, available.height));
        let height = size.height.max(0.0);
        row.set_bounds(Rect::new(0.0, 0.0, width, height));
        Size::new(width, height)
    }

    fn draw_on_top_of_siblings(&self) -> bool {
        self.raised
    }

    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        if !self.raised {
            return;
        }
        let visuals = ctx.visuals();
        let (w, h) = (self.bounds.width, self.bounds.height);
        let shadow = visuals.window_shadow;
        let ring_alpha = shadow.a / SHADOW_RINGS as f32;
        ctx.set_fill_color(Color::rgba(shadow.r, shadow.g, shadow.b, ring_alpha));
        for ring in (1..=SHADOW_RINGS).rev() {
            let grow = SHADOW_SPREAD * ring as f64 / SHADOW_RINGS as f64;
            ctx.begin_path();
            ctx.rounded_rect(
                -grow,
                -SHADOW_DROP - grow,
                w + grow * 2.0,
                h + grow * 2.0,
                LIFT_RADIUS + grow,
            );
            ctx.fill();
        }
        ctx.set_fill_color(self.lift_fill.unwrap_or(visuals.window_fill));
        ctx.begin_path();
        ctx.rounded_rect(0.0, 0.0, w, h, LIFT_RADIUS);
        ctx.fill();
    }

    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
}
