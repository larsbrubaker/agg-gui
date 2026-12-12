//! [`Baseline`]: the text, caret and content epoch the undo history
//! (`undo_stack.rs`) believes its buffer holds, where the next step starts.
//!
//! The history needs that text for one thing only: to find what a change made
//! outside the area replaced ([`diff`](super::text_edit::diff) against it),
//! and whether such a change changed anything. It must not cost a copy of the
//! buffer per keystroke, so it is kept as a copy taken once (`base`) plus one
//! window of it that later edits replaced: the text is `base[..lo]`, then
//! `window`, then `base[hi..]`. Each edit the history records widens the
//! window over the bytes it touched and copies only the window, out of the
//! buffer just edited (which holds the same text). Edits far apart make a wide
//! window; past [`WINDOW_LIMIT`] bytes the copy is taken afresh from the
//! buffer instead, so the window stays small and a keystroke copies little.
//!
//! The text is put together whole only for an outside change (or a read that
//! must compare it), and the whole text then becomes the new copy.
//!
//! Every move of the baseline from the text at one content epoch to the text
//! at another along edits it knows (or with the text unchanged) is written
//! to its [`EditJournal`] (`edit_journal.rs`), which the line index and the
//! word wrap follow instead of comparing the whole text with a copy of it. A
//! reset to text it does not know the edits to writes nothing, so the chain
//! breaks there.

use super::edit_journal::{EditJournal, Span};
use super::text_edit::{diff, diff_parts, Edit};
use crate::widgets::text_field_core::TextEditState;

/// The widest the window of changed bytes grows before the baseline takes a
/// fresh copy of the buffer.
const WINDOW_LIMIT: usize = 1 << 20;

/// The bytes edits replaced since the copy was taken (see the module header).
struct Window {
    /// Where the window starts, in the copy and in the text alike.
    lo: usize,
    /// Where the window ends in the copy.
    hi: usize,
    /// What the text holds in place of `base[lo..hi]`.
    text: String,
}

/// Where the next undo step starts (see the module header).
pub(super) struct Baseline {
    base: String,
    window: Option<Window>,
    pub(super) cursor: usize,
    pub(super) anchor: usize,
    /// The buffer's content epoch when the baseline last matched it.
    pub(super) epoch: u64,
    /// The edits the baseline moved along, by epoch (see the module header).
    pub(super) journal: EditJournal,
    /// The last outside change journaled: its epoch and the edit that turns
    /// the baseline's text into its text (`None`: the same text). The next
    /// outside change is journaled from that epoch, so a reader that
    /// followed the first follows the second (see
    /// [`journal_outside_change`](Self::journal_outside_change)).
    outside: Option<(u64, Option<Edit>)>,
}

impl Baseline {
    /// A baseline of `st` as it is now.
    pub(super) fn new(st: &TextEditState) -> Self {
        Self {
            base: st.text.clone(),
            window: None,
            cursor: st.cursor,
            anchor: st.anchor,
            epoch: st.epoch,
            journal: EditJournal::default(),
            outside: None,
        }
    }

    /// Become `st` as it is now: its text (copied again), caret and epoch.
    /// The journal gets no entry: the edits to this text are not known.
    pub(super) fn reset(&mut self, st: &TextEditState) {
        self.base.clear();
        self.base.push_str(&st.text);
        self.window = None;
        self.outside = None;
        self.set_caret_and_epoch(st);
    }

    /// Take the caret, selection and epoch of `st`, whose text is the
    /// baseline's: the journal records that the text did not change.
    pub(super) fn take_caret(&mut self, st: &TextEditState) {
        self.journal.push(self.epoch, st.epoch, Vec::new(), None);
        self.set_caret_and_epoch(st);
    }

    fn set_caret_and_epoch(&mut self, st: &TextEditState) {
        self.cursor = st.cursor;
        self.anchor = st.anchor;
        self.epoch = st.epoch;
    }

    /// Follow `edits`, applied in order to the baseline's text, which made
    /// `st` (whose caret and epoch are taken too). The window widens over
    /// every byte they touched; it is copied from `st.text`.
    /// `removed` is the text a lone edit took out, for the journal.
    pub(super) fn follow(
        &mut self,
        edits: impl IntoIterator<Item = (usize, usize, usize)>,
        removed: Option<&str>,
        st: &TextEditState,
    ) {
        let edits: Vec<Span> = edits.into_iter().collect();
        self.journal
            .push(self.epoch, st.epoch, edits.clone(), removed);
        self.outside = None;
        self.epoch = st.epoch;
        // (lo, hi in the copy, length in the text now) of the window.
        let mut span = self.window.as_ref().map(|w| (w.lo, w.hi, w.text.len()));
        for (at, removed, inserted) in edits {
            span = Some(match span {
                None => (at, at + removed, inserted),
                Some((lo, hi, len)) => {
                    let new_lo = lo.min(at);
                    let end = (lo + len).max(at + removed);
                    let new_hi = hi + (end - (lo + len));
                    (new_lo, new_hi, end - new_lo - removed + inserted)
                }
            });
        }
        match span {
            Some((lo, hi, len)) if len <= WINDOW_LIMIT => match st.text.get(lo..lo + len) {
                Some(text) => {
                    let window = self.window.get_or_insert_with(|| Window {
                        lo,
                        hi,
                        text: String::new(),
                    });
                    window.lo = lo;
                    window.hi = hi;
                    window.text.clear();
                    window.text.push_str(text);
                    self.set_caret_and_epoch(st);
                }
                None => self.reset(st),
            },
            Some(_) => self.reset(st),
            None => self.set_caret_and_epoch(st),
        }
    }

