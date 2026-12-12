//! The incremental word wrap behind [`TextArea`](super::TextArea)'s rows:
//! after an edit, only the source lines the edit touched are wrapped again,
//! so a keystroke in a 100k-line file costs one line's wrap rather than the
//! file's, and no copy of the text is kept to find what changed.
//!
//! Each source line (paragraph) wraps on its own (`wrap.rs`,
//! [`wrap_paragraph`]), so the rows of an unchanged line depend only on its
//! text. The rows live in the line index (`line_index.rs`), as byte ranges of
//! their lines (`line_tree.rs`), so the rows of the lines after an edit do
//! not move in memory or change at all. The edit is located by the bytes it
//! changed, which the undo history's edit journal reports from epoch to
//! epoch of the buffer (`edit_journal.rs`): their covering span names the
//! old source lines that became new ones, and those are re-wrapped and
//! replaced. An edit inside one long line narrows that further to the rows
//! around the edit (`wrap_resume.rs`), so a keystroke in a megabyte line
//! re-makes a few rows. A change the journal cannot account for (a write
//! from outside the area the history has not caught up with, text set from
//! scratch, another buffer) indexes and wraps the text afresh.
//!
//! A whole-text wrap (the text indexed afresh, or every line wrapped again)
//! and the lines a large paste brings in wrap only what is cheap and exact,
//! and estimate the rest, which the area wraps when it comes into view
//! (`lazy_wrap.rs`); the lines an edit touched are always wrapped.
//!
//! A change of wrap width, font or font size wraps every line again. The
//! index is shared ([`WrapCache::shared_index`]): the stateful highlighter
//! (`highlight_cache.rs`) reads its lines and is handed each edit's
//! [`LineSplice`], the area's history handle answers line and caret queries
//! from it (`line_query.rs`), and a scroll watch answers row queries from it
//! (`scroll.rs`). The result is always the rows a whole wrap of the new text
//! makes (`incremental_wrap_tests.rs` checks that after random edits).

use std::cell::{Ref, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use super::band::{diff_row_range, RowEdit};
use super::edit_journal::{cover, Chain, EditJournal};
use super::lazy_wrap::{wrap_lazily, Estimator};
use super::line_index::{LineIndex, LineSplice};
use super::line_tree::{estimated_row, LineRows, Row};
use super::row_pens::shapes_by_window;
use super::wrap::{line_rows, wrap_paragraph};
use super::wrap_resume::{rewrap_from_edit, EditedParagraph, LONG_PARAGRAPH};
use crate::text::{with_pen_shaper, Font, PenRun, PenShaper};

/// What the rows were wrapped for: a change of any of these re-wraps all.
#[derive(Clone, Copy, PartialEq, Eq)]
struct WrapKey {
    max_width_bits: u64,
    font_size_bits: u64,
    font_id: u64,
    /// Tabular digits change advances but not the font's shaping identity.
    tabular_digits: bool,
    /// The thread's typography settings (letter spacing, width) change
    /// every advance; a rebuilt area must not take over rows wrapped under
    /// other settings (`layout_park.rs`).
    typography_epoch: u64,
}

/// How [`WrapCache::update`] changed the rows.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum WrapUpdate {
    /// The text and the wrap are as last time; the rows are untouched.
    Unchanged,
    /// Every row was wrapped from scratch.
    Rebuilt,
    /// An edit re-wrapped some source lines. The range is
    /// [`diff_row_range`]'s over the rows: `(first, last, count_changed)`
    /// in new row indices, `None` when the rows render as before.
    Spliced(Option<(usize, usize, bool)>),
}

/// Which rows an edit replaced: old rows `lo..old_hi` became new rows
/// `lo..new_hi`, and the rows after them are the old rows from `old_hi` on
/// (test introspection: a keystroke in a long line must replace a few rows).
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RowSplice {
    pub(super) lo: usize,
    pub(super) old_hi: usize,
    pub(super) new_hi: usize,
}

