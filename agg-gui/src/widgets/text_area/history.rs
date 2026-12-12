//! [`TextAreaHistory`]: a shared, cloneable handle that keeps a
//! [`TextArea`]'s undo / redo history and scroll position outside the widget,
//! so an app that rebuilds its editor (a tabbed editor switching documents)
//! gets both back when it builds a new area on the same handle.
//!
//! The handle owns the [`TextEditState`] its steps restore into: an undo step
//! (`undo_stack.rs`) holds the edits made to one buffer, so a history only
//! makes sense with the buffer it was recorded on. [`TextArea::with_history`]
//! therefore binds the area to the handle's state, and
//! [`TextArea::with_edit_state`] keeps the handle only while it is given that
//! same state, in either builder order; any other state gets a fresh history
//! of the area's own, as every area without a handle has. Text given with
//! [`TextArea::with_text`] goes into the handle's buffer, before or after.
//!
//! The history lives beside the edit state rather than inside it because
//! `TextEditState` is `Clone`, and cloning it must stay cheap (the steps and
//! the history's copy of the text would be copied with it).
//!
//! Scrolling: the area records where it is scrolled to as a place in the
//! text, not in pixels: the source byte where its first visible row starts,
//! the fraction of that row scrolled past, and the sideways offset of
//! unwrapped text. A rebuilt area at another font size or width therefore
//! shows the same text on top. It writes that whenever its offset moves, and
//! an area built with a handle puts it back once, at its first layout given a
//! non-empty size (the wrapped rows it needs exist only after layout),
//! clamped to the text then: vertically to the last row, sideways to the
//! widest line. The vertical offset lands on a whole pixel, as every layout
//! leaves it (`scroll.rs`), so the restored place is within half a pixel of
//! the recorded one.
//!
//! The handle also answers how many lines the buffer has and where the caret
//! is in line and column, from the line index of the area on it
//! (`line_query.rs`).

use std::cell::{Ref, RefCell, RefMut};
use std::rc::{Rc, Weak};

use super::line_index::LineIndex;
use super::line_query::LineQueries;
use super::undo_stack::TextAreaUndoHistory;
use super::TextArea;
use crate::geometry::Size;
use crate::text::with_pen_shaper;
use crate::widgets::text_field_core::TextEditState;

/// Where an area on the handle was scrolled to (see the module header).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct ScrollPlace {
    /// Source byte where the first visible row starts.
    top_byte: usize,
    /// How much of that row is scrolled past, `0.0..1.0`.
    row_fraction: f64,
    /// Sideways offset of unwrapped text, in pixels.
    h_offset: f64,
}

/// What a [`TextAreaHistory`] handle shares.
pub(super) struct HistoryInner {
    /// The buffer every step restores into.
    pub(super) edit: Rc<RefCell<TextEditState>>,
    pub(super) undo: TextAreaUndoHistory,
    scroll: ScrollPlace,
    /// The line and caret queries (`line_query.rs`).
    pub(super) lines: LineQueries,
}

impl Drop for HistoryInner {
    /// The layout parked for this history (`layout_park.rs`) goes with it.
    fn drop(&mut self) {
        super::layout_park::forget_dropped_histories();
    }
}

/// A shared handle on one buffer's undo / redo history and scroll position
/// (see the module header). Clones share the same history.
///
/// Whoever writes the buffer from outside the area must announce it with
/// [`TextEditState::note_text_change`]: the history (like the area's wrap
/// cache) notices a write only by the epoch it bumps, so a write that skips
/// it is not seen and not undoable on its own. Such a write becomes a step
/// when the area next edits, undoes or redoes, so several writes before then
/// are one step; call [`record_outside_change`](Self::record_outside_change)
/// after each write that should be a step of its own.
///
/// Build one area at a time on a handle. Two areas shown at once on the same
/// handle share the undo steps correctly, but each writes its own scroll
/// position into the handle as it moves, so the next rebuild returns to
/// whichever moved last.
#[derive(Clone)]
pub struct TextAreaHistory(Rc<RefCell<HistoryInner>>);

impl TextAreaHistory {
    /// A history for `edit`, starting at its current text (where undo stops)
    /// and scrolled to the top, with the default byte budget
    /// ([`DEFAULT_UNDO_BYTE_BUDGET`](super::DEFAULT_UNDO_BYTE_BUDGET)).
    pub fn new(edit: Rc<RefCell<TextEditState>>) -> Self {
        let undo = TextAreaUndoHistory::new(&edit.borrow());
        Self(Rc::new(RefCell::new(HistoryInner {
            edit,
            undo,
            scroll: ScrollPlace::default(),
            lines: LineQueries::default(),
        })))
    }

    /// [`set_byte_budget`](Self::set_byte_budget) as a builder.
    pub fn with_byte_budget(self, bytes: usize) -> Self {
        self.set_byte_budget(bytes);
        self
    }

