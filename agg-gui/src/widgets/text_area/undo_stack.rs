//! The undo / redo stacks behind a [`TextAreaHistory`](super::TextAreaHistory)
//! handle (`history.rs`): what one step holds, how an edit made outside the
//! area becomes a step, and how much memory the steps may keep.
//!
//! A step holds the edits it made ([`Edit`]: where, the text taken out, the
//! text put in), applied in order to redo and taken back in reverse order to
//! undo, and the caret and selection before and after it. A step therefore
//! costs the bytes it changed, not a copy of the text: typing into a 100 MB
//! file adds a few bytes per keystroke. Several edits made as one (an indent
//! of many lines) are one step; a change made outside the area is found by
//! comparing the text once with the [`Baseline`] (the text, caret and epoch
//! the last step left, `undo_baseline.rs`) by common prefix and suffix, and
//! recorded as the one replacement of the middle, which is the whole text
//! when nothing is shared (a snapshot, in effect, for that step only).
//!
//! Text the program sets without a step (`set_text`) still leaves the steps
//! below it undoable: undo jumps back to where
//! the step below left the text. The history keeps that jump as a `gap`, the
//! edits from where the newest step left the text to the baseline, and a new
//! step keeps the gap it starts from as its `lead`. Undo takes the gap back
//! before the step; redo puts the text where the step below left it, then
//! applies the step's lead and edits. After an undo the baseline is the
//! undone step's `before`, so the gap is then counted from there
//! (`gap_from_redo`).
//!
//! Two limits bound the memory: at most [`MAX_UNDO_STEPS`] steps, and a byte
//! budget ([`DEFAULT_UNDO_BYTE_BUDGET`] unless set) on the text the steps
//! hold. Past the budget the steps furthest from the text shown go first:
//! redo steps from the far end of the redo stack, then the oldest undo
//! steps, but never below [`MIN_UNDO_STEPS`], so a few large changes (a
//! Replace All in a file bigger than the budget) can still be undone. The
//! baseline's copy of the text is not counted: there is one, whatever the
//! steps.
//!
//! Edits in one run (typing a word, a Backspace run; see `undo_group.rs`)
//! share a step: a keystroke that extends the run joins the newest step's
//! edits (growing its last edit when they touch) instead of pushing a step.
//! While a run is open the newest step's `after` is the baseline; every path
//! that moves the baseline any other way (accept, an outside change, undo,
//! redo, clear) ends the run.
//!
//! Every text the history moves to has a revision: a number naming that
//! text at its place in the history. A step keeps the revisions of the text
//! before and after it, so undo and redo bring the revision back with the
//! text; everything else that changes the baseline's text (a new or grown
//! step, text set without a step, a clear) takes a new one. Revisions come
//! from one counter for every history, so two never share one. An app keeps
//! the revision of the text it saved and knows the text is that text again
//! whenever the revision is (see [`TextAreaHistory::revision`](super::TextAreaHistory::revision)).
//!
//! The TextArea-facing half (the edit funnels, `undo`, `redo`, baselines)
//! lives in `undo.rs`.

use std::sync::atomic::{AtomicU64, Ordering};

use super::edit_journal::{EditJournal, Span};
use super::text_edit::Edit;
use super::undo_baseline::Baseline;
use super::undo_group::{EditKind, OpenGroup};
use crate::widgets::text_field_core::TextEditState;

/// The most undo steps a history keeps (agg-sharp's `UndoBuffer` default).
pub const MAX_UNDO_STEPS: usize = 200;

/// The fewest undo steps the byte budget leaves (fewer only when fewer were
/// made).
pub const MIN_UNDO_STEPS: usize = 10;

/// The bytes of edited text the steps keep before the history drops its
/// oldest steps, unless [`TextAreaHistory::set_byte_budget`](super::TextAreaHistory::set_byte_budget)
/// says otherwise. Typing costs a few bytes a step, so the budget binds only
/// for large pastes and replacements; [`MIN_UNDO_STEPS`] of those are kept
/// whatever their size.
pub const DEFAULT_UNDO_BYTE_BUDGET: usize = 8 * 1024 * 1024;

/// The next revision handed out, by every history (see the module header).
static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);

/// A revision no history has handed out before.
fn fresh_revision() -> u64 {
    NEXT_REVISION.fetch_add(1, Ordering::Relaxed)
}

/// A caret and selection anchor, as one step restores them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Caret {
    cursor: usize,
    anchor: usize,
}

impl Caret {
    fn of(st: &TextEditState) -> Self {
        Self {
            cursor: st.cursor,
            anchor: st.anchor,
        }
    }

    fn restore_into(self, st: &mut TextEditState) {
        st.cursor = self.cursor.min(st.text.len());
        st.anchor = self.anchor.min(st.text.len());
    }
}

