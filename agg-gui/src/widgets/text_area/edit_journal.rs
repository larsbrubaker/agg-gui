//! [`EditJournal`]: the recent changes of a [`TextArea`](super::TextArea)'s
//! buffer as byte spans, keyed by the buffer's content epoch
//! ([`TextEditState::epoch`](crate::widgets::text_field_core::TextEditState::epoch)),
//! so the line index (`line_index.rs`) and the word wrap (`wrap_cache.rs`)
//! follow an edit by the bytes it changed instead of comparing the whole text
//! with a copy of it.
//!
//! The undo history's [`Baseline`](super::undo_baseline::Baseline) writes it:
//! every time the baseline moves from the text at one epoch to the text at
//! another along edits it knows (the edit funnels' recorded edits, undo and
//! redo, an outside change found when the history catches up, a caret-only
//! epoch move), it records `(from, to, spans)`. An input-method composition,
//! which the history never records, writes its own entries (`ime.rs`). A
//! text set from scratch (`set_text`, clearing the history, a reload) writes
//! none, so the chain breaks there and the index is built afresh, as it is
//! for a write from outside the area the history has not caught up with yet.
//!
//! Every entry is a true statement about two texts of the buffer, so a reader
//! at epoch `a` that finds a chain of entries from `a` to the epoch now may
//! apply their spans in order. Only the last [`MAX_ENTRIES`] entries and
//! [`MAX_SPANS`] spans are kept: a reader further behind than that rebuilds.
//!
//! An entry of one span keeps the text it took out, when short (up to
//! [`MAX_REMOVED`] bytes): with it the word wrap can read the rows it
//! replaced as they were and repaint only the rows whose text changed
//! (`wrap_cache.rs`, `band.rs`). Without it, a row the edit touched counts
//! as changed.

use std::collections::VecDeque;

/// One replacement: at byte `.0`, `.1` bytes were taken out and `.2` bytes
/// put in their place.
pub(super) type Span = (usize, usize, usize);

/// Entries the journal keeps at most.
const MAX_ENTRIES: usize = 128;
/// Spans the journal keeps at most (an indent of many lines is a span per line).
const MAX_SPANS: usize = 1 << 16;
/// Bytes of removed text an entry keeps at most.
const MAX_REMOVED: usize = 4096;

/// `spans` turned the text at epoch `from` into the text at epoch `to`;
/// `removed` is the text the one span took out, when kept.
struct Entry {
    from: u64,
    to: u64,
    spans: Vec<Span>,
    removed: Option<String>,
}

/// What a chain of entries did ([`EditJournal::chain`]).
pub(super) struct Chain {
    /// The spans, in order.
    pub(super) spans: Vec<Span>,
    /// The text taken out, when the chain changed the text by one span whose
    /// removed text was kept.
    pub(super) removed: Option<String>,
}

/// See the module header.
#[derive(Default)]
pub(super) struct EditJournal {
    entries: VecDeque<Entry>,
    spans: usize,
}

impl EditJournal {
    /// Record that `spans`, applied in order, turned the text at epoch `from`
    /// into the text at epoch `to` (no spans: the texts are the same).
    /// `removed` is what a lone span took out, if the caller has it.
    pub(super) fn push(&mut self, from: u64, to: u64, spans: Vec<Span>, removed: Option<&str>) {
        if from == to {
            return;
        }
        let removed = match (&spans[..], removed) {
            ([(_, len, _)], Some(text)) if text.len() == *len && *len <= MAX_REMOVED => {
                Some(text.to_string())
            }
            _ => None,
        };
        self.spans += spans.len();
        self.entries.push_back(Entry {
            from,
            to,
            spans,
            removed,
        });
        while self.entries.len() > MAX_ENTRIES || (self.spans > MAX_SPANS && self.entries.len() > 1)
        {
            if let Some(old) = self.entries.pop_front() {
                self.spans -= old.spans.len();
            }
        }
    }

    /// The spans that turn the text at epoch `from` into the text at epoch
    /// `to`, in order, when the journal holds a chain of entries between
    /// them.
    pub(super) fn chain(&self, from: u64, to: u64) -> Option<Chain> {
        let mut spans = Vec::new();
        let mut removed: Option<&str> = None;
        let mut at = from;
        for entry in &self.entries {
            if at == to {
                break;
            }
            if entry.from == at {
                if !entry.spans.is_empty() {
                    removed = entry.removed.as_deref().filter(|_| spans.is_empty());
                }
                spans.extend_from_slice(&entry.spans);
                at = entry.to;
            }
        }
        let removed = removed.filter(|_| spans.len() == 1).map(str::to_string);
        (at == to).then_some(Chain { spans, removed })
    }
}

/// The one span covering `spans` applied in order: old bytes `.0...1` became
/// new bytes `.0...2`, and the bytes around them are unchanged (moved by the
/// change in length after it). `None` when no span changed anything.
pub(super) fn cover(spans: &[Span]) -> Option<(usize, usize, usize)> {
    let mut out: Option<(usize, usize, usize)> = None;
    for &(at, removed, inserted) in spans {
        if removed == 0 && inserted == 0 {
            continue;
        }
        let (a2, o2, n2) = (at, at + removed, at + inserted);
        out = Some(match out {
            None => (a2, o2, n2),
            Some((a, oe, ne)) => {
                // The middle text's bytes from `tail` on are past both
                // changes: old bytes moved by the first, kept by the second.
                let tail = ne.max(o2);
                let old_end = tail as isize - (ne as isize - oe as isize);
                let new_end = tail as isize + (n2 as isize - o2 as isize);
                (a.min(a2), old_end.max(0) as usize, new_end.max(0) as usize)
            }
        });
    }
    out
}
