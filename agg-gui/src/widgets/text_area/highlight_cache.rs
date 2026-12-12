//! The per-source-line cache behind [`TextArea`]'s stateful highlighter
//! (`stateful_highlight.rs`, the public [`StatefulHighlighter`] trait).
//!
//! The text is split at `'\n'` into source lines; each line keeps the state it
//! was entered with, its spans and the state it leaves. An edit is located by
//! comparing the new text against a copy of the old one ([`LineIndex`], the
//! one the word wrap keeps in `wrap_cache.rs`, which hands each edit's
//! [`LineSplice`] here): the
//! lines before the first changed byte keep their entries as they are, the
//! lines wholly inside the unchanged tail keep theirs too but only
//! *tentatively* (their text is the same, so their spans are right exactly
//! when they are entered with the same state as before), and the lines in
//! between are new.
//!
//! [`HighlightEngine::highlight_through`] walks forward from the first line not known to be
//! right, only as far as the caller asks (the last row painted, so a large file
//! is never highlighted past what is shown). A tentative line entered with the
//! state it was cached with is reused without calling the highlighter; any
//! other line is highlighted afresh. So an edit that leaves the state after its
//! line unchanged costs one `highlight_line` call, and typing `/*` re-highlights
//! the lines below it only down to the last painted row. The range of lines
//! re-highlighted is returned so the widget repaints every row whose colours
//! may have changed (`band.rs`, `plan_dirty_strip`).
//!
//! The trait is generic over its state; [`HighlightEngine`] erases that so the
//! widget holds a `Box<dyn HighlightEngine>`. When an area is rebuilt on the
//! same [`TextAreaHistory`](super::TextAreaHistory) the cache moves to the new
//! area with the line index ([`HighlightEngine::adopt`], `layout_park.rs`), so a
//! rebuild scrolled to the end of a long file does not highlight it again from
//! the top.

use std::any::Any;

use super::stateful_highlight::{HighlightSpan, StatefulHighlighter};

/// Where an edit landed, in source lines: lines `first..old_end` of the old
/// text became lines `first..new_end` of the new text; the lines after them
/// are unchanged text, shifted by `new_end - old_end`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LineSplice {
    pub(crate) first: usize,
    pub(crate) old_end: usize,
    pub(crate) new_end: usize,
}

/// A copy of the text last seen and the byte offset where each of its source
/// lines starts, updated by diffing against the next text.
#[derive(Default)]
pub(crate) struct LineIndex {
    text: String,
    starts: Vec<usize>,
    /// The [`TextEditState::epoch`](crate::widgets::text_field_core::TextEditState::epoch)
    /// of the text, when its keeper says so (`wrap_cache.rs`); `None` after
    /// any change until it does. A reader that holds only the edit state (the
    /// line queries of `line_query.rs`) trusts the index at that epoch alone.
    epoch: Option<u64>,
    /// The bytes the last [`apply`](Self::apply) found changed:
    /// `(start, old_end, new_end)`, old bytes `start..old_end` became new
    /// bytes `start..new_end`; `None` after a [`reset`](Self::reset).
    last_edit: Option<(usize, usize, usize)>,
}

/// Length of the common prefix of `a` and `b` in bytes, compared a block at a
/// time so a large unchanged text costs a few `memcmp`s.
pub(super) fn common_prefix(a: &[u8], b: &[u8]) -> usize {
    const BLOCK: usize = 64;
    let max = a.len().min(b.len());
    let mut i = 0;
    while i + BLOCK <= max && a[i..i + BLOCK] == b[i..i + BLOCK] {
        i += BLOCK;
    }
    while i < max && a[i] == b[i] {
        i += 1;
    }
    i
}

/// Length of the common suffix of `a` and `b`, at most `max` bytes.
pub(super) fn common_suffix(a: &[u8], b: &[u8], max: usize) -> usize {
    const BLOCK: usize = 64;
    let (la, lb) = (a.len(), b.len());
    let mut n = 0;
    while n + BLOCK <= max && a[la - n - BLOCK..la - n] == b[lb - n - BLOCK..lb - n] {
        n += BLOCK;
    }
    while n < max && a[la - n - 1] == b[lb - n - 1] {
        n += 1;
    }
    n
}

/// Byte offsets just past each `'\n'` in `text[from..to]`.
fn newline_starts(text: &str, from: usize, to: usize) -> impl Iterator<Item = usize> + '_ {
    text.as_bytes()[from..to]
        .iter()
        .enumerate()
        .filter(|(_, b)| **b == b'\n')
        .map(move |(i, _)| from + i + 1)
}

impl LineIndex {
    /// Start offsets of the source lines (`starts()[0] == 0`; one entry per
    /// line, so an empty text has one empty line).
    pub(crate) fn starts(&self) -> &[usize] {
        &self.starts
    }

    /// Byte range `[start, end)` of source line `i`, without its `'\n'`.
    pub(crate) fn line_range(&self, i: usize) -> (usize, usize) {
        let start = self.starts[i];
        let end = self
            .starts
            .get(i + 1)
            .map_or(self.text.len(), |next| next - 1);
        (start, end)
    }