/// One undo step.
struct Step {
    /// The edits from where the step below left the text to where this one
    /// started: text set without a step in between (see the module header).
    lead: Vec<Edit>,
    /// The step's own edits, in the order they were made.
    edits: Vec<Edit>,
    before: Caret,
    after: Caret,
    /// The revision of the text the step starts from (its lead applied).
    before_revision: u64,
    /// The revision of the text the step leaves.
    after_revision: u64,
}

impl Step {
    /// Bytes of text the step holds.
    fn bytes(&self) -> usize {
        edit_bytes(&self.lead) + edit_bytes(&self.edits)
    }
}

fn edit_bytes(edits: &[Edit]) -> usize {
    edits.iter().map(Edit::bytes).sum()
}

/// Which way an edit is run over the text.
#[derive(Clone, Copy)]
enum Way {
    Apply,
    Revert,
}

/// The undo history of one buffer (C#'s `TextEditUndoHistory`).
pub(super) struct TextAreaUndoHistory {
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The state the last step (or undo, redo, reset) left, and the content
    /// epoch then; a different live epoch means someone changed the text
    /// through the shared handle since.
    baseline: Baseline,
    /// The edits from where the newest undo step left the text (or, with
    /// `gap_from_redo`, from where the newest redo step starts) to the
    /// baseline's text: text set without a step (see the module header).
    gap: Vec<Edit>,
    /// The gap starts at the newest redo step's `before` (after an undo)
    /// rather than at the newest undo step's `after`.
    gap_from_redo: bool,
    byte_budget: usize,
    /// The run the newest step belongs to, while the next edit may extend
    /// it (`undo_group.rs`).
    open_group: Option<OpenGroup>,
    /// The revision of the baseline's text (see the module header).
    revision: u64,
}

