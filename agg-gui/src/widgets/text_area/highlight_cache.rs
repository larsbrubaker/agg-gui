//! The per-source-line cache behind [`TextArea`]'s stateful highlighter
//! (`stateful_highlight.rs`, the public [`StatefulHighlighter`] trait).
//!
//! The text is split at `'\n'` into source lines. An edit is located by the
//! line index the word wrap keeps ([`LineIndex`], `line_index.rs`, moved by
//! each edit's changed bytes in `wrap_cache.rs`, which hands each edit's
//! [`LineSplice`] here): the lines before the first changed byte keep what
//! they had, the lines wholly inside the unchanged tail keep it too but only
//! *tentatively* (their text is the same, so their highlighting is right
//! exactly when they are entered with the same state as before), and the
//! lines in between are new.
//!
//! What is kept is small whatever the size of the file (`highlight_store.rs`):
//! the entry state of a line every few dozen lines (checkpoints), and spans
//! only for the lines in and near the view (the shown window), each with the
//! states it was entered with and left in. A line's spans are made again
//! from the checkpoint before it when it is shown again. So a walk to the
//! end of a 100 MB file keeps a few bytes per line of states, not the spans
//! of every line it walked, and makes spans for none of the lines it walks
//! past: those are carried to the state they leave alone
//! ([`StatefulHighlighter::next_state`]), and only a shown line is
//! highlighted.
//!
//! [`HighlightEngine::highlight_through`] walks forward from the first line not known to be
//! right, only as far as the caller asks (the last row painted, so a large file
//! is never highlighted past what is shown). A shown line entered with the
//! state it was cached with is reused without calling the highlighter; a
//! tentative checkpoint reached with the state it holds is passed over to
//! the next one whose lines are unchanged, as far as the view; any other
//! line is highlighted afresh. So an edit that leaves the state after its
//! line unchanged costs one `highlight_line` call in view, and a few dozen
//! below it, and typing `/*` re-highlights the lines below it only down to
//! the last painted row. The range of lines re-highlighted is returned so the
//! widget repaints every row whose colours may have changed (`band.rs`,
//! `plan_dirty_strip`).
//!
//! The trait is generic over its state; [`HighlightEngine`] erases that so the
//! widget holds a `Box<dyn HighlightEngine>`. When an area is rebuilt on the
//! same [`TextAreaHistory`](super::TextAreaHistory) the cache moves to the new
//! area with the line index ([`HighlightEngine::adopt`], `layout_park.rs`), so a
//! rebuild scrolled to the end of a long file does not highlight it again from
//! the top.

use std::any::Any;

use super::highlight_store::{
    Checkpoint, Checkpoints, Shown, ShownWindow, CHECKPOINT_BYTES, CHECKPOINT_LINES,
};
use super::line_index::{LineIndex, LineSplice};
use super::stateful_highlight::{HighlightSpan, StatefulHighlighter};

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
    /// Drop what the visuals or the highlighter's revision made out of date
    /// since it was made: every span when the visuals changed (spans carry
    /// resolved colours), everything when the revision did.
    fn check_made_under(&mut self);
    /// Follow an edit of the index's text.
    fn follow(&mut self, splice: LineSplice);
    /// How many source lines the cache covers; the caller re-sizes a cache
    /// that has not followed its index with [`reset`](Self::reset).
    fn line_count(&self) -> usize;
    /// Forget everything and cover `lines` source lines.
    fn reset(&mut self, lines: usize);
    /// Highlight forward through source line `view.1` of `text`, whose
    /// lines `index` holds, and keep the spans of lines `view.0..=view.1`
    /// (the lines shown) only. Returns the inclusive range of source lines
    /// highlighted afresh, whose colours may differ from what was last
    /// painted.
    fn highlight_through(
        &mut self,
        index: &LineIndex,
        text: &str,
        view: (usize, usize),
    ) -> Option<(usize, usize)>;
    /// Spans of source line `i`, relative to its start, when it is
    /// highlighted for the current text and shown; `None` otherwise.
    #[cfg(test)]
    fn spans(&self, i: usize) -> Option<&[HighlightSpan]> {
        self.spans_ordered(i).map(|(spans, _)| spans)
    }
    /// [`spans`](Self::spans) of line `i` and whether they are in order and
    /// apart (`spans_in_order`), worked out once as the line is highlighted.
    fn spans_ordered(&self, i: usize) -> Option<(&[HighlightSpan], bool)>;
    /// `(lines holding spans, checkpoints)` (tests: what the cache keeps
    /// stays small).
    #[cfg(test)]
    fn kept(&self) -> (usize, usize);
    /// The highlighter's [`StatefulHighlighter::revision`].
    fn revision(&self) -> u64;
    /// Take over the cache of `parked`, the cache of an area rebuilt on the
    /// same history, when it highlights the same way: a highlighter of the
    /// same type at the same revision. Returns whether it did.
    fn adopt(&mut self, parked: Box<dyn HighlightEngine>) -> bool;
    /// `self` as `Any`, for [`adopt`](Self::adopt).
    fn into_any(self: Box<Self>) -> Box<dyn Any>;
}

