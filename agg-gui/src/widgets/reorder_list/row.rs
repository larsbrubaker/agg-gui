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
//!
//! To a screen reader the wrapper is the list item, which holds what the
//! caller's row reports. A tap on it is the list's, so the wrapper shares the
//! list's callback ([`TapSlot`]) and is told its place whenever rows move.

use std::cell::RefCell;
use std::rc::Rc;

use super::TapCallback;
use crate::access::{AccessAction, AccessActionKind, AccessNode, AccessPosition, AccessRole};
use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult};
use crate::geometry::{Rect, Size};
use crate::layout_props::WidgetBase;
use crate::widget::Widget;

/// Corner radius of the lifted row's card.
const LIFT_RADIUS: f64 = 6.0;
/// How far the lifted row's shadow spreads past the card.
const SHADOW_SPREAD: f64 = 6.0;
/// How far below the card the shadow sits, so the row reads as raised.
const SHADOW_DROP: f64 = 3.0;
/// Rings the soft shadow is drawn with.
const SHADOW_RINGS: usize = 5;

/// The list's `on_tap`, run for a tap by the list and for one a screen reader
/// asks for by the row.
#[derive(Default)]
pub(super) struct TapSlot(RefCell<Option<TapCallback>>);

impl TapSlot {
    pub(super) fn set(&self, cb: TapCallback) {
        *self.0.borrow_mut() = Some(cb);
    }

    pub(super) fn is_set(&self) -> bool {
        self.0.borrow().is_some()
    }

    /// Tell the app row `row` was tapped; `false` when it does not listen.
    pub(super) fn run(&self, row: usize) -> bool {
        // Not borrowed across the call: the callback is the app's code.
        let Some(mut cb) = self.0.take() else {
            return false;
        };
        cb(row);
        self.0.borrow_mut().get_or_insert(cb);
        true
    }
}

pub(super) struct ReorderRow {
    bounds: Rect,
    /// Tells this row from the others when they move.
    base: WidgetBase,
    on_tap: Rc<TapSlot>,
    /// Its place in the list, kept by the list.
    pub(super) place: AccessPosition,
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
    pub(super) fn new(row: Box<dyn Widget>, on_tap: Rc<TapSlot>) -> Self {
        Self {
            bounds: Rect::default(),
            base: WidgetBase::new(),
            on_tap,
            place: AccessPosition::new(0, 1),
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

    fn widget_base(&self) -> Option<&WidgetBase> {
        Some(&self.base)
    }
    fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
        Some(&mut self.base)
    }

    fn access_node(&self) -> Option<AccessNode> {
        let node = AccessNode::new(AccessRole::ListItem).with_position(self.place);
        Some(match self.on_tap.is_set() {
            // What can be clicked needs a name of its own.
            true => node
                .with_name_from_descendants()
                .with_action(AccessActionKind::Click),
            false => node,
        })
    }
    fn perform_access_action(&mut self, action: &AccessAction, _part: Option<u64>) -> bool {
        *action == AccessAction::Click && self.on_tap.run(self.place.index)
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