impl TextAreaUndoHistory {
    pub(super) fn new(st: &TextEditState) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            baseline: Baseline::new(st),
            gap: Vec::new(),
            gap_from_redo: false,
            byte_budget: DEFAULT_UNDO_BYTE_BUDGET,
            open_group: None,
            revision: fresh_revision(),
        }
    }

    /// The revision of the text in `st`: the baseline's, when `st` is at the
    /// baseline's epoch; `None` when the buffer changed since and the
    /// history has not caught up (see the module header).
    pub(super) fn revision(&self, st: &TextEditState) -> Option<u64> {
        (st.epoch == self.baseline.epoch).then_some(self.revision)
    }

    /// Whether the buffer holds text changed outside the area that is not a
    /// step yet.
    fn outside_change_pending(&self, st: &TextEditState) -> bool {
        st.epoch != self.baseline.epoch && !self.baseline.text_is(&st.text)
    }

    /// Make `st` where the next step starts, without a step. Text other than
    /// the baseline's becomes part of the gap, so undo still reaches the
    /// steps below it.
    pub(super) fn accept(&mut self, st: &TextEditState) {
        self.open_group = None;
        if self.baseline.text_is(&st.text) {
            self.baseline.take_caret(st);
            return;
        }
        if !(self.undo.is_empty() && self.redo.is_empty()) {
            if let Some(edit) = self.baseline.diff_to(&st.text) {
                self.gap.push(edit);
            }
        }
        self.baseline.reset(st);
        self.revision = fresh_revision();
        self.enforce_limits();
    }

    /// End the open run: the next edit is a new step.
    pub(super) fn break_group(&mut self) {
        self.open_group = None;
    }

    /// End the open run unless the caret and selection in `st` are where the
    /// last step left them: a caret move or selection change the area did
    /// not announce (a program setting the caret) still starts a new step.
    pub(super) fn break_group_if_caret_moved(&mut self, st: &TextEditState) {
        if st.cursor != self.baseline.cursor || st.anchor != self.baseline.anchor {
            self.open_group = None;
        }
    }

    /// Take the caret and selection of `st` as where the next step starts,
    /// when the history is up to the buffer (its text is the baseline's);
    /// otherwise leave the baseline for [`catch_up`](Self::catch_up).
    pub(super) fn take_caret(&mut self, st: &TextEditState) {
        if st.epoch == self.baseline.epoch {
            self.baseline.take_caret(st);
        }
    }

    /// Record the state now as a step from the baseline, found by comparing
    /// the two texts, or, when the text is unchanged, only move the
    /// baseline's caret and selection. For edits nobody described (a key
    /// chord's intercept); the funnels say what they did with
    /// [`record_edits`](Self::record_edits).
    pub(super) fn record(&mut self, st: &TextEditState, kind: EditKind) {
        if self.baseline.text_is(&st.text) {
            self.baseline.take_caret(st);
            return;
        }
        let edits = self.baseline.diff_to(&st.text).into_iter().collect();
        self.record_edits(st, kind, edits);
    }

    /// Record `edits`, which turned the baseline's text into `st`'s, as a
    /// step, or, when they changed nothing, only move the baseline's caret
    /// and selection. An edit of `kind` that extends the open run
    /// (`undo_group.rs`) joins the newest step instead of adding one.
    pub(super) fn record_edits(&mut self, st: &TextEditState, kind: EditKind, edits: Vec<Edit>) {
        let edits: Vec<Edit> = edits.into_iter().filter(|e| !e.is_noop()).collect();
        if edits.is_empty() {
            self.baseline.take_caret(st);
            return;
        }
        let before = Caret {
            cursor: self.baseline.cursor,
            anchor: self.baseline.anchor,
        };
        self.baseline.follow_applied(&edits, st);
        let before_revision = self.revision;
        self.revision = fresh_revision();
        let at = crate::clock::now();
        let extended = self.open_group.and_then(|g| g.extend(kind, at));
        let can_merge = self.redo.is_empty() && self.gap.is_empty();
        match (extended, self.undo.last_mut()) {
            (Some(group), Some(step)) if can_merge => {
                for edit in edits {
                    let absorbed = step.edits.last_mut().is_some_and(|last| last.absorb(&edit));
                    if !absorbed {
                        step.edits.push(edit);
                    }
                }
                step.after = Caret::of(st);
                step.after_revision = self.revision;
                self.open_group = Some(group);
                // The step's text grew or shrank in place: re-check the
                // budget (a new step is checked as it is pushed).
                self.enforce_limits();
            }
            _ => {
                let lead = self.take_lead();
                self.redo.clear();
                self.undo.push(Step {
                    lead,
                    edits,
                    before,
                    after: Caret::of(st),
                    before_revision,
                    after_revision: self.revision,
                });
                self.open_group = OpenGroup::start(kind, at);
                self.enforce_limits();
            }
        }
    }

    /// The gap as the lead of a step pushed now, which starts at the newest
    /// undo step's `after`.
    fn take_lead(&mut self) -> Vec<Edit> {
        let gap = std::mem::take(&mut self.gap);
        if std::mem::take(&mut self.gap_from_redo) {
            if let Some(top) = self.redo.last_mut() {
                let mut lead = std::mem::take(&mut top.lead);
                lead.extend(gap);
                return lead;
            }
        }
        gap
    }

    /// Bring the history up to the buffer before an edit, undo or redo: text
    /// changed outside the area since the last step (a write-back from
    /// another view, a replace, a reload the app did not clear) becomes a
    /// step of its own, so undo takes it back as one and redo cannot
    /// overwrite it.
    pub(super) fn catch_up(&mut self, st: &TextEditState) {
        if st.epoch == self.baseline.epoch {
            return;
        }
        self.open_group = None;
        if self.baseline.text_is(&st.text) {
            self.baseline.take_caret(st);
        } else {
            self.record(st, EditKind::Other);
        }
    }

    /// Take back the last step into `st`; `false` when there is none.
    pub(super) fn undo(&mut self, st: &mut TextEditState) -> bool {
        let Some(step) = self.undo.pop() else {
            return false;
        };
        self.open_group = None;
        let mut ops: Vec<(&Edit, Way)> = self.gap.iter().rev().map(|e| (e, Way::Revert)).collect();
        if self.gap_from_redo {
            if let Some(top) = self.redo.last() {
                ops.extend(top.lead.iter().rev().map(|e| (e, Way::Revert)));
            }
        }
        ops.extend(step.edits.iter().rev().map(|e| (e, Way::Revert)));
        let ran = run(st, &mut self.baseline, &ops, step.before);
        self.revision = if ran {
            step.before_revision
        } else {
            fresh_revision()
        };
        self.gap.clear();
        self.gap_from_redo = true;
        self.redo.push(step);
        true
    }

    /// Reapply the last undone step into `st`; `false` when there is none.
    pub(super) fn redo(&mut self, st: &mut TextEditState) -> bool {
        let Some(step) = self.redo.pop() else {
            return false;
        };
        self.open_group = None;
        let mut ops: Vec<(&Edit, Way)> = self.gap.iter().rev().map(|e| (e, Way::Revert)).collect();
        if !self.gap_from_redo {
            ops.extend(step.lead.iter().map(|e| (e, Way::Apply)));
        }
        ops.extend(step.edits.iter().map(|e| (e, Way::Apply)));
        let ran = run(st, &mut self.baseline, &ops, step.after);
        self.revision = if ran {
            step.after_revision
        } else {
            fresh_revision()
        };
        self.gap.clear();
        self.gap_from_redo = false;
        self.undo.push(step);
        true
    }

    /// Forget every step; `st` becomes where undo stops.
    pub(super) fn clear(&mut self, st: &TextEditState) {
        self.undo.clear();
        self.redo.clear();
        self.gap.clear();
        self.gap_from_redo = false;
        self.open_group = None;
        self.baseline.reset(st);
        self.revision = fresh_revision();
    }

    /// The edits the baseline moved along, by content epoch, for the line
    /// index and word wrap to follow (`edit_journal.rs`).
    pub(super) fn journal(&self) -> &EditJournal {
        &self.baseline.journal
    }

    /// Bytes the baseline holds: its copy's capacity and its windows' (tests).
    #[cfg(test)]
    pub(super) fn baseline_bytes(&self) -> (usize, usize) {
        self.baseline.held_bytes()
    }

    /// Journal an outside change to `st` the history has not recorded yet
    /// (see [`Baseline::journal_outside_change`]).
    pub(super) fn journal_outside_change(&mut self, st: &TextEditState) {
        self.baseline.journal_outside_change(st);
    }

    /// Record that `spans` turned the buffer's text at epoch `from` into its
    /// text at `to`, for a change the history does not record (an input
    /// method's composition, `ime.rs`).
    pub(super) fn journal_edit(
        &mut self,
        from: u64,
        to: u64,
        spans: Vec<Span>,
        removed: Option<&str>,
    ) {
        self.baseline.journal.push(from, to, spans, removed);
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
        !self.baseline.text_is(text)
    }

    pub(super) fn set_byte_budget(&mut self, bytes: usize) {
        self.byte_budget = bytes;
        self.enforce_limits();
    }

    /// Bytes of edited text the steps (and the gap) hold.
    pub(super) fn memory_bytes(&self) -> usize {
        self.undo
            .iter()
            .chain(self.redo.iter())
            .map(Step::bytes)
            .sum::<usize>()
            + edit_bytes(&self.gap)
    }

    /// Drop the oldest steps past [`MAX_UNDO_STEPS`], then, past the byte
    /// budget, the furthest redo steps and the oldest undo steps down to
    /// [`MIN_UNDO_STEPS`].
    fn enforce_limits(&mut self) {
        if self.undo.len() > MAX_UNDO_STEPS {
            let excess = self.undo.len() - MAX_UNDO_STEPS;
            self.undo.drain(..excess);
        }
        let mut bytes = self.memory_bytes();
        while !self.redo.is_empty() && bytes > self.byte_budget {
            let dropped = self.redo.remove(0);
            bytes -= dropped.bytes();
            if self.redo.is_empty() && self.gap_from_redo {
                // The gap started where the dropped step did: count it from
                // the newest undo step's `after` instead.
                let mut lead = dropped.lead;
                bytes += edit_bytes(&lead);
                lead.append(&mut self.gap);
                self.gap = lead;
                self.gap_from_redo = false;
            }
        }
        while self.undo.len() > MIN_UNDO_STEPS && bytes > self.byte_budget {
            bytes -= self.undo.remove(0).bytes();
        }
        if self.undo.is_empty() && self.redo.is_empty() {
            // Nothing below the baseline is reachable any more.
            self.gap.clear();
            self.gap_from_redo = false;
        }
    }
}

