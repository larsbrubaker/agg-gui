//! What the stateful highlighter's cache (`highlight_cache.rs`) keeps of a
//! text, so a 100 MB file costs a few bytes a line or less rather than every
//! line's spans:
//!
//! - [`Checkpoints`]: the state a source line is entered with, every
//!   [`CHECKPOINT_LINES`] lines (or [`CHECKPOINT_BYTES`] bytes, for long
//!   lines) of the lines highlighted so far. The state of any line between
//!   two of them is the walk of the highlighter from the one before it, at
//!   most that many lines. A checkpoint past the highlighted lines is
//!   *tentative*: it holds the state its line had before an edit above it,
//!   and [`Checkpoint::clean`] says whether the lines between it and the one
//!   before are unchanged since; a walk that reaches a checkpoint with the
//!   state it holds leaps over every clean one after it.
//! - [`ShownWindow`]: the spans of the lines in and near the view, with the
//!   states each was entered with and left in, so painting them reads spans
//!   and an edit that leaves a line's entry state as it was reuses them.
//!
//! Both follow every edit of the text by its [`LineSplice`]: the lines an
//! edit replaced lose what they kept, and the lines after it move with it.

use super::line_index::LineSplice;
use super::stateful_highlight::HighlightSpan;

/// Lines between checkpoints at most.
pub(super) const CHECKPOINT_LINES: usize = 64;
/// Bytes between checkpoints at most (a checkpoint every line of a file of
/// megabyte lines).
pub(super) const CHECKPOINT_BYTES: usize = 32 * 1024;

/// The state source line `line` is entered with; see the module header.
pub(super) struct Checkpoint<S> {
    pub(super) line: usize,
    pub(super) state: S,
    /// The lines from the checkpoint before this one up to this one are
    /// unchanged since `state` was walked from that checkpoint's state.
    pub(super) clean: bool,
}

/// The checkpoints of a text, in line order; see the module header.
pub(super) struct Checkpoints<S>(pub(super) Vec<Checkpoint<S>>);

impl<S> Default for Checkpoints<S> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<S: Clone + PartialEq> Checkpoints<S> {
    /// The index of the first checkpoint at or past `line`.
    pub(super) fn first_at_or_after(&self, line: usize) -> usize {
        self.0.partition_point(|c| c.line < line)
    }

    /// The last checkpoint at or before `line`.
    pub(super) fn at_or_before(&self, line: usize) -> Option<&Checkpoint<S>> {
        let k = self.0.partition_point(|c| c.line <= line);
        k.checked_sub(1).map(|k| &self.0[k])
    }

    /// The state of the checkpoint exactly at `line`, if there is one.
    pub(super) fn state_at(&self, line: usize) -> Option<&S> {
        self.at_or_before(line)
            .filter(|c| c.line == line)
            .map(|c| &c.state)
    }

    /// Follow an edit: checkpoints inside the lines it replaced go, those
    /// after it move, and the first of those is no longer clean.
    pub(super) fn follow(&mut self, splice: LineSplice) {
        let LineSplice {
            first,
            old_end,
            new_end,
        } = splice;
        let a = self.0.partition_point(|c| c.line <= first);
        let b = self.0.partition_point(|c| c.line < old_end).max(a);
        self.0.drain(a..b);
        for c in &mut self.0[a..] {
            c.line = c.line - old_end + new_end;
        }
        if let Some(c) = self.0.get_mut(a) {
            c.clean = false;
        }
    }
}

/// One shown line's highlight: the state it was entered with and leaves,
/// and its spans.
pub(super) struct Shown<S> {
    pub(super) state_in: S,
    pub(super) state_out: S,
    pub(super) spans: Vec<HighlightSpan>,
    /// The spans are in order and apart (`spans_in_order`).
    pub(super) ordered: bool,
}

/// The highlights of the source lines `first..first + entries.len()`; see the
/// module header. A `None` entry is a line not highlighted since it came
/// into the window or an edit replaced it.
pub(super) struct ShownWindow<S> {
    first: usize,
    entries: Vec<Option<Shown<S>>>,
}

impl<S> Default for ShownWindow<S> {
    fn default() -> Self {
        Self {
            first: 0,
            entries: Vec::new(),
        }
    }
}

/// The most lines an edit inside the window may add before the window keeps
/// only the lines above it (the rest are made again as they are shown).
const MAX_GAP: usize = 4096;

impl<S> ShownWindow<S> {
    /// Whether `line` is in the window.
    pub(super) fn contains(&self, line: usize) -> bool {
        line >= self.first && line - self.first < self.entries.len()
    }

    /// The highlight of `line`, when it is in the window and has one.
    pub(super) fn get(&self, line: usize) -> Option<&Shown<S>> {
        let k = line.checked_sub(self.first)?;
        self.entries.get(k)?.as_ref()
    }

    /// Keep `shown` as the highlight of `line`, when it is in the window.
    pub(super) fn put(&mut self, line: usize, shown: Shown<S>) {
        if let Some(slot) = line
            .checked_sub(self.first)
            .and_then(|k| self.entries.get_mut(k))
        {
            *slot = Some(shown);
        }
    }

    /// The window's lines, `(first, end)` with `end` exclusive.
    pub(super) fn lines(&self) -> (usize, usize) {
        (self.first, self.first + self.entries.len())
    }

    /// Lines holding spans (tests: the cache keeps spans only near the view).
    #[cfg(test)]
    pub(super) fn kept(&self) -> usize {
        self.entries.iter().filter(|e| e.is_some()).count()
    }

    /// Make the window lines `first..=last`, keeping the highlights of the
    /// lines it had among them.
    pub(super) fn set(&mut self, first: usize, last: usize) {
        let len = last + 1 - first;
        if self.first == first && self.entries.len() == len {
            return;
        }
        let old_first = self.first;
        let old = std::mem::take(&mut self.entries);
        let mut entries = Vec::with_capacity(len);
        entries.resize_with(len, || None);
        for (k, entry) in old.into_iter().enumerate() {
            let line = old_first + k;
            if let Some(slot) = line.checked_sub(first).and_then(|i| entries.get_mut(i)) {
                *slot = entry;
            }
        }
        self.first = first;
        self.entries = entries;
    }

    /// Forget every highlight, keeping the window.
    pub(super) fn clear(&mut self) {
        self.entries.iter_mut().for_each(|e| *e = None);
    }

    /// Follow an edit: the lines it replaced lose their highlights, the
    /// lines after it move with it.
    pub(super) fn follow(&mut self, splice: LineSplice) {
        let LineSplice {
            first,
            old_end,
            new_end,
        } = splice;
        let (w_first, w_end) = self.lines();
        if w_end <= first || self.entries.is_empty() {
            return;
        }
        if old_end <= w_first {
            self.first = w_first - old_end + new_end;
            return;
        }
        // The edit meets the window: lines before `first` stay where they
        // are, then the edit's new lines (empty), then the lines after it.
        let before = first.saturating_sub(w_first).min(self.entries.len());
        let after_from = old_end.saturating_sub(w_first).min(self.entries.len());
        let added = new_end - first;
        let mut entries = std::mem::take(&mut self.entries);
        let tail: Vec<Option<Shown<S>>> = entries.drain(after_from..).collect();
        entries.truncate(before);
        self.first = w_first.min(first);
        if added <= MAX_GAP {
            entries.resize_with(entries.len() + added, || None);
            entries.extend(tail);
        }
        self.entries = entries;
    }
}
