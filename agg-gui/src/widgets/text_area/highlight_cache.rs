//! The per-source-line cache behind [`TextArea`]'s stateful highlighter
//! (`stateful_highlight.rs`, the public [`StatefulHighlighter`] trait).
//!
//! The text is split at `'\n'` into source lines; each line keeps the state it
//! was entered with, its spans and the state it leaves. An edit is located by
//! the line index the word wrap keeps ([`LineIndex`], `line_index.rs`, moved
//! by each edit's changed bytes in `wrap_cache.rs`, which hands each edit's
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

use super::line_index::{LineIndex, LineSplice};
use super::stateful_highlight::{HighlightSpan, StatefulHighlighter};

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
    /// Highlight forward through source line `upto` of `text`, whose lines
    /// `index` holds. Returns the inclusive range of source lines highlighted
    /// afresh, whose colours may differ from what was last painted.
    fn highlight_through(
        &mut self,
        index: &LineIndex,
        text: &str,
        upto: usize,
    ) -> Option<(usize, usize)>;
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

    fn highlight_through(
        &mut self,
        index: &LineIndex,
        text: &str,
        upto: usize,
    ) -> Option<(usize, usize)> {
        let n = self.entries.len();
        let upto = upto.min(n.saturating_sub(1));
        let mut changed: Option<(usize, usize)> = None;
        let mut i = self.valid;
        // The lines' byte ranges, walked in order from the first one looked
        // at (a step each, not a search each).
        let mut ranges = index.line_ranges_from(i);
        while i < n && i <= upto {
            let range = ranges.next();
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
                let line = range
                    .and_then(|(start, end)| text.get(start..end))
                    .unwrap_or("");
                let (spans, state_out) = self.highlighter.highlight_line(line, &state_in);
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
