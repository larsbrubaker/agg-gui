//! [`TextAreaHistory`]: a shared, cloneable handle that keeps a
//! [`TextArea`]'s undo / redo history and scroll position outside the widget,
//! so an app that rebuilds its editor (a tabbed editor switching documents)
//! gets both back when it builds a new area on the same handle.
//!
//! The handle owns the [`TextEditState`] its steps restore into: an undo step
//! (`undo.rs`) holds whole-text snapshots of one buffer, so a history only
//! makes sense with the buffer it was recorded on. [`TextArea::with_history`]
//! therefore binds the area to the handle's state, and
//! [`TextArea::with_edit_state`] keeps the handle only while it is given that
//! same state, in either builder order; any other state gets a fresh history
//! of the area's own, as every area without a handle has.
//!
//! The history lives beside the edit state rather than inside it because
//! `TextEditState` is `Clone`, and cloning it must stay cheap (the snapshots
//! would be copied with it).
//!
//! Scrolling: the area writes its vertical and sideways offsets into the
//! handle whenever they move, and an area built with a handle puts them back
//! at its first layout with a real size, since `set_scroll_offset` clamps to
//! the wrapped text, which exists only after layout.

use std::cell::{Ref, RefCell, RefMut};
use std::rc::Rc;

use super::undo::TextAreaUndoHistory;
use super::TextArea;
use crate::widgets::text_field_core::TextEditState;

/// What a [`TextAreaHistory`] handle shares.
pub(super) struct HistoryInner {
    /// The buffer every step restores into.
    pub(super) edit: Rc<RefCell<TextEditState>>,
    pub(super) undo: TextAreaUndoHistory,
    /// Vertical offset from the top, and sideways offset of unwrapped text.
    scroll: (f64, f64),
}

/// A shared handle on one buffer's undo / redo history and scroll position
/// (see the module header). Clones share the same history.
#[derive(Clone)]
pub struct TextAreaHistory(Rc<RefCell<HistoryInner>>);

impl TextAreaHistory {
    /// A history for `edit`, starting at its current text (where undo stops)
    /// and scrolled to the top.
    pub fn new(edit: Rc<RefCell<TextEditState>>) -> Self {
        let undo = TextAreaUndoHistory::new(&edit.borrow());
        Self(Rc::new(RefCell::new(HistoryInner {
            edit,
            undo,
            scroll: (0.0, 0.0),
        })))
    }

    /// The buffer this history belongs to.
    pub fn edit_state(&self) -> Rc<RefCell<TextEditState>> {
        Rc::clone(&self.0.borrow().edit)
    }

    /// Forget every step: the buffer's current text becomes where undo stops.
    /// For text replaced from outside that undo must not reach back past,
    /// such as a reload from disk.
    pub fn clear(&self) {
        let mut inner = self.0.borrow_mut();
        let edit = Rc::clone(&inner.edit);
        let st = edit.borrow();
        inner.undo.clear(&st);
    }

    /// Whether there is a step to undo (ignores read-only; see
    /// [`TextArea::can_undo`]).
    pub fn can_undo(&self) -> bool {
        self.0.borrow().undo.can_undo()
    }

    /// Whether there is an undone step to redo.
    pub fn can_redo(&self) -> bool {
        self.0.borrow().undo.can_redo()
    }

    /// The vertical scroll offset last written by an area on this handle.
    pub fn scroll_offset(&self) -> f64 {
        self.0.borrow().scroll.0
    }

    /// Whether this history belongs to `edit`.
    pub(super) fn is_for(&self, edit: &Rc<RefCell<TextEditState>>) -> bool {
        Rc::ptr_eq(&self.0.borrow().edit, edit)
    }

    pub(super) fn inner(&self) -> Ref<'_, HistoryInner> {
        self.0.borrow()
    }

    pub(super) fn inner_mut(&self) -> RefMut<'_, HistoryInner> {
        self.0.borrow_mut()
    }
}

impl TextArea {
    /// Keep the undo history and scroll position in `history` (see
    /// `history.rs`): the area edits `history`'s buffer, continues its undo
    /// stack, and returns to its scroll position at the first layout. Build
    /// each new area for the same buffer with a clone of the same handle.
    pub fn with_history(mut self, history: TextAreaHistory) -> Self {
        self.edit = history.edit_state();
        self.history = history;
        self.restore_scroll = true;
        self.cached_wrap_width = -1.0;
        self
    }

    /// A clone of the area's history handle (its own, when built without
    /// one).
    pub fn history(&self) -> TextAreaHistory {
        self.history.clone()
    }

    /// Record the current offsets in the history handle, unless a restore is
    /// still waiting for the first layout (whose clamp would otherwise
    /// overwrite the saved position with the top).
    pub(super) fn save_scroll(&self) {
        if !self.restore_scroll {
            self.history.inner_mut().scroll = (self.vbar.offset, self.h_offset);
        }
    }

    /// At the first layout with a real size, scroll back to where the
    /// handle's last area was, clamped to the text now wrapped.
    pub(super) fn restore_scroll_if_pending(&mut self) {
        if !self.restore_scroll || self.inner_height() <= 0.0 {
            return;
        }
        self.restore_scroll = false;
        let (v, h) = self.history.inner().scroll;
        if !self.word_wrap {
            self.h_offset = h.max(0.0);
        }
        self.vbar.offset = v.clamp(0.0, self.max_scroll_y());
        self.publish_scroll_offset();
    }
}