/// What the text to wrap is: its bytes, the buffer it is (by address) and
/// the buffer's content epoch, and the journal of the buffer's edits.
pub(super) struct WrapSource<'a> {
    pub(super) text: &'a str,
    pub(super) buffer: usize,
    pub(super) epoch: u64,
    pub(super) journal: Option<&'a EditJournal>,
}

/// The source-line index with the rows, and the wrap key they were made
/// for; see the module header.
#[derive(Default)]
pub(super) struct WrapCache {
    index: Rc<RefCell<LineIndex>>,
    key: Option<WrapKey>,
    /// The buffer the index holds the text of, by address.
    buffer: usize,
    /// The rows the last [`update`](WrapCache::update) re-wrapped, when it
    /// spliced (tests).
    #[cfg(test)]
    row_splice: Option<RowSplice>,
    /// Pen positions of the paragraph being wrapped, reused between lines.
    scratch: PenRun,
    /// The width and font size the rows were last wrapped at, for the lines
    /// wrapped later (`lazy_wrap.rs`).
    wrapped_at: Option<(f64, f64)>,
    /// Source lines wrapped so far (test introspection: a keystroke must
    /// wrap the lines it touched, not the file).
    #[cfg(test)]
    pub(super) paragraphs_wrapped: u64,
    /// Rows re-made from an edit inside a long line (test introspection: a
    /// keystroke there must re-make a few rows, not the line's).
    #[cfg(test)]
    pub(super) rows_resumed: u64,
}

/// An edit inside one long line, re-wrapped from its old rows
/// (`wrap_resume.rs`): old rows `first..old_end` of the line became `count`
/// new rows.
#[derive(Clone, Copy)]
struct Resumed {
    first: usize,
    old_end: usize,
    count: usize,
}

/// Wrap `para` at `max_width` into the rows a line entry keeps.
fn wrap_line(
    para: &str,
    max_width: f64,
    shaper: &mut PenShaper,
    scratch: &mut PenRun,
) -> Option<Box<LineRows>> {
    let mut rows = Vec::new();
    wrap_paragraph(para, max_width, shaper, scratch, &mut rows);
    line_rows(para, rows)
}