    /// Keep at most `bytes` of edited text in the steps, dropping the
    /// furthest redo steps and then the oldest undo steps past it, never
    /// below [`MIN_UNDO_STEPS`](super::MIN_UNDO_STEPS).
    pub fn set_byte_budget(&self, bytes: usize) {
        self.0.borrow_mut().undo.set_byte_budget(bytes);
    }

    /// Bytes of edited text (removed and inserted) the steps hold now. The
    /// one copy of the text the history compares outside changes against is
    /// not counted.
    pub fn memory_bytes(&self) -> usize {
        self.0.borrow().undo.memory_bytes()
    }

    /// How many steps undo can take back (not counting an outside change
    /// that becomes one at the next undo).
    pub fn step_count(&self) -> usize {
        self.0.borrow().undo.step_count()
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

    /// Whether there is a step to undo, an outside change included (ignores
    /// read-only and an input-method composition shown in the buffer; see
    /// [`TextArea::can_undo`]).
    pub fn can_undo(&self) -> bool {
        let inner = self.0.borrow();
        let st = inner.edit.borrow();
        inner.undo.can_undo(&st)
    }

    /// Whether there is an undone step to redo.
    pub fn can_redo(&self) -> bool {
        let inner = self.0.borrow();
        let st = inner.edit.borrow();
        inner.undo.can_redo(&st)
    }

    /// How many undone steps redo can reapply.
    pub fn redo_step_count(&self) -> usize {
        self.0.borrow().undo.redo_step_count()
    }

    /// A number naming the buffer's text at its place in the history: undo
    /// and redo bring back the revision the text had there, and every other
    /// change of the text (an edit, typing that grows the newest step, an
    /// outside change once recorded, text set without a step, a
    /// [`clear`](Self::clear)) makes a new one, never handed out before by
    /// any history. Caret and selection moves keep it. `None` while the
    /// buffer holds a change the history has not caught up with: a write
    /// from outside the area not yet recorded (see
    /// [`record_outside_change`](Self::record_outside_change)), or an input
    /// method's composition.
    ///
    /// For an app's "unsaved changes" mark: keep the revision of the text
    /// saved, and the text is that text whenever the revision is that one
    /// again, as after undoing back to the save, without comparing the
    /// texts. A different revision does not prove the text differs: a letter
    /// typed and deleted again is a new revision of the same text.
    pub fn revision(&self) -> Option<u64> {
        let inner = self.0.borrow();
        let st = inner.edit.borrow();
        inner.undo.revision(&st)
    }

    /// Make a change written into the buffer from outside the area since the
    /// last step an undo step now, rather than at the area's next edit, undo
    /// or redo; nothing happens when there is none. For an app command that
    /// writes the buffer (a Replace), so each run is undone on its own.
    ///
    /// The handle cannot see an input-method composition: an area shows one
    /// in the buffer itself, so a call while an area on this handle is
    /// composing records the preedit text as part of the step. Call it from
    /// app commands that run while the keyboard is outside the editor (a find
    /// bar's Replace), or after the composition has ended; an area's own
    /// edits, undo and redo cancel a composition before they record.
    pub fn record_outside_change(&self) {
        let mut inner = self.0.borrow_mut();
        let edit = Rc::clone(&inner.edit);
        let st = edit.borrow();
        inner.undo.catch_up(&st);
    }

    /// Answer the line queries from `index`, the line index of an area
    /// editing `edit` (`line_query.rs`), when `edit` is this history's
    /// buffer. Skipped while the handle is borrowed elsewhere: the queries
    /// then count newlines until the next re-wrap, which is slower but as
    /// right.
    pub(super) fn follow_line_index(
        &self,
        edit: &Rc<RefCell<TextEditState>>,
        index: Weak<RefCell<LineIndex>>,
    ) {
        if let Ok(inner) = self.0.try_borrow() {
            if Rc::ptr_eq(&inner.edit, edit) {
                inner.lines.follow(index);
            }
        }
    }

    /// Whether this history belongs to `edit`.
    pub(super) fn is_for(&self, edit: &Rc<RefCell<TextEditState>>) -> bool {
        Rc::ptr_eq(&self.0.borrow().edit, edit)
    }

    /// A reference to this history that does not keep it alive, for the
    /// parked layouts (`layout_park.rs`), which must not outlive it.
    pub(super) fn downgrade(&self) -> Weak<RefCell<HistoryInner>> {
        Rc::downgrade(&self.0)
    }

    /// Whether `other` refers to this history.
    pub(super) fn is(&self, other: &Weak<RefCell<HistoryInner>>) -> bool {
        std::ptr::eq(Rc::as_ptr(&self.0), other.as_ptr())
    }

    pub(super) fn inner_mut(&self) -> RefMut<'_, HistoryInner> {
        self.0.borrow_mut()
    }

