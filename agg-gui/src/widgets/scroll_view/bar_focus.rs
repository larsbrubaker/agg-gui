//! Keyboard focus across a press on a [`ScrollView`]'s own bars.
//!
//! The `App` clears focus on a press that lands on a widget that takes none
//! (`widget/app/pointer.rs`), and a scroll view takes none. For a widget
//! whose focused content is scrolled with the bars (a
//! [`Table`](crate::widgets::Table) with a keyboard) that would silence the
//! keys, so it can ask for its focus to be left alone there. A press on the
//! view's empty space clears focus all the same.

use std::cell::Cell;
use std::rc::Rc;

use super::ScrollView;

#[derive(Default)]
pub(super) struct BarFocus {
    /// Whether the content has focus; unset for a view that never asked.
    content_focused: Option<Rc<Cell<bool>>>,
    /// Whether the last hit test of this view was on one of its bars. The
    /// `App` asks whether focus stays without saying where the press was,
    /// right after the hit test that found this view under it.
    on_bar: Cell<bool>,
}

impl BarFocus {
    /// Note where a hit test landed, and pass the answer on.
    pub(super) fn note_hit(&self, on_bar: bool) -> bool {
        self.on_bar.set(on_bar);
        on_bar
    }

    /// Whether a press where the last hit test was leaves focus as it is.
    pub(super) fn keeps_focus(&self) -> bool {
        self.on_bar.get() && self.content_focused.as_ref().is_some_and(|c| c.get())
    }
}

impl ScrollView {
    /// Leave focus alone on a press on the bars while `content_focused` says
    /// it is in this view's content.
    pub(crate) fn with_bars_keeping_focus(mut self, content_focused: Rc<Cell<bool>>) -> Self {
        self.bar_focus.content_focused = Some(content_focused);
        self
    }
}