/// Run `ops` over `st`'s text (which should be the baseline's), put the
/// caret at `caret`, and make the result the baseline. Should the buffer not
/// hold the text an edit expects (it was written without announcing it,
/// see `history.rs`), the baseline's text is put back first (the write is
/// lost, as the step's own text wins), and the edits run on that. `false`
/// when the edits did not fit even then, and the text is left as the
/// baseline had it rather than as the steps describe.
fn run(
    st: &mut TextEditState,
    baseline: &mut Baseline,
    ops: &[(&Edit, Way)],
    caret: Caret,
) -> bool {
    let ran = run_all(&mut st.text, ops) || {
        st.text = baseline.text();
        run_all(&mut st.text, ops)
    };
    if !ran {
        // The steps do not describe the baseline either (never expected):
        // leave the text where the history last saw it.
        st.text = baseline.text();
    }
    caret.restore_into(st);
    st.note_text_change();
    if ran {
        let spans = ops.iter().map(|&(e, way)| match way {
            Way::Apply => (e.at, e.removed.len(), e.inserted.len()),
            Way::Revert => (e.at, e.inserted.len(), e.removed.len()),
        });
        // The text a lone op took out, for the edit journal.
        let removed = match ops {
            [(e, Way::Apply)] => Some(e.removed.as_str()),
            [(e, Way::Revert)] => Some(e.inserted.as_str()),
            _ => None,
        };
        baseline.follow(spans, removed, st);
    } else {
        baseline.reset(st);
    }
    ran
}

/// Run every op over `text` in order; `false` at the first that does not
/// fit (the ones before it stay done).
fn run_all(text: &mut String, ops: &[(&Edit, Way)]) -> bool {
    ops.iter().all(|&(e, way)| match way {
        Way::Apply => e.apply(text),
        Way::Revert => e.revert(text),
    })
}