    /// Source line `i` of the indexed text.
    pub(crate) fn line(&self, i: usize) -> &str {
        let (start, end) = self.line_range(i);
        &self.text[start..end]
    }

    /// The source line holding byte `offset`.
    pub(crate) fn line_of(&self, offset: usize) -> usize {
        self.starts
            .partition_point(|&s| s <= offset)
            .saturating_sub(1)
    }

    /// The edit-state epoch of the indexed text, if known (see the field).
    pub(crate) fn epoch(&self) -> Option<u64> {
        self.epoch
    }

    /// Record that the indexed text is the edit state's text at `epoch`.
    pub(crate) fn set_epoch(&mut self, epoch: u64) {
        self.epoch = Some(epoch);
    }

    /// The bytes the last edit changed, if the index was moved by one
    /// rather than built from scratch (see the field).
    pub(crate) fn last_edit(&self) -> Option<(usize, usize, usize)> {
        self.last_edit
    }

    /// Index `text` from scratch.
    pub(crate) fn reset(&mut self, text: &str) {
        self.epoch = None;
        self.last_edit = None;
        self.text.clear();
        self.text.push_str(text);
        self.starts.clear();
        self.starts.push(0);
        self.starts.extend(newline_starts(text, 0, text.len()));
    }

    /// Move the index to `new`, returning which lines changed, or `None` when
    /// the text is the same.
    pub(crate) fn apply(&mut self, new: &str) -> Option<LineSplice> {
        if self.starts.is_empty() {
            self.reset(new);
            return Some(LineSplice {
                first: 0,
                old_end: 0,
                new_end: self.starts.len(),
            });
        }
        let (old_b, new_b) = (self.text.as_bytes(), new.as_bytes());
        if old_b == new_b {
            return None;
        }
        self.epoch = None;
        let (ol, nl) = (old_b.len(), new_b.len());
        // Both ends are pulled back to char boundaries (of the old text, and so
        // of the new: the bytes beside them are the same) for `replace_range`.
        let mut p = common_prefix(old_b, new_b);
        while !self.text.is_char_boundary(p) {
            p -= 1;
        }
        let mut s = common_suffix(old_b, new_b, ol.min(nl) - p);
        while !self.text.is_char_boundary(ol - s) {
            s -= 1;
        }
        let old_n = self.starts.len();
        // The line holding the first changed byte; its start is unchanged.
        let first = self.line_of(p);
        // Old lines kept whole: those whose preceding '\n' lies in the common
        // tail, so both the line and the break before it are unchanged.
        let kept_from = self.starts.partition_point(|&l| l <= ol - s);
        let kept = old_n - kept_from;
        let delta = nl as isize - ol as isize;
        let scan_to = if kept > 0 {
            (self.starts[kept_from] as isize + delta - 1) as usize
        } else {
            nl
        };
        let mut starts = Vec::with_capacity(first + 1 + kept + 8);
        starts.extend_from_slice(&self.starts[..=first]);
        starts.extend(newline_starts(new, self.starts[first], scan_to));
        let new_end = starts.len();
        starts.extend(
            self.starts[kept_from..]
                .iter()
                .map(|&l| (l as isize + delta) as usize),
        );
        self.starts = starts;
        self.text.replace_range(p..ol - s, &new[p..nl - s]);
        self.last_edit = Some((p, ol - s, nl - s));
        Some(LineSplice {
            first,
            old_end: kept_from,
            new_end,
        })
    }
}

/// One source line's cached highlight.
struct Entry<S> {
    state_in: S,
    spans: Vec<HighlightSpan>,
    state_out: S,
    /// The spans are in order and apart (see [`spans_in_order`]).
    ordered: bool,
}

/// Whether every span is non-empty and starts at or after the end of the one
/// before it, so the spans that meet a byte range are found by binary search
/// (the paint of a long row, `long_row.rs`) and painting them needs no
/// overlap resolved.
fn spans_in_order(spans: &[HighlightSpan]) -> bool {
    spans.iter().all(|s| s.0 < s.1) && spans.windows(2).all(|w| w[0].1 <= w[1].0)
}

