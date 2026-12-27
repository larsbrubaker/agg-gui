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
//!
//! A page without a `WidgetBase` is known by its address and what is in it
//! (`widget/app/widget_id.rs`). An app may fill it anew just before it goes or
//! comes, so the attic notes each page the view moves as it was then: what stood
//! at the page's place, at its address, is what the view moved.

use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult};
use crate::geometry::{Rect, Size};
use crate::widget::{Anchored, Widget};

pub(super) struct Attic {
    bounds: Rect,
    /// The pages not on show, in the order of their tabs (see [`slot`]).
    children: Vec<Box<dyn Widget>>,
    /// The view's pages as they were when it last moved them (see
    /// [`note_move`]).
    moved: Vec<Anchored>,
}

impl Attic {
    pub(super) fn new() -> Self {
        Self {
            bounds: Rect::default(),
            children: Vec::new(),
            moved: Vec::new(),
        }
    }
}

/// Whether `widget` is a view's attic: nothing an app has is.
pub(crate) fn is_attic(widget: &dyn Widget) -> bool {
    widget.as_any().is_some_and(|any| any.is::<Attic>())
}

/// Notes, among a view's `children`, the page it has just put on show and the
/// one it put away at `slot`. The notes of pages the view no longer has go.
pub(super) fn note_move(children: &mut [Box<dyn Widget>], slot: usize) {
    let Some(at) = position(children) else {
        return;
    };
    let shown = Anchored::of(children[0].as_ref());
    let attic = children[at].as_any_mut();
    let Some(attic) = attic.and_then(|any| any.downcast_mut::<Attic>()) else {
        return;
    };
    let left = attic.children.get(slot).map(|page| page.as_ref());
    let now: Vec<Anchored> = left.map(Anchored::of).into_iter().chain([shown]).collect();
    let pages = &attic.children;
    attic.moved.retain(|then| {
        !now.contains(then) && pages.iter().any(|page| then.stands_as(page.as_ref()))
    });
    attic.moved.extend(now);
}

/// Whether the view of `attic` moved `page` from or to it when it stood where
/// `anchored` was, and it is still the page that was moved.
pub(crate) fn was_moved_by_view(
    attic: &dyn Widget,
    anchored: &Anchored,
    page: &dyn Widget,
) -> bool {
    let attic = attic.as_any().and_then(|any| any.downcast_ref::<Attic>());
    attic.is_some_and(|attic| {
        let mut moved = attic.moved.iter();
        moved.any(|then| then == anchored && then.moved_as(page, &[]))
    })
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