    pub(super) fn inner(&self) -> Ref<'_, HistoryInner> {
        self.0.borrow()
    }

    /// [`inner`](Self::inner), or `None` while it is borrowed for writing.
    pub(super) fn try_inner(&self) -> Option<Ref<'_, HistoryInner>> {
        self.0.try_borrow().ok()
    }

    /// [`inner_mut`](Self::inner_mut), or `None` while it is borrowed.
    pub(super) fn try_inner_mut(&self) -> Option<RefMut<'_, HistoryInner>> {
        self.0.try_borrow_mut().ok()
    }
}

impl TextArea {
    /// Keep the undo history and scroll position in `history` (see
    /// `history.rs`): the area edits `history`'s buffer, continues its undo
    /// stack, and returns to its scroll position at the first layout. Build
    /// each new area for the same buffer with a clone of the same handle.
    /// Text given with [`with_text`](Self::with_text) before this goes into
    /// that buffer as where undo stops.
    pub fn with_history(mut self, history: TextAreaHistory) -> Self {
        let built_text = self
            .text_from_builder
            .then(|| self.edit.borrow().text.clone());
        self.edit = history.edit_state();
        self.history = history;
        self.restore_scroll = true;
        self.cached_wrap_width = -1.0;
        if let Some(text) = built_text {
            self = self.with_text(text);
        }
        self
    }

    /// A clone of the area's history handle (its own, when built without
    /// one).
    pub fn history(&self) -> TextAreaHistory {
        self.history.clone()
    }

    /// Record where the area is scrolled to in the history handle, unless a
    /// restore is still waiting for the first layout (whose clamp would
    /// otherwise overwrite the saved place with the top), or there are no
    /// wrapped rows to name a place by.
    pub(super) fn save_scroll(&self) {
        let n = self.row_count();
        if self.restore_scroll || n == 0 || self.cached_line_h <= 0.0 {
            return;
        }
        let rows = (self.vbar.offset / self.cached_line_h).max(0.0);
        let row = (rows.floor() as usize).min(n - 1);
        let Some(top_byte) = self.rows().get(row).map(|r| r.start) else {
            return;
        };
        self.history.inner_mut().scroll = ScrollPlace {
            top_byte,
            row_fraction: (rows - row as f64).clamp(0.0, 1.0),
            h_offset: self.h_offset,
        };
    }

    /// At the first layout given a non-empty `available` size, scroll back to
    /// the place the handle's last area recorded, clamped to the text now
    /// wrapped (see the module header) and settled on a whole pixel as every
    /// layout leaves the offset ([`Self::settled_offset`]): this runs after
    /// that layout's own settle, so an offset left between pixels would move
    /// on the next frame.
    pub(super) fn restore_scroll_if_pending(&mut self, available: Size) {
        if !self.restore_scroll || available.width <= 0.0 || available.height <= 0.0 {
            return;
        }
        self.restore_scroll = false;
        if self.row_count() == 0 || self.cached_line_h <= 0.0 {
            return;
        }
        let place = self.history.inner().scroll;
        let row = self
            .rows()
            .first_starting_after(place.top_byte)
            .saturating_sub(1);
        let offset = (row as f64 + place.row_fraction) * self.cached_line_h;
        self.vbar.offset = self.settled_offset(offset);
        if !self.word_wrap {
            self.h_offset = self.clamp_restored_h_offset(place.h_offset);
        }
        self.publish_scroll_offset();
    }
}

impl TextArea {
    /// `h_offset` clamped to the most the widest row allows. Rows are
    /// measured only until one is wide enough to show the offset whole, and
    /// not at all for no offset: measuring every row of a large file shapes
    /// all of it. Long rows go first, their widths kept with them
    /// (`long_row.rs`); a short row is measured only when it may be wider
    /// than the widest so far ([`PenShaper::surely_fits`](crate::text::PenShaper::surely_fits)),
    /// and then without filling the shape cache.
    fn clamp_restored_h_offset(&self, h_offset: f64) -> f64 {
        if h_offset <= 0.0 {
            return 0.0;
        }
        let needed = h_offset + self.inner_width();
        let mut widest: f64 = 0.0;
        let rows = self.rows();
        for line in rows.iter_from(0).filter(super::long_row::is_long) {
            widest = widest.max(self.row_width(&line));
            if widest >= needed {
                return h_offset;
            }
        }
        let wide_enough = with_pen_shaper(&self.font, self.font_size, |shaper| {
            for line in rows.iter_from(0).filter(|l| !super::long_row::is_long(l)) {
                if shaper.surely_fits(line.text, widest) {
                    continue;
                }
                widest = widest.max(shaper.advance(line.text));
                if widest >= needed {
                    return true;
                }
            }
            false
        });
        if wide_enough {
            return h_offset;
        }
        h_offset.clamp(0.0, (widest - self.inner_width()).max(0.0))
    }
}