/// The type-erased face of a [`StateCache`] the widget keeps. The source
/// lines it highlights are those of a [`LineIndex`] kept by the caller (the
/// word wrap's), told of every edit through [`follow`](Self::follow).
pub(crate) trait HighlightEngine {
    /// Drop every entry when the visuals or the highlighter's revision
    /// changed since they were made (spans carry resolved colours).
    fn check_made_under(&mut self);
    /// Re-slot the entries for an edit of the index's text.
    fn follow(&mut self, splice: LineSplice);
    /// How many source lines the entries cover; the caller re-sizes a cache
    /// that has not followed its index with [`reset`](Self::reset).
    fn line_count(&self) -> usize;
    /// Forget every entry and cover `lines` source lines.
    fn reset(&mut self, lines: usize);
    /// Highlight forward through source line `upto` of `index`. Returns the
    /// inclusive range of source lines highlighted afresh, whose colours may
    /// differ from what was last painted.
    fn highlight_through(&mut self, index: &LineIndex, upto: usize) -> Option<(usize, usize)>;
    /// Spans of source line `i`, relative to its start, when it is
    /// highlighted for the current text; `None` past the highlighted lines.
    #[cfg(test)]
    fn spans(&self, i: usize) -> Option<&[HighlightSpan]> {
        self.spans_ordered(i).map(|(spans, _)| spans)
    }
    /// [`spans`](Self::spans) of line `i` and whether they are in order and
    /// apart (`spans_in_order`), worked out once as the line is highlighted.
    fn spans_ordered(&self, i: usize) -> Option<(&[HighlightSpan], bool)>;
    /// The highlighter's [`StatefulHighlighter::revision`].
    fn revision(&self) -> u64;
    /// Take over the entries of `parked`, the cache of an area rebuilt on the
    /// same history, when it highlights the same way: a highlighter of the
    /// same type at the same revision. Returns whether it did.
    fn adopt(&mut self, parked: Box<dyn HighlightEngine>) -> bool;
    /// `self` as `Any`, for [`adopt`](Self::adopt).
    fn into_any(self: Box<Self>) -> Box<dyn Any>;
}

/// The cache for one [`StatefulHighlighter`]; see the module docs.
pub(crate) struct StateCache<H: StatefulHighlighter> {
    highlighter: H,
    /// One slot per source line: `None` for a line never highlighted (or
    /// changed by an edit), `Some` for a highlighted one.
    entries: Vec<Option<Entry<H::State>>>,
    /// Lines `0..valid` are highlighted for the current text; `Some` entries
    /// past it are tentative (see the module docs).
    valid: usize,
    /// Visuals epoch and highlighter revision the spans were made under; a
    /// change drops every entry, since spans carry resolved colours.
    made_under: (u64, u64),
}

impl<H: StatefulHighlighter> StateCache<H> {
    pub(crate) fn new(highlighter: H) -> Self {
        Self {
            highlighter,
            entries: Vec::new(),
            valid: 0,
            made_under: (0, 0),
        }
    }

    /// Drop every entry: the colours they carry are out of date.
    fn forget_all(&mut self) {
        self.entries.iter_mut().for_each(|e| *e = None);
        self.valid = 0;
    }
}

impl<H: StatefulHighlighter> HighlightEngine for StateCache<H> {
    fn check_made_under(&mut self) {
        let under = (
            crate::theme::current_thread_visuals_epoch(),
            self.highlighter.revision(),
        );
        if under != self.made_under {
            self.made_under = under;
            self.forget_all();
        }
    }

    fn follow(&mut self, splice: LineSplice) {
        let fresh = splice.new_end - splice.first;
        let old_end = splice.old_end.min(self.entries.len());
        let first = splice.first.min(old_end);
        self.entries
            .splice(first..old_end, std::iter::repeat_with(|| None).take(fresh));
        self.valid = self.valid.min(first);
    }

    fn line_count(&self) -> usize {
        self.entries.len()
    }

    fn reset(&mut self, lines: usize) {
        self.entries.clear();
        self.entries.resize_with(lines, || None);
        self.valid = 0;
    }

    fn highlight_through(&mut self, index: &LineIndex, upto: usize) -> Option<(usize, usize)> {
        let n = self.entries.len();
        let upto = upto.min(n.saturating_sub(1));
        let mut changed: Option<(usize, usize)> = None;
        let mut i = self.valid;
        while i < n && i <= upto {
            let reuse = match (&self.entries[i], i.checked_sub(1)) {
                (Some(entry), Some(prev)) => self.entries[prev]
                    .as_ref()
                    .is_some_and(|p| p.state_out == entry.state_in),
                (Some(entry), None) => entry.state_in == H::State::default(),
                (None, _) => false,
            };
            if !reuse {
                let state_in = match i.checked_sub(1).and_then(|p| self.entries[p].as_ref()) {
                    Some(prev) => prev.state_out.clone(),
                    None => H::State::default(),
                };
                let (spans, state_out) = self.highlighter.highlight_line(index.line(i), &state_in);
                let ordered = spans_in_order(&spans);
                self.entries[i] = Some(Entry {
                    state_in,
                    spans,
                    state_out,
                    ordered,
                });
                changed = Some(changed.map_or((i, i), |(a, _)| (a, i)));
            }
            i += 1;
            self.valid = i;
        }
        changed
    }

    fn spans_ordered(&self, i: usize) -> Option<(&[HighlightSpan], bool)> {
        if i >= self.valid {
            return None;
        }
        self.entries[i]
            .as_ref()
            .map(|e| (e.spans.as_slice(), e.ordered))
    }

    fn revision(&self) -> u64 {
        self.highlighter.revision()
    }

    fn adopt(&mut self, parked: Box<dyn HighlightEngine>) -> bool {
        if parked.revision() != self.highlighter.revision() {
            return false;
        }
        let Ok(parked) = parked.into_any().downcast::<Self>() else {
            return false;
        };
        let parked = *parked;
        self.entries = parked.entries;
        self.valid = parked.valid;
        self.made_under = parked.made_under;
        true
    }

    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self
    }
}