/// The cache for one [`StatefulHighlighter`]; see the module docs.
pub(crate) struct StateCache<H: StatefulHighlighter> {
    highlighter: H,
    /// Source lines covered.
    lines: usize,
    /// Lines `0..valid` are highlighted for the current text: their
    /// checkpoints and shown highlights are right.
    valid: usize,
    /// The state line `valid` is entered with, when known without a walk.
    frontier: Option<H::State>,
    checkpoints: Checkpoints<H::State>,
    shown: ShownWindow<H::State>,
    /// Visuals epoch and highlighter revision the cache was made under.
    made_under: (u64, u64),
    /// The visuals changed: the next pass reports the shown lines as
    /// recoloured.
    recolour: bool,
}

impl<H: StatefulHighlighter> StateCache<H> {
    pub(crate) fn new(highlighter: H) -> Self {
        Self {
            highlighter,
            lines: 0,
            valid: 0,
            frontier: None,
            checkpoints: Checkpoints::default(),
            shown: ShownWindow::default(),
            made_under: (0, 0),
            recolour: false,
        }
    }

    /// Carry `line` entered in `state_in` to the state it leaves: highlighted,
    /// its highlight kept, when it is shown; else its state only, with no
    /// spans made ([`StatefulHighlighter::next_state`]).
    fn highlight_line(&mut self, i: usize, line: &str, state_in: H::State) -> H::State {
        if !self.shown.contains(i) {
            return self.highlighter.next_state(line, &state_in);
        }
        let (spans, state_out) = self.highlighter.highlight_line(line, &state_in);
        let ordered = spans_in_order(&spans);
        self.shown.put(
            i,
            Shown {
                state_in,
                state_out: state_out.clone(),
                spans,
                ordered,
            },
        );
        state_out
    }

    /// The state line `line` (at most `valid`) is entered with: from the
    /// frontier or a shown line when they know it, else walked from the
    /// checkpoint before it, keeping the shown highlights it passes.
    fn state_at(&mut self, index: &LineIndex, text: &str, line: usize) -> H::State {
        if line == self.valid {
            if let Some(s) = &self.frontier {
                return s.clone();
            }
        }
        // A shown line before `valid` is highlighted for the current text.
        if let Some(e) = self.shown.get(line).filter(|_| line < self.valid) {
            return e.state_in.clone();
        }
        if let Some(e) = line.checked_sub(1).and_then(|p| self.shown.get(p)) {
            return e.state_out.clone();
        }
        let (from, mut state) = match self.checkpoints.at_or_before(line) {
            Some(c) => (c.line, c.state.clone()),
            None => (0, H::State::default()),
        };
        let mut ranges = index.line_ranges_from(from);
        for i in from..line {
            let range = ranges.next();
            state = match self.shown.get(i).filter(|e| e.state_in == state) {
                Some(e) => e.state_out.clone(),
                None => {
                    let text = range.and_then(|(a, b)| text.get(a..b)).unwrap_or("");
                    self.highlight_line(i, text, state)
                }
            };
        }
        state
    }

    /// Give every shown line already highlighted for the current text (before
    /// `valid`) its spans, made again from the state it is entered with.
    fn fill_shown(&mut self, index: &LineIndex, text: &str) {
        let (first, end) = self.shown.lines();
        let end = end.min(self.valid);
        let Some(missing) = (first..end).find(|&i| self.shown.get(i).is_none()) else {
            return;
        };
        let mut state = self.state_at(index, text, missing);
        let mut ranges = index.line_ranges_from(missing);
        for i in missing..end {
            let range = ranges.next();
            state = match self.shown.get(i).filter(|e| e.state_in == state) {
                Some(e) => e.state_out.clone(),
                None => {
                    let text = range.and_then(|(a, b)| text.get(a..b)).unwrap_or("");
                    self.highlight_line(i, text, state)
                }
            };
        }
    }

