//! The undo / redo stacks behind a [`TextAreaHistory`](super::TextAreaHistory)
//! handle (`history.rs`): what one step holds, how an edit made outside the
//! area becomes a step, and how much memory the steps may keep.
//!
//! A step pairs the text, caret and selection before and after one change.
//! Texts are shared `Rc<str>` snapshots: the state one step leaves is the
//! state the next one starts from, so neighbouring steps hold one copy
//! between them, and undo or redo moves the baseline onto the snapshot it
//! restored rather than copying the buffer again. A history of `n` steps
//! over a text of `len` bytes keeps about `(n + 1) * len` bytes.
//!
//! Two limits bound that: at most [`MAX_UNDO_STEPS`] steps, and a byte
//! budget ([`DEFAULT_UNDO_BYTE_BUDGET`] unless set). Past the budget the
//! steps furthest from the text shown go first: redo steps from the far end
//! of the redo stack, then the oldest undo steps, but never below
//! [`MIN_UNDO_STEPS`], so a few edits to a text bigger than the budget can
//! still be undone (a 5 MB file then keeps about 55 MB).
//!
//! Edits in one run (typing a word, a Backspace run; see `undo_group.rs`)
//! share a step: a keystroke that extends the run replaces the newest step's
//! `after` snapshot instead of pushing a step, so typing keeps one snapshot
//! per step, not one per keystroke. While a run is open the newest step's
//! `after` is the baseline; every path that moves the baseline any other way
//! (accept, an outside change, undo, redo, clear) ends the run.
//!
//! The TextArea-facing half (the edit funnels, `undo`, `redo`, baselines)
//! lives in `undo.rs`.

use std::collections::HashSet;
use std::rc::Rc;

use super::undo_group::{EditKind, OpenGroup};
use crate::widgets::text_field_core::TextEditState;

/// The most undo steps a history keeps (agg-sharp's `UndoBuffer` default).
pub const MAX_UNDO_STEPS: usize = 200;

/// The fewest undo steps the byte budget leaves (fewer only when fewer were
/// made).
pub const MIN_UNDO_STEPS: usize = 10;

/// The bytes of text snapshots a history keeps before it drops its oldest
/// steps, unless [`TextAreaHistory::set_byte_budget`](super::TextAreaHistory::set_byte_budget)
/// says otherwise: 200 steps of a 40 KB file; a bigger file keeps
/// [`MIN_UNDO_STEPS`].
pub const DEFAULT_UNDO_BYTE_BUDGET: usize = 8 * 1024 * 1024;

/// The text, caret and selection one undo step restores.
#[derive(Clone)]
struct Snapshot {
    text: Rc<str>,
    cursor: usize,
    anchor: usize,
}

impl Snapshot {
    fn restore_into(&self, st: &mut TextEditState) {
        st.text = self.text.to_string();
        st.cursor = self.cursor.min(st.text.len());
        st.anchor = self.anchor.min(st.text.len());
        st.note_text_change();
    }
}

/// One undo step.
struct Step {
    before: Snapshot,
    after: Snapshot,
}

/// The undo history of one buffer (C#'s `TextEditUndoHistory`).
pub(super) struct TextAreaUndoHistory {
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The state the last step (or undo, redo, reset) left.
    last_recorded: Snapshot,
    /// The content epoch at `last_recorded`; a different live epoch means
    /// someone changed the text through the shared handle since.
    last_epoch: u64,
    byte_budget: usize,
    /// The run the newest step belongs to, while the next edit may extend
    /// it (`undo_group.rs`).
    open_group: Option<OpenGroup>,
}