    /// [`follow`](Self::follow) for edits applied in order.
    pub(super) fn follow_applied<'a>(
        &mut self,
        edits: impl IntoIterator<Item = &'a Edit>,
        st: &TextEditState,
    ) {
        let edits: Vec<&Edit> = edits.into_iter().collect();
        let removed = match &edits[..] {
            [edit] => Some(edit.removed.as_str()),
            _ => None,
        };
        let spans = edits
            .iter()
            .map(|e| (e.at, e.removed.len(), e.inserted.len()));
        self.follow(spans, removed, st);
    }

    /// Journal a change written into the buffer from outside since the
    /// baseline (not recorded as a step yet; `history.rs`), found by
    /// comparing the texts, so the line index and the word wrap follow it as
    /// an edit instead of indexing the text afresh (`wrap_cache.rs`). The
    /// baseline does not move: the history records the change as it would
    /// have. Nothing is done when the journal already leads from the
    /// baseline to `st`.
    ///
    /// A second outside change before the history records the first is
    /// journaled from the first's epoch, not the baseline's: a reader that
    /// followed the first (the word wrap, at the first's epoch) can follow
    /// the second only from there. Its span is found by comparing the text
    /// with the first change's, the baseline's text with the first's edit
    /// put in, without putting that text together.
    pub(super) fn journal_outside_change(&mut self, st: &TextEditState) {
        if st.epoch == self.epoch || self.journal.chain(self.epoch, st.epoch).is_some() {
            return;
        }
        let edit = match &self.window {
            None => diff(&self.base, &st.text),
            Some(_) => diff(&self.text(), &st.text),
        };
        match self.outside.take() {
            Some((from, before)) if from != st.epoch => {
                let parts = self.parts();
                let parts = match &before {
                    Some(e) => splice_parts(&parts, e),
                    None => parts.to_vec(),
                };
                let spans: Vec<Span> = diff_parts(&parts, &st.text).into_iter().collect();
                self.journal.push(from, st.epoch, spans, None);
            }
            _ => match &edit {
                Some(e) => self.journal.push(
                    self.epoch,
                    st.epoch,
                    vec![(e.at, e.removed.len(), e.inserted.len())],
                    Some(&e.removed),
                ),
                None => self.journal.push(self.epoch, st.epoch, Vec::new(), None),
            },
        }
        self.outside = Some((st.epoch, edit));
    }

    /// The three parts the text is made of, in order.
    fn parts(&self) -> [&str; 3] {
        match &self.window {
            None => [self.base.as_str(), "", ""],
            Some(w) => [
                self.base.get(..w.lo).unwrap_or(""),
                w.text.as_str(),
                self.base.get(w.hi..).unwrap_or(""),
            ],
        }
    }

    /// The baseline's text, put together.
    pub(super) fn text(&self) -> String {
        let parts = self.parts();
        let mut out = String::with_capacity(parts.iter().map(|p| p.len()).sum());
        for part in parts {
            out.push_str(part);
        }
        out
    }

    /// Whether `text` is the baseline's text, compared part by part (no
    /// copy is made).
    pub(super) fn text_is(&self, text: &str) -> bool {
        let parts = self.parts();
        if parts.iter().map(|p| p.len()).sum::<usize>() != text.len() {
            return false;
        }
        let mut rest = text.as_bytes();
        for part in parts {
            let (head, tail) = rest.split_at(part.len());
            if head != part.as_bytes() {
                return false;
            }
            rest = tail;
        }
        true
    }
}

/// The parts of a text (`parts`, in order) with `edit` made in it, as parts.
fn splice_parts<'a>(parts: &[&'a str], edit: &'a Edit) -> Vec<&'a str> {
    let (from, to) = (edit.at, edit.at + edit.removed.len());
    let mut out = Vec::with_capacity(parts.len() + 2);
    let mut at = 0;
    for &part in parts {
        let end = at + part.len();
        if at < from {
            out.push(part.get(..from.min(end) - at).unwrap_or(""));
        }
        if end > to {
            out.push(part.get(to.max(at) - at..).unwrap_or(""));
        }
        at = end;
    }
    // The inserted text goes after every piece that ends at or before `from`.
    let before = out
        .iter()
        .scan(0usize, |n, p| {
            *n += p.len();
            Some(*n)
        })
        .take_while(|&n| n <= from)
        .count();
    out.insert(before, edit.inserted.as_str());
    out
}