    /// Walk on from `valid` through line `upto`; see the module docs.
    fn walk(&mut self, index: &LineIndex, text: &str, upto: usize) -> Option<(usize, usize)> {
        let mut i = self.valid;
        if i > upto || i >= self.lines {
            return None;
        }
        let mut state = match self.frontier.take() {
            Some(s) => s,
            None => self.state_at(index, text, i),
        };
        let mut changed: Option<(usize, usize)> = None;
        let shown_first = self.shown.lines().0;
        // The next checkpoint, and how far the walk is past the one before.
        let mut k = self.checkpoints.first_at_or_after(i);
        let since = |cps: &Checkpoints<H::State>, k: usize, i: usize| {
            let prev = k.checked_sub(1).map_or(0, |p| cps.0[p].line);
            (i - prev, index.line_start(i) - index.line_start(prev))
        };
        let (mut lines_since, mut bytes_since) = since(&self.checkpoints, k, i);
        let mut ranges = index.line_ranges_from(i);
        while i <= upto && i < self.lines {
            if self.checkpoints.0.get(k).is_some_and(|c| c.line == i) {
                if self.checkpoints.0[k].state == state {
                    // Reached with the state it holds: the clean checkpoints
                    // after it hold theirs too, up to the shown lines.
                    let mut leapt = false;
                    while let Some(next) = self.checkpoints.0.get(k + 1) {
                        if !next.clean || next.line > shown_first {
                            break;
                        }
                        i = next.line;
                        state = next.state.clone();
                        k += 1;
                        leapt = true;
                    }
                    if leapt {
                        self.valid = i;
                        ranges = index.line_ranges_from(i);
                        continue;
                    }
                } else {
                    self.checkpoints.0[k].state = state.clone();
                    // The next checkpoint was walked from the state this one
                    // held, so it is no longer known to follow from it.
                    if let Some(next) = self.checkpoints.0.get_mut(k + 1) {
                        next.clean = false;
                    }
                }
                self.checkpoints.0[k].clean = true;
                k += 1;
                (lines_since, bytes_since) = (0, 0);
            } else if lines_since >= CHECKPOINT_LINES || bytes_since >= CHECKPOINT_BYTES {
                // The next checkpoint was walked from the one before this.
                if let Some(next) = self.checkpoints.0.get_mut(k) {
                    next.clean = false;
                }
                self.checkpoints.0.insert(
                    k,
                    Checkpoint {
                        line: i,
                        state: state.clone(),
                        clean: true,
                    },
                );
                k += 1;
                (lines_since, bytes_since) = (0, 0);
            }
            let range = ranges.next();
            state = match self.shown.get(i).filter(|e| e.state_in == state) {
                Some(e) => e.state_out.clone(),
                None => {
                    let line = range.and_then(|(a, b)| text.get(a..b)).unwrap_or("");
                    changed = Some(changed.map_or((i, i), |(a, _)| (a, i)));
                    self.highlight_line(i, line, state)
                }
            };
            lines_since += 1;
            bytes_since += range.map_or(0, |(a, b)| b - a + 1);
            i += 1;
            self.valid = i;
        }
        self.frontier = Some(state);
        changed
    }
}

impl<H: StatefulHighlighter> HighlightEngine for StateCache<H> {
    fn check_made_under(&mut self) {
        let under = (
            crate::theme::current_thread_visuals_epoch(),
            self.highlighter.revision(),
        );
        if under == self.made_under {
            return;
        }
        if under.1 != self.made_under.1 {
            // The highlighter highlights differently: states too.
            self.reset(self.lines);
        } else {
            // Only colours changed; the states stand.
            self.shown.clear();
            self.recolour = true;
        }
        self.made_under = under;
    }

    fn follow(&mut self, splice: LineSplice) {
        let old_end = splice.old_end.min(self.lines);
        let first = splice.first.min(old_end);
        let added = splice.new_end.saturating_sub(splice.first);
        self.lines = self.lines - (old_end - first) + added;
        if first < self.valid {
            // Line `first` is entered as before: what it was entered with
            // is the frontier now.
            self.frontier = self
                .shown
                .get(first)
                .map(|e| e.state_in.clone())
                .or_else(|| self.checkpoints.state_at(first).cloned());
            self.valid = first;
        }
        let splice = LineSplice {
            first,
            old_end,
            new_end: first + added,
        };
        self.checkpoints.follow(splice);
        self.shown.follow(splice);
    }

    fn line_count(&self) -> usize {
        self.lines
    }

    fn reset(&mut self, lines: usize) {
        self.lines = lines;
        self.valid = 0;
        self.frontier = None;
        self.checkpoints = Checkpoints::default();
        self.shown = ShownWindow::default();
        self.recolour = false;
    }

    fn highlight_through(
        &mut self,
        index: &LineIndex,
        text: &str,
        view: (usize, usize),
    ) -> Option<(usize, usize)> {
        if self.lines == 0 {
            return None;
        }
        let last = view.1.min(self.lines - 1);
        let first = view.0.min(last);
        self.shown.set(first, last);
        if self.checkpoints.0.is_empty() {
            self.checkpoints.0.push(Checkpoint {
                line: 0,
                state: H::State::default(),
                clean: true,
            });
        }
        self.fill_shown(index, text);
        let changed = self.walk(index, text, last);
        if std::mem::take(&mut self.recolour) {
            let (a, b) = changed.unwrap_or((first, last));
            return Some((a.min(first), b.max(last)));
        }
        changed
    }

    fn spans_ordered(&self, i: usize) -> Option<(&[HighlightSpan], bool)> {
        if i >= self.valid {
            return None;
        }
        self.shown.get(i).map(|e| (e.spans.as_slice(), e.ordered))
    }

    #[cfg(test)]
    fn kept(&self) -> (usize, usize) {
        (self.shown.kept(), self.checkpoints.0.len())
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
        self.lines = parked.lines;
        self.valid = parked.valid;
        self.frontier = parked.frontier;
        self.checkpoints = parked.checkpoints;
        self.shown = parked.shown;
        self.made_under = parked.made_under;
        self.recolour = parked.recolour;
        true
    }

    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self
    }
}
