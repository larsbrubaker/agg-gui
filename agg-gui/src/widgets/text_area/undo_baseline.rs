//! [`Baseline`]: the text, caret and content epoch the undo history
//! (`undo_stack.rs`) believes its buffer holds, where the next step starts.
//!
//! The history needs that text for one thing only: to find what a change made
//! outside the area replaced ([`diff`](super::text_edit::diff) against it),
//! and whether such a change changed anything. It must not cost a copy of the
//! buffer per keystroke, so it is kept as a copy taken once (`base`) plus the
//! windows of it that later edits replaced: the text is `base` with each
//! window's bytes `lo..hi` of the copy replaced by the window's text. Each
//! edit the history records widens the window it falls in (or makes one, or
//! merges the windows it spans) and copies only that window, out of the
//! buffer just edited (which holds the same text). So editing in one place,
//! jumping a hundred megabytes and editing there makes a second window rather
//! than a window across everything between: a keystroke after a jump copies
//! a few bytes, not the file. Past [`WINDOW_LIMIT`] bytes of windows, or
//! [`MAX_WINDOWS`] of them, the copy is taken afresh from the buffer instead,
//! so the windows stay small and few.
//!
//! The text is compared part by part ([`Baseline::text_is`],
//! [`Baseline::diff_to`]) without being put together; it is put together
//! whole only where the history must have it as one string (an undo that
//! finds the buffer written without notice, `undo_stack.rs`).
//!
//! A copy is given room past its text ([`buffer_capacity`]), so one taken
//! afresh after a few typed characters is not doubled.
//!
//! Every move of the baseline from the text at one content epoch to the text
//! at another along edits it knows (or with the text unchanged) is written
//! to its [`EditJournal`] (`edit_journal.rs`), which the line index and the
//! word wrap follow instead of comparing the whole text with a copy of it. A
//! reset to text it does not know the edits to writes nothing, so the chain
//! breaks there.

use super::edit_journal::{EditJournal, Span};
use super::text_edit::{diff_parts, Edit};
use super::undo::buffer_capacity;
use crate::widgets::text_field_core::TextEditState;

/// The most bytes the windows of changed text hold before the baseline takes
/// a fresh copy of the buffer.
const WINDOW_LIMIT: usize = 1 << 20;

/// The most windows the baseline keeps before it takes a fresh copy.
const MAX_WINDOWS: usize = 64;

/// Bytes edits replaced since the copy was taken (see the module header).
struct Window {
    /// Where the window starts in the copy.
    lo: usize,
    /// Where the window ends in the copy.
    hi: usize,
    /// What the text holds in place of `base[lo..hi]`.
    text: String,
}

/// A window's place while edits are followed: `lo..hi` of the copy, the
/// length of its text, and whether its text must be copied again.
#[derive(Clone, Copy)]
struct Extent {
    lo: usize,
    hi: usize,
    len: usize,
    dirty: bool,
}

impl Extent {
    /// How much longer the window's text is than the bytes it replaces.
    fn growth(&self) -> isize {
        self.len as isize - (self.hi - self.lo) as isize
    }
}