impl TextAreaUndoHistory {
    pub(super) fn new(st: &TextEditState) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            last_recorded: Snapshot {
                text: Rc::from(st.text.as_str()),
                cursor: st.cursor,
                anchor: st.anchor,
            },
            last_epoch: st.epoch,
            byte_budget: DEFAULT_UNDO_BYTE_BUDGET,
            open_group: None,
        }
    }

    /// `st` as a snapshot, sharing the baseline's text when it is the same.
    fn snapshot(&self, st: &TextEditState) -> Snapshot {
        let text = if *self.last_recorded.text == *st.text {
            Rc::clone(&self.last_recorded.text)
        } else {
            Rc::from(st.text.as_str())
        };
        Snapshot {
            text,
            cursor: st.cursor,
            anchor: st.anchor,
        }
    }

    /// Whether the buffer holds text changed outside the area that is not a
    /// step yet.
    fn outside_change_pending(&self, st: &TextEditState) -> bool {
        st.epoch != self.last_epoch && *self.last_recorded.text != *st.text
    }

    /// Make `st` where the next step starts, without a step.
    pub(super) fn accept(&mut self, st: &TextEditState) {
        self.open_group = None;
        self.last_recorded = self.snapshot(st);
        self.last_epoch = st.epoch;
    }

    /// End the open run: the next edit is a new step.
    pub(super) fn break_group(&mut self) {
        self.open_group = None;
    }

    /// End the open run unless the caret and selection in `st` are where the
    /// last step left them: a caret move or selection change the area did
    /// not announce (a program setting the caret) still starts a new step.
    pub(super) fn break_group_if_caret_moved(&mut self, st: &TextEditState) {
        if st.cursor != self.last_recorded.cursor || st.anchor != self.last_recorded.anchor {
            self.open_group = None;
        }
    }

    /// Record the state now as a step from the baseline, or, when the text
    /// is unchanged, only move the baseline's caret and selection. An edit
    /// of `kind` that extends the open run (`undo_group.rs`) becomes part of
    /// the newest step instead: its `after` is replaced, no step is added.
    pub(super) fn record(&mut self, st: &TextEditState, kind: EditKind) {
        let now = self.snapshot(st);
        let mut merged = false;
        if !Rc::ptr_eq(&now.text, &self.last_recorded.text) {
            let at = crate::clock::now();
            let extended = self.open_group.and_then(|g| g.extend(kind, at));
            match (extended, self.undo.last_mut()) {
                (Some(group), Some(step)) if self.redo.is_empty() => {
                    step.after = now.clone();
                    self.open_group = Some(group);
                    merged = true;
                }
                _ => {
                    let before = self.last_recorded.clone();
                    self.push(Step {
                        before,
                        after: now.clone(),
                    });
                    self.open_group = OpenGroup::start(kind, at);
                }
            }
        }
        self.last_recorded = now;
        self.last_epoch = st.epoch;
        if merged {
            // The step's text grew or shrank in place: re-check the budget
            // (a new step was checked as it was pushed).
            self.enforce_limits();
        }
    }

    /// Bring the history up to the buffer before an edit, undo or redo: text
    /// changed outside the area since the last step (a write-back from
    /// another view, a replace, a reload the app did not clear) becomes a
    /// step of its own, so undo takes it back as one and redo cannot
    /// overwrite it.
    pub(super) fn catch_up(&mut self, st: &TextEditState) {
        if st.epoch == self.last_epoch {
            return;
        }
        if self.outside_change_pending(st) {
            self.open_group = None;
            self.record(st, EditKind::Other);
        } else {
            self.accept(st);
        }
    }

    /// Take back the last step into `st`; `false` when there is none.
    pub(super) fn undo(&mut self, st: &mut TextEditState) -> bool {
        let Some(step) = self.undo.pop() else {
            return false;
        };
        self.open_group = None;
        step.before.restore_into(st);
        self.last_recorded = step.before.clone();
        self.last_epoch = st.epoch;
        self.redo.push(step);
        true
    }

    /// Reapply the last undone step into `st`; `false` when there is none.
    pub(super) fn redo(&mut self, st: &mut TextEditState) -> bool {
        let Some(step) = self.redo.pop() else {
            return false;
        };
        self.open_group = None;
        step.after.restore_into(st);
        self.last_recorded = step.after.clone();
        self.last_epoch = st.epoch;
        self.undo.push(step);
        true
    }

    /// Forget every step; `st` becomes where undo stops.
    pub(super) fn clear(&mut self, st: &TextEditState) {
        self.undo.clear();
        self.redo.clear();
        self.accept(st);
    }

    /// Whether undo has a step to take back, counting an outside change
    /// that becomes one at the next undo.
    pub(super) fn can_undo(&self, st: &TextEditState) -> bool {
        !self.undo.is_empty() || self.outside_change_pending(st)
    }

    /// Whether redo has a step to reapply (an outside change since the last
    /// undo forgets the undone steps at the next edit, undo or redo).
    pub(super) fn can_redo(&self, st: &TextEditState) -> bool {
        !self.redo.is_empty() && !self.outside_change_pending(st)
    }

    pub(super) fn step_count(&self) -> usize {
        self.undo.len()
    }

    pub(super) fn redo_step_count(&self) -> usize {
        self.redo.len()
    }

    /// Whether `text` differs from where the next step starts: a change not
    /// yet a step (judged on the committed text while a composition shows).
    pub(super) fn differs_from_baseline(&self, text: &str) -> bool {
        *self.last_recorded.text != *text
    }

    pub(super) fn set_byte_budget(&mut self, bytes: usize) {
        self.byte_budget = bytes;
        self.enforce_limits();
    }

    /// Bytes of text the snapshots hold, each shared snapshot counted once.
    pub(super) fn memory_bytes(&self) -> usize {
        let mut seen = HashSet::new();
        let mut total = 0;
        let snapshots = self
            .undo
            .iter()
            .chain(self.redo.iter())
            .flat_map(|s| [&s.before, &s.after])
            .chain(std::iter::once(&self.last_recorded));
        for snap in snapshots {
            if seen.insert(Rc::as_ptr(&snap.text) as *const u8 as usize) {
                total += snap.text.len();
            }
        }
        total
    }

    fn push(&mut self, step: Step) {
        self.redo.clear();
        self.undo.push(step);
        self.enforce_limits();
    }

    /// Drop the oldest steps past [`MAX_UNDO_STEPS`], then, past the byte
    /// budget, the furthest redo steps and the oldest undo steps down to
    /// [`MIN_UNDO_STEPS`].
    fn enforce_limits(&mut self) {
        if self.undo.len() > MAX_UNDO_STEPS {
            let excess = self.undo.len() - MAX_UNDO_STEPS;
            self.undo.drain(..excess);
        }
        while !self.redo.is_empty() && self.memory_bytes() > self.byte_budget {
            self.redo.remove(0);
        }
        while self.undo.len() > MIN_UNDO_STEPS && self.memory_bytes() > self.byte_budget {
            self.undo.remove(0);
        }
    }
}