impl WrapCache {
    /// The source lines and rows of the text last wrapped.
    pub(super) fn index(&self) -> Ref<'_, LineIndex> {
        self.index.borrow()
    }

    /// The index, for a reader that outlives no edit of it: the history
    /// handle's line queries (`line_query.rs`) and a scroll watch's row
    /// queries (`scroll.rs`), which check its epoch.
    pub(super) fn shared_index(&self) -> Weak<RefCell<LineIndex>> {
        Rc::downgrade(&self.index)
    }

    /// The width and font size the rows were last wrapped at (`None` before
    /// the first wrap).
    pub(super) fn wrapped_at(&self) -> Option<(f64, f64)> {
        self.wrapped_at
    }

    /// The pen positions reused between lines, for a wrap outside
    /// [`update`](Self::update) (`lazy_wrap.rs`).
    pub(super) fn scratch_mut(&mut self) -> &mut PenRun {
        &mut self.scratch
    }

    /// The rows the last update replaced, if it spliced rather than leaving
    /// the rows as they were or wrapping them all.
    #[cfg(test)]
    pub(super) fn row_splice(&self) -> Option<RowSplice> {
        self.row_splice
    }

    /// Bring the rows up to `source` wrapped at `max_width`. Also returns
    /// which source lines the text changed in since the last update, for the
    /// stateful highlighter's cache (all of them when the index is built).
    pub(super) fn update(
        &mut self,
        font: &Arc<Font>,
        source: &WrapSource<'_>,
        font_size: f64,
        max_width: f64,
    ) -> (WrapUpdate, Option<LineSplice>) {
        let key = WrapKey {
            max_width_bits: max_width.to_bits(),
            font_size_bits: font_size.to_bits(),
            font_id: font.shape_id(),
            tabular_digits: font.tabular_digits(),
            typography_epoch: crate::font_settings::current_thread_typography_epoch(),
        };
        #[cfg(test)]
        {
            self.row_splice = None;
        }
        let index_rc = Rc::clone(&self.index);
        let mut index = index_rc.borrow_mut();
        let text = source.text;
        // The edits from the indexed text to `text`, when they are known.
        let chain = match index.epoch() {
            _ if !index.is_built() || self.buffer != source.buffer => None,
            Some(e) if e == source.epoch => Some(Chain {
                spans: Vec::new(),
                removed: None,
            }),
            Some(e) => source.journal.and_then(|j| j.chain(e, source.epoch)),
            None => None,
        };
        let span = chain.as_ref().map(|c| cover(&c.spans));
        let removed = chain.and_then(|c| c.removed);
        let rewrap_all = self.key != Some(key);
        self.key = Some(key);
        self.buffer = source.buffer;
        self.wrapped_at = Some((max_width, font_size));
        let scratch = &mut self.scratch;
        #[cfg(test)]
        let mut counts = (0u64, 0u64);
        let result = with_pen_shaper(font, font_size, |shaper| {
            // A whole-text wrap wraps what is cheap and estimates the rest
            // (`lazy_wrap.rs`).
            let mut estimator = Estimator::default();
            let mut wrap = |_: usize, para: &str, _: bool| {
                #[cfg(test)]
                {
                    counts.0 += 1;
                }
                wrap_lazily(para, max_width, shaper, scratch, &mut estimator)
            };
            match span {
                // The text is the indexed one.
                Some(None) if index.text_len() == text.len() => {
                    if rewrap_all {
                        index.rewrap_all(text, &mut wrap);
                        (WrapUpdate::Rebuilt, None)
                    } else {
                        (WrapUpdate::Unchanged, None)
                    }
                }
                // An edit, and a new wrap: the lines follow the edit, then
                // every line is wrapped again.
                Some(Some(span)) if rewrap_all => {
                    let old = index.line_count();
                    let splice =
                        index.apply_span(text, span, &mut |_, _, _| None, &mut |_, _, _| None);
                    index.rewrap_all(text, &mut wrap);
                    let splice = splice.unwrap_or(LineSplice {
                        first: 0,
                        old_end: old,
                        new_end: index.line_count(),
                    });
                    (WrapUpdate::Rebuilt, Some(splice))
                }
                Some(Some(span)) => {
                    let edit = RowEdit {
                        text,
                        span,
                        removed: removed.as_deref(),
                    };
                    let done = splice_edit(&mut index, &edit, max_width, shaper, scratch);
                    #[cfg(test)]
                    {
                        self.row_splice =
                            done.rows
                                .map(|(lo, old_hi, new_hi)| RowSplice { lo, old_hi, new_hi });
                        if let Some(s) = done.lines {
                            counts.0 += (s.new_end - s.first) as u64;
                        }
                        counts.1 += done.resumed_rows as u64;
                    }
                    (done.update, done.lines)
                }
                // Not known: index and wrap the text afresh.
                _ => {
                    let old = index.line_count();
                    index.reset_with(text, &mut wrap);
                    let splice = LineSplice {
                        first: 0,
                        old_end: old,
                        new_end: index.line_count(),
                    };
                    (WrapUpdate::Rebuilt, Some(splice))
                }
            }
        });
        index.set_epoch(source.epoch);
        #[cfg(test)]
        {
            self.paragraphs_wrapped += counts.0;
            self.rows_resumed += counts.1;
        }
        result
    }
}

/// Bytes an edit puts in from which the lines it brings in, other than the
/// edited one, are estimated rather than wrapped (`lazy_wrap.rs`).
const LAZY_PASTE: usize = 64 * 1024;

/// What [`splice_edit`] did.
struct Spliced {
    /// How the rows changed.
    update: WrapUpdate,
    /// Which source lines changed.
    lines: Option<LineSplice>,
    /// Rows re-made from the edit inside a long line (`wrap_resume.rs`).
    #[cfg_attr(not(test), allow(dead_code))]
    resumed_rows: usize,
    /// The rows replaced, `(lo, old_hi, new_hi)` (see [`RowSplice`]).
    #[cfg_attr(not(test), allow(dead_code))]
    rows: Option<(usize, usize, usize)>,
}

