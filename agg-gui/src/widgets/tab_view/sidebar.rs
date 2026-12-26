//! The place of a [`TabView`](super::TabView)'s sidebar among its children:
//! the app's widget, visible while the shared cell says so.
//!
//! Hidden, the sidebar stays in the tree, so that what is in it still hears
//! how things ended: the focus it had, the pointer over it, a press it
//! captured. Not being visible is what keeps all the rest away from it: the
//! Tab key, a screen reader, keys nobody took, and its wish to be drawn.
//! [`Conditional`](crate::widgets::Conditional) does the same for any widget,
//! but at the size the widget likes; a sidebar fills what the view gives it.

use std::any::Any;
use std::cell::Cell;
use std::rc::Rc;

use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult};
use crate::geometry::{Rect, Size};
use crate::widget::Widget;

pub(super) struct Sidebar {
    bounds: Rect,
    /// The app's widget.
    children: Vec<Box<dyn Widget>>,
    show: Rc<Cell<bool>>,
    /// How large the view is now, which the view keeps up to date.
    view: Rc<Cell<Size>>,
}

impl Sidebar {
    pub(super) fn new(widget: Box<dyn Widget>, show: Rc<Cell<bool>>, view: Rc<Cell<Size>>) -> Self {
        Self {
            bounds: Rect::default(),
            children: vec![widget],
            show,
            view,
        }
    }
}

impl Widget for Sidebar {
    fn type_name(&self) -> &'static str {
        "TabViewSidebar"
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
    /// The app's widget, for an app that takes its sidebar from the view's
    /// `children()`.
    fn as_any(&self) -> Option<&dyn Any> {
        self.children.first()?.as_any()
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        self.children.first_mut()?.as_any_mut()
    }
    fn is_visible(&self) -> bool {
        self.show.get()
    }
    /// The inspector's `visible` row: sets the shared cell.
    fn try_set_visible(&mut self, visible: bool) -> bool {
        self.show.set(visible);
        true
    }
    fn layout(&mut self, available: Size) -> Size {
        if let Some(widget) = self.children.first_mut() {
            widget.layout(available);
            widget.set_bounds(Rect::new(0.0, 0.0, available.width, available.height));
        }
        available
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    /// The whole view, which clips the sidebar as it does the page: a focus
    /// ring or a shadow may reach over the divider. (`None` would be the
    /// sidebar's own rectangle.)
    fn clip_children_rect(&self) -> Option<(f64, f64, f64, f64)> {
        let view = self.view.get();
        Some((-self.bounds.x, -self.bounds.y, view.width, view.height))
    }
    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
}
