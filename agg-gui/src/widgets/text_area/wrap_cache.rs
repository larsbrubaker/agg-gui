//! The incremental word wrap behind [`TextArea`](super::TextArea)'s row cache
//! (`cached_lines`): after an edit, only the source lines the edit touched are
//! wrapped again, so a keystroke in a 100k-line file costs one line's wrap
//! rather than the file's.
//!
//! Each source line (paragraph) wraps on its own (`wrap.rs`,
//! [`wrap_paragraph`]), so the rows of an unchanged line depend only on its
//! text and where it starts. The edit is located the way the stateful
//! highlighter locates it (`highlight_cache.rs`): a [`LineIndex`] holds a
//! copy of the text last wrapped and diffs the new text against it (a common
//! prefix and suffix, compared a block at a time), giving the old source lines
//! that became new ones. Their rows are found by binary search on the rows'
//! start bytes, re-wrapped and spliced in; the rows after them keep their
//! text and move by the edit's byte delta. An edit inside one long line
//! narrows that further to the rows around the edit (`wrap_resume.rs`), so a
//! keystroke in a megabyte line re-makes a few rows.
//!
//! A change of wrap width, font or font size wraps everything again from
//! scratch. The index is the only copy of the text the area keeps besides
//! the buffer: the stateful highlighter (`highlight_cache.rs`) reads its lines
//! from it and is handed each edit's [`LineSplice`], and the area's history
//! handle answers line and caret queries from it (`line_query.rs`), which is
//! why it is shared ([`WrapCache::shared_index`]). The result is always the
//! rows [`wrap_text_indexed`] would make
//! for the new text (`incremental_wrap_tests.rs` checks that after random
//! edits).

use std::cell::{Ref, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use super::band::diff_line_range;
use super::highlight_cache::{LineIndex, LineSplice};
use super::row_pens::shapes_by_window;
use super::wrap::{wrap_paragraph, wrap_text_indexed, WrappedLine};
use super::wrap_resume::{rewrap_from_edit, EditedParagraph, LONG_PARAGRAPH};
use crate::text::{with_pen_shaper, Font};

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
    /// [`diff_line_range`]'s over the rows: `(first, last, count_changed)`
    /// in new row indices, `None` when the rows render as before.
    Spliced(Option<(usize, usize, bool)>),
}

/// Which rows an edit replaced: old rows `lo..old_hi` became new rows
/// `lo..new_hi`, and the rows after them are the old rows from `old_hi` on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RowSplice {
    pub(super) lo: usize,
    pub(super) old_hi: usize,
    pub(super) new_hi: usize,
}

/// The source-line index and wrap key the rows were made from; see the
/// module header.
#[derive(Default)]
pub(super) struct WrapCache {
    index: Rc<RefCell<LineIndex>>,
    key: Option<WrapKey>,
    /// The rows the last [`update`](WrapCache::update) re-wrapped, when it
    /// spliced (for the scroll watch's row map, `scroll.rs`).
    row_splice: Option<RowSplice>,
    /// Length of the text the index holds, for the byte delta of an edit.
    text_len: usize,
    /// Pen positions of the paragraph being wrapped, reused between lines.
    scratch: crate::text::PenRun,
    /// Source lines wrapped so far (test introspection: a keystroke must
    /// wrap the lines it touched, not the file).
    #[cfg(test)]
    pub(super) paragraphs_wrapped: u64,
    /// Rows re-made from an edit inside a long line (test introspection: a
    /// keystroke there must re-make a few rows, not the line's).
    #[cfg(test)]
    pub(super) rows_resumed: u64,
}