/// Re-wrap the lines an edit touched (`edit`: old bytes `span.0..span.1`
/// became `span.0..span.2` of the new text), returning how the rows changed,
/// which lines did, and how many rows were re-made from the edit inside a
/// long line.
fn splice_edit(
    index: &mut LineIndex,
    edit: &RowEdit<'_>,
    max_width: f64,
    shaper: &mut PenShaper,
    scratch: &mut PenRun,
) -> Spliced {
    let (text, span) = (edit.text, edit.span);
    let (a, old_end, new_end) = span;
    let old_lines = index.line_count();
    let first = index.line_of(a);
    let last = index.line_of(old_end);
    let lo = index.line_start(first);
    let row_lo = index.first_row_of_line(first);
    let row_hi = index.first_row_of_line(last + 1);
    let delta = new_end as isize - old_end as isize;
    // One line edited within itself: it may re-wrap from the edit
    // (`wrap_resume.rs`) or carry its pen checkpoints over the edit
    // (`row_pens.rs`), from its old rows.
    let in_line = first == last && !text.get(a..new_end).unwrap_or("\n").contains('\n');
    let old_line: Option<Box<LineRows>> = if in_line {
        index.take_rows(first)
    } else {
        None
    };
    // The old rows' byte ranges, for the repaint range: those of the touched
    // lines, or, when the edit re-wraps a long line from the edit, those it
    // re-makes (filled in by the wrap below).
    let mut old_ranges: Vec<(usize, usize)> = match &old_line {
        Some(_) => Vec::new(),
        None => line_row_ranges(index, first, last + 1),
    };
    let rel = (a - lo, old_end - lo, new_end - lo);
    let mut resumed: Option<Resumed> = None;
    let mut resumed_rows = 0;
    let splice = {
        let mut old_line = old_line;
        let old_ranges = &mut old_ranges;
        // The edit's wrap and a rebuild's (when the span does not describe
        // the text) share the shaper, one call at a time.
        let tools = RefCell::new((&mut *shaper, &mut *scratch));
        let mut estimator = Estimator::default();
        let large = new_end - a >= LAZY_PASTE;
        let mut wrap = |start: usize, para: &str, _: bool| -> Option<Box<LineRows>> {
            let mut tools = tools.borrow_mut();
            let (shaper, scratch) = &mut *tools;
            // The old rows are those of the line starting at `lo`, the one
            // line the edit left. The other lines a large paste brings in
            // wait for the view (`lazy_wrap.rs`).
            let Some(old) = old_line.take_if(|_| start == lo) else {
                if start != lo && large {
                    return wrap_lazily(para, max_width, shaper, scratch, &mut estimator);
                }
                return wrap_line(para, max_width, shaper, scratch);
            };
            // Whether the line shapes by windows: known for its old text,
            // the new text only adds what the edit put in.
            let by_window = match old.1 {
                Some(known) => known && para.get(rel.0..rel.2).is_some_and(shapes_by_window),
                None => shapes_by_window(para),
            };
            let resumable = max_width.is_finite()
                && para.len() >= LONG_PARAGRAPH
                && old.0.len() >= 2
                && by_window;
            if resumable {
                let edited = EditedParagraph {
                    para,
                    edit: rel,
                    hints: old.3,
                };
                let r = rewrap_from_edit(&edited, max_width, shaper, scratch, &old.0);
                resumed_rows = r.rows.len();
                resumed = Some(Resumed {
                    first: r.first,
                    old_end: r.old_end,
                    count: r.rows.len(),
                });
                let mut rows = old.0;
                old_ranges.extend(
                    rows[r.first..r.old_end]
                        .iter()
                        .map(|row| (lo + row.start, lo + row.end)),
                );
                for row in &mut rows[r.old_end..] {
                    row.start = (row.start as isize + delta) as usize;
                    row.end = (row.end as isize + delta) as usize;
                }
                rows.splice(r.first..r.old_end, r.rows);
                return line_rows(para, rows).map(|mut rows| {
                    rows.1 = Some(by_window);
                    rows.3 = Some(r.hints);
                    rows
                });
            }
            if old.2 > 0 {
                // A line not wrapped yet: its rows as they were read.
                let old_len = (para.len() + rel.1).saturating_sub(rel.2);
                old_ranges.extend((0..old.2).map(|k| {
                    let (a, b) = estimated_row(old_len, old.2, k);
                    (lo + a, lo + b)
                }));
            } else {
                old_ranges.extend(old.0.iter().map(|row| (lo + row.start, lo + row.end)));
            }
            let mut rows = Vec::new();
            wrap_paragraph(para, max_width, shaper, scratch, &mut rows);
            // An edited unwrapped line keeps its pen checkpoints before the
            // edit and moves those after it (`row_pens.rs`): a long line
            // measured to its end is not measured again from its start.
            if let ([old], [new]) = (&old.0[..], &mut rows[..]) {
                if old.start == 0 && new.start == 0 {
                    if let Some(pens) = old.pens.take() {
                        let row_text = para.get(..new.end).unwrap_or("").trim_end();
                        new.pens
                            .put(Box::new(pens.follow_edit(row_text, rel, shaper)));
                    }
                }
            }
            line_rows(para, rows).map(|mut rows| {
                rows.1 = Some(by_window);
                rows
            })
        };
        // A rebuild wraps every line plainly: no line of it is the edited
        // one, whatever it starts at.
        let mut rebuild_estimator = Estimator::default();
        let mut rebuild = |_: usize, para: &str, _: bool| -> Option<Box<LineRows>> {
            let mut tools = tools.borrow_mut();
            let (shaper, scratch) = &mut *tools;
            wrap_lazily(para, max_width, shaper, scratch, &mut rebuild_estimator)
        };
        index.apply_span(text, span, &mut wrap, &mut rebuild)
    };
    let Some(splice) = splice else {
        // The span did not describe the text: the index was built afresh,
        // and every line may have changed.
        let all = LineSplice {
            first: 0,
            old_end: old_lines,
            new_end: index.line_count(),
        };
        return Spliced {
            update: WrapUpdate::Rebuilt,
            lines: Some(all),
            resumed_rows,
            rows: None,
        };
    };
    // The rows replaced: those of the touched lines, or of a resumed edit
    // those it re-made.
    let (lo_row, old_hi, new_ranges) = match resumed {
        Some(r) => {
            let rows = line_row_ranges(index, first, first + 1);
            let made = rows.get(r.first..r.first + r.count).unwrap_or(&[]).to_vec();
            (row_lo + r.first, row_lo + r.old_end, made)
        }
        None => (
            row_lo,
            row_hi,
            line_row_ranges(index, first, splice.new_end),
        ),
    };
    let change = diff_row_range(&old_ranges, &new_ranges, edit)
        .map(|(f, l, count)| (lo_row + f, lo_row + l, count));
    let rows = (lo_row, old_hi, lo_row + new_ranges.len());
    Spliced {
        update: WrapUpdate::Spliced(change),
        lines: Some(splice),
        resumed_rows,
        rows: Some(rows),
    }
}

/// The byte ranges of the rows of lines `first..end` of `index`, in order.
fn line_row_ranges(index: &LineIndex, first: usize, end: usize) -> Vec<(usize, usize)> {
    let count = index.line_count();
    let tree = index.tree();
    let mut out = Vec::new();
    let Some(at) = tree.line(first) else {
        return out;
    };
    for (at, entry) in tree.iter_from(at).take(end.saturating_sub(first)) {
        let newline = usize::from(at.line + 1 < count);
        let len = entry.len().saturating_sub(newline);
        match entry.rows.as_deref() {
            _ if entry.is_estimated() => {
                let n = entry.row_count();
                out.extend((0..n).map(|k| {
                    let (a, b) = estimated_row(len, n, k);
                    (at.start + a, at.start + b)
                }));
            }
            Some(rows) => out.extend(
                rows.0
                    .iter()
                    .map(|row: &Row| (at.start + row.start, at.start + row.end)),
            ),
            None => out.push((at.start, at.start + len)),
        }
    }
    out
}
