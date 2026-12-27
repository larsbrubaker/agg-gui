//! Where a [`TabView`](super::TabView) keeps the pages that are not on show:
//! an invisible widget at the end of its children.
//!
//! In the tree, a page that goes still hears how things ended: the
//! [`App`](crate::widget::App) follows the focus, the hover and a press to
//! where the widget went (`widget/app/path_anchor.rs`) and takes them from it
//! as from any widget out of sight. Not being visible keeps all the rest away
//! from it, as from a hidden sidebar (`tab_view/sidebar.rs`): paint, the Tab
//! key, a screen reader, keys nobody took, and its wish to be drawn. Only what
//! is said to every widget, such as `WindowDeactivated`, reaches it. The view
//! lays out the page on show alone; one in here keeps the bounds it had.

use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult};
use crate::geometry::{Rect, Size};
use crate::widget::Widget;

pub(super) struct Attic {
    bounds: Rect,
    /// The pages not on show, in the order of their tabs (see [`slot`]).
    children: Vec<Box<dyn Widget>>,
}

impl Attic {
    pub(super) fn new() -> Self {
        Self {
            bounds: Rect::default(),
            children: Vec::new(),
        }
    }
}

/// Whether `widget` is a view's attic: nothing an app has is.
pub(crate) fn is_attic(widget: &dyn Widget) -> bool {
    widget.as_any().is_some_and(|any| any.is::<Attic>())
}

/// The attic's place among a view's `children`; `None` while the view has had
/// no second page.
pub(super) fn position(children: &[Box<dyn Widget>]) -> Option<usize> {
    children.iter().rposition(|c| is_attic(c.as_ref()))
}

/// Where the page of tab `page` is in the attic while `on_show` is on show.
pub(super) fn slot(page: usize, on_show: usize) -> usize {
    if page < on_show {
        page
    } else {
        page - 1
    }
}

impl Widget for Attic {
    crate::widgets::widget_as_any!();

    fn type_name(&self) -> &'static str {
        "TabViewAttic"
    }
    /// At the view's origin, as the page on show is.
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
    fn is_visible(&self) -> bool {
        false
    }
    fn layout(&mut self, _available: Size) -> Size {
        Size::ZERO
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
}