impl WrapCache {
    /// The source lines of the text last wrapped (shared with the stateful
    /// highlighter, `highlight_cache.rs`).
    pub(super) fn index(&self) -> Ref<'_, LineIndex> {
        self.index.borrow()
    }

    /// The index, for a reader that outlives no edit of it: the history
    /// handle's line queries (`line_query.rs`), which check its epoch.
    pub(super) fn shared_index(&self) -> Weak<RefCell<LineIndex>> {
        Rc::downgrade(&self.index)
    }

    /// Record that the text last given to [`update`](Self::update) is the
    /// edit state's text at `epoch`.
    pub(super) fn note_epoch(&self, epoch: u64) {
        self.index.borrow_mut().set_epoch(epoch);
    }

    /// The rows the last update replaced, if it spliced rather than leaving
    /// the rows as they were or wrapping them all.
    pub(super) fn row_splice(&self) -> Option<RowSplice> {
        self.row_splice
    }

    /// Bring `rows` up to `text` wrapped at `max_width`. Also returns which
    /// source lines the text changed in since the last update, for the
    /// stateful highlighter's cache (all of them the first time).
    pub(super) fn update(
        &mut self,
        font: &Arc<Font>,
        text: &str,
        font_size: f64,
        max_width: f64,
        rows: &mut Vec<WrappedLine>,
    ) -> (WrapUpdate, Option<LineSplice>) {
        let key = WrapKey {
            max_width_bits: max_width.to_bits(),
            font_size_bits: font_size.to_bits(),
            font_id: font.shape_id(),
            tabular_digits: font.tabular_digits(),
            typography_epoch: crate::font_settings::current_thread_typography_epoch(),
        };
        let old_len = self.text_len;
        let splice = self.index.borrow_mut().apply(text);
        self.text_len = text.len();
        self.row_splice = None;
        if self.key != Some(key) || rows.is_empty() {
            *rows = wrap_text_indexed(font, text, font_size, max_width);
            self.key = Some(key);
            #[cfg(test)]
            {
                self.paragraphs_wrapped += self.index.borrow().starts().len() as u64;
            }
            return (WrapUpdate::Rebuilt, splice);
        }
        let Some(splice) = splice else {
            return (WrapUpdate::Unchanged, None);
        };
        let delta = text.len() as isize - old_len as isize;
        let index = self.index.borrow();
        let starts = index.starts();
        let line_count = starts.len();
        // Old rows of the replaced source lines: from the first row of line
        // `first` (whose start did not move) to the first row of the first
        // kept line, at its old start.
        let row_lo = rows.partition_point(|r| r.start < starts[splice.first]);
        let row_hi = match starts.get(splice.new_end) {
            Some(&kept_start) => {
                let old_start = (kept_start as isize - delta) as usize;
                rows.partition_point(|r| r.start < old_start)
            }
            None => rows.len(),
        };
        let mut fresh = Vec::new();
        let scratch = &mut self.scratch;
        // An edit inside one long line re-makes only the rows around it
        // (`wrap_resume.rs`); the rows of the line before and after them
        // stay, so the replaced range narrows to those rows.
        let (s, e) = index.line_range(splice.first);
        let resumable = splice.old_end == splice.first + 1
            && splice.new_end == splice.first + 1
            && max_width.is_finite()
            && e - s >= LONG_PARAGRAPH
            && row_hi - row_lo >= 2
            && shapes_by_window(&text[s..e]);
        let (row_lo, row_hi) = match index.last_edit().filter(|_| resumable) {
            Some(edit) => {
                let para = EditedParagraph {
                    para: &text[s..e],
                    abs_start: s,
                    hard_break: splice.first + 1 < line_count,
                    edit,
                };
                let resumed = with_pen_shaper(font, font_size, |shaper| {
                    rewrap_from_edit(&para, max_width, shaper, scratch, &rows[row_lo..row_hi])
                });
                #[cfg(test)]
                {
                    self.rows_resumed += resumed.rows.len() as u64;
                }
                fresh = resumed.rows;
                (row_lo + resumed.first, row_lo + resumed.old_end)
            }
            None => {
                with_pen_shaper(font, font_size, |shaper| {
                    for line in splice.first..splice.new_end {
                        let (s, e) = index.line_range(line);
                        wrap_paragraph(
                            &text[s..e],
                            s,
                            line + 1 < line_count,
                            max_width,
                            shaper,
                            scratch,
                            &mut fresh,
                        );
                    }
                });
                (row_lo, row_hi)
            }
        };
        #[cfg(test)]
        {
            self.paragraphs_wrapped += (splice.new_end - splice.first) as u64;
        }
        for row in &mut rows[row_hi..] {
            row.start = (row.start as isize + delta) as usize;
            row.end = (row.end as isize + delta) as usize;
        }
        // An edited unwrapped line keeps its pen checkpoints before the edit
        // and moves those after it (`row_pens.rs`): a long line measured
        // to its end is not measured again from its start.
        if let ([old], [new], Some(edit)) = (&rows[row_lo..row_hi], &fresh[..], index.last_edit()) {
            if let Some(pens) = old.pens.take() {
                if old.start == new.start && edit.0 >= new.start {
                    let rel = (edit.0 - new.start, edit.1 - new.start, edit.2 - new.start);
                    let moved = with_pen_shaper(font, font_size, |shaper| {
                        pens.follow_edit(&new.text, rel, shaper)
                    });
                    new.pens.put(Box::new(moved));
                }
            }
        }
        let change = diff_line_range(&rows[row_lo..row_hi], &fresh)
            .map(|(first, last, count)| (row_lo + first, row_lo + last, count));
        self.row_splice = Some(RowSplice {
            lo: row_lo,
            old_hi: row_hi,
            new_hi: row_lo + fresh.len(),
        });
        rows.splice(row_lo..row_hi, fresh);
        (WrapUpdate::Spliced(change), Some(splice))
    }
}