/// Where the next undo step starts (see the module header).
pub(super) struct Baseline {
    base: String,
    /// The windows, in order of the copy and apart.
    windows: Vec<Window>,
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

/// Make `extents` follow one edit of the text they describe: at text byte
/// `at`, `removed` bytes became `inserted` bytes. The windows the edit
/// touches merge into one, marked to be copied again.
fn follow_edit(extents: &mut Vec<Extent>, (at, removed, inserted): Span) {
    let end = at + removed;
    // Text start of each window: its copy start moved by the windows before.
    let mut shift: isize = 0;
    let mut first: Option<(usize, isize)> = None;
    let mut last: Option<(usize, isize)> = None;
    let mut insert_at = extents.len();
    for (i, e) in extents.iter().enumerate() {
        let ts = (e.lo as isize + shift) as usize;
        let te = ts + e.len;
        if te >= at && ts <= end {
            first.get_or_insert((i, shift));
            last = Some((i, shift + e.growth()));
        } else if ts > end && insert_at == extents.len() {
            insert_at = i;
        }
        shift += e.growth();
    }
    let merged = match (first, last) {
        (Some((k, before)), Some((m, after))) => {
            let (fk, lm) = (extents[k], extents[m]);
            let ts = (fk.lo as isize + before) as usize;
            let te = (lm.hi as isize + after) as usize;
            let lo = if at < ts {
                (at as isize - before) as usize
            } else {
                fk.lo
            };
            let hi = if end > te {
                (end as isize - after) as usize
            } else {
                lm.hi
            };
            let (s, e) = (at.min(ts), end.max(te));
            let len = e - s - removed + inserted;
            extents.splice(
                k..=m,
                [Extent {
                    lo,
                    hi,
                    len,
                    dirty: true,
                }],
            );
            return;
        }
        _ => {
            let before: isize = extents[..insert_at].iter().map(Extent::growth).sum();
            let lo = (at as isize - before) as usize;
            Extent {
                lo,
                hi: lo + removed,
                len: inserted,
                dirty: true,
            }
        }
    };
    extents.insert(insert_at, merged);
}

impl Baseline {
    /// A baseline of `st` as it is now.
    pub(super) fn new(st: &TextEditState) -> Self {
        let mut base = String::with_capacity(buffer_capacity(st.text.len()));
        base.push_str(&st.text);
        Self {
            base,
            windows: Vec::new(),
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
        if self.base.capacity() < st.text.len() {
            // Room past the text, so the next copy after a little typing
            // fits (a `push_str` past the capacity would double it).
            self.base = String::new();
            self.base.reserve_exact(buffer_capacity(st.text.len()));
        }
        self.base.clear();
        self.base.push_str(&st.text);
        self.windows.clear();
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
    /// `st` (whose caret and epoch are taken too). The windows widen over
    /// every byte they touched, and those that changed are copied from
    /// `st.text`. `removed` is the text a lone edit took out, for the
    /// journal.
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
        let mut extents: Vec<Extent> = self
            .windows
            .iter()
            .map(|w| Extent {
                lo: w.lo,
                hi: w.hi,
                len: w.text.len(),
                dirty: false,
            })
            .collect();
        for edit in edits {
            follow_edit(&mut extents, edit);
        }
        let bytes: usize = extents.iter().map(|e| e.len).sum();
        if bytes > WINDOW_LIMIT || extents.len() > MAX_WINDOWS {
            self.reset(st);
            return;
        }
        // Copy the windows that changed out of the buffer, keep the rest.
        let mut old = std::mem::take(&mut self.windows).into_iter();
        let mut kept = Vec::with_capacity(extents.len());
        let mut shift: isize = 0;
        for e in extents {
            let ts = (e.lo as isize + shift) as usize;
            shift += e.growth();
            let text = if e.dirty {
                match st.text.get(ts..ts + e.len) {
                    Some(t) => t.to_string(),
                    None => {
                        self.reset(st);
                        return;
                    }
                }
            } else {
                // An untouched window is the next old one at its place.
                match old.find(|w| w.lo == e.lo && w.hi == e.hi) {
                    Some(w) => w.text,
                    None => {
                        self.reset(st);
                        return;
                    }
                }
            };
            kept.push(Window {
                lo: e.lo,
                hi: e.hi,
                text,
            });
        }
        self.windows = kept;
        self.set_caret_and_epoch(st);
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
        let edit = self.diff_to(&st.text);
        match self.outside.take() {
            Some((from, before)) if from != st.epoch => {
                let parts = self.parts();
                let parts = match &before {
                    Some(e) => splice_parts(&parts, e),
                    None => parts,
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

    /// The parts the text is made of, in order.
    fn parts(&self) -> Vec<&str> {
        let mut out = Vec::with_capacity(self.windows.len() * 2 + 1);
        let mut at = 0;
        for w in &self.windows {
            out.push(self.base.get(at..w.lo).unwrap_or(""));
            out.push(w.text.as_str());
            at = w.hi;
        }
        out.push(self.base.get(at..).unwrap_or(""));
        out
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

    /// The one replacement that turns the baseline's text into `new`
    /// ([`diff`](super::text_edit::diff)'s), found part by part without
    /// putting the text together.
    pub(super) fn diff_to(&self, new: &str) -> Option<Edit> {
        let parts = self.parts();
        let (at, removed, inserted) = diff_parts(&parts, new)?;
        let mut taken = String::with_capacity(removed);
        let mut pos = 0;
        for part in &parts {
            let (a, b) = (at.max(pos), (at + removed).min(pos + part.len()));
            if a < b {
                taken.push_str(part.get(a - pos..b - pos).unwrap_or(""));
            }
            pos += part.len();
        }
        Some(Edit {
            at,
            removed: taken,
            inserted: new.get(at..at + inserted).unwrap_or("").to_string(),
        })
    }

    /// Bytes the baseline holds: its copy's capacity and its windows' (tests).
    #[cfg(test)]
    pub(super) fn held_bytes(&self) -> (usize, usize) {
        (
            self.base.capacity(),
            self.windows.iter().map(|w| w.text.len()).sum(),
        )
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
