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

use super::text_edit::Edit;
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
        }
    }

    /// Become `st` as it is now: its text (copied again), caret and epoch.
    pub(super) fn reset(&mut self, st: &TextEditState) {
        self.base.clear();
        self.base.push_str(&st.text);
        self.window = None;
        self.take_caret(st);
    }

    /// Take the caret, selection and epoch of `st`, leaving the text.
    pub(super) fn take_caret(&mut self, st: &TextEditState) {
        self.cursor = st.cursor;
        self.anchor = st.anchor;
        self.epoch = st.epoch;
    }

    /// Follow `edits`, applied in order to the baseline's text, which made
    /// `st` (whose caret and epoch are taken too). The window widens over
    /// every byte they touched; it is copied from `st.text`.
    pub(super) fn follow(
        &mut self,
        edits: impl IntoIterator<Item = (usize, usize, usize)>,
        st: &TextEditState,
    ) {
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
                    self.take_caret(st);
                }
                None => self.reset(st),
            },
            Some(_) => self.reset(st),
            None => self.take_caret(st),
        }
    }

    /// [`follow`](Self::follow) for edits applied in order.
    pub(super) fn follow_applied<'a>(
        &mut self,
        edits: impl IntoIterator<Item = &'a Edit>,
        st: &TextEditState,
    ) {
        let spans = edits
            .into_iter()
            .map(|e| (e.at, e.removed.len(), e.inserted.len()));
        self.follow(spans, st);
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
