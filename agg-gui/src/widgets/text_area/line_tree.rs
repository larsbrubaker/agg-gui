//! [`LineTree`]: the source lines of a [`TextArea`](super::TextArea)'s text
//! and their wrapped rows, without a copy of the text, for the line index
//! (`line_index.rs`) that the word wrap (`wrap_cache.rs`), the stateful
//! highlighter (`highlight_cache.rs`), the history's line queries
//! (`line_query.rs`) and the scroll watch's row queries (`scroll.rs`) read.
//!
//! Each source line is a [`LineEntry`]: its length in bytes with its `'\n'`,
//! and its rows in bytes of the line when they are anything but the one row
//! a short line that fits makes (which is most lines of most files, so they
//! cost one length and one null pointer). Row offsets are relative to their
//! line, so an edit moves no row of any other line, and no entry stores where
//! its line starts: that is the sum of the lengths before it.
//!
//! The entries are kept in chunks of a few hundred lines, and a Fenwick tree
//! over the chunks sums their lines, bytes and rows. So the line holding a
//! byte, the line holding a row, and where a line starts in bytes and in rows
//! are each a descent of the Fenwick tree and a scan of one chunk; replacing
//! the entries of the lines an edit touched rewrites one chunk (two, across a
//! boundary) and updates the sums above it. An edit therefore costs the lines
//! and rows it changed plus a chunk and a logarithm, whatever the size of the
//! file. A chunk that grows past [`CHUNK_MAX`] lines is cut into chunks of
//! [`CHUNK_FILL`]; one left empty is dropped. Either rebuilds the Fenwick tree,
//! which costs the number of chunks, once in a few hundred inserted lines.
//!
//! A line may not be wrapped yet (`lazy_wrap.rs`): its entry then holds an
//! estimate of its rows instead of the rows, marked by [`ESTIMATED`] in its
//! length (one row, with no rows kept) or by a [`LineRows`] with no rows and
//! the estimate in [`LineRows::2`]. The sums count the estimate, so rows and
//! lines map onto each other as usual; [`LineTree::resolve`] puts the real
//! rows in when the line is wrapped. [`estimated_row`] is where the rows of
//! such a line are taken to be meanwhile.

use std::ops::Range;

use super::row_pens::{DecidedHints, PensSlot};

/// Lines a chunk holds at most before it is cut up.
const CHUNK_MAX: usize = 512;
/// Lines per chunk when a run of lines is cut into chunks.
const CHUNK_FILL: usize = 256;

/// The sums kept per chunk: lines, bytes, rows.
type Sums = [usize; 3];
/// Index into [`Sums`] of the line count.
pub(super) const LINES: usize = 0;
/// Index into [`Sums`] of the byte count.
pub(super) const BYTES: usize = 1;
/// Index into [`Sums`] of the row count.
pub(super) const ROWS: usize = 2;

#[cfg(test)]
thread_local! {
    /// Line entries and chunk sums this thread's trees wrote or moved
    /// (tests: an edit of a large text must touch a few chunks, not every
    /// line).
    static TOUCHED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Entries and sums this thread's trees wrote or moved (tests only).
#[cfg(test)]
pub(super) fn entries_touched() -> u64 {
    TOUCHED.with(std::cell::Cell::get)
}

#[cfg_attr(not(test), allow(unused_variables))]
fn note_touched(n: usize) {
    #[cfg(test)]
    TOUCHED.with(|c| c.set(c.get() + n as u64));
}

/// One wrapped row of a source line, in bytes of that line: `start..end`
/// is what the row shows before its trailing whitespace is trimmed.
#[derive(Clone, Debug, Default)]
pub(super) struct Row {
    pub(super) start: usize,
    pub(super) end: usize,
    /// Pen checkpoints along the row, made when a long row is first measured
    /// (`row_pens.rs`); they describe the row's text, so they stay with the
    /// row while it only moves.
    pub(super) pens: PensSlot,
}

/// The rows of a line that is not one plain row (see the module header),
/// whether the line's text shapes the same a window at a time
/// ([`shapes_by_window`](super::row_pens::shapes_by_window)), once known
/// (the word wrap asks it of an edited long line on every keystroke,
/// `wrap_cache.rs`, and the whole line need not be read each time), for
/// a line not wrapped yet, the rows it is estimated to make (`0` once its
/// rows are made; see the module header), and the line's shaping hints with
/// the byte of the character that decided them, once a re-wrap from an edit
/// has worked them out (`wrap_resume.rs`: a keystroke in a long line with
/// no letter would otherwise look for one through the whole line).
#[derive(Clone, Debug, Default)]
pub(super) struct LineRows(
    pub(super) Vec<Row>,
    pub(super) Option<bool>,
    pub(super) usize,
    pub(super) Option<DecidedHints>,
);

impl LineRows {
    /// The rows of a line not wrapped yet, estimated at `rows`, as a wrap
    /// hands them to the index (`line_index.rs`).
    pub(super) fn estimate(rows: usize) -> Box<Self> {
        Box::new(Self(Vec::new(), None, rows.max(1), None))
    }
}

/// The bit of [`LineEntry`]'s length that marks a line not wrapped yet.
const ESTIMATED: usize = 1 << (usize::BITS - 1);

/// One source line (see the module header).
#[derive(Clone, Debug, Default)]
pub(super) struct LineEntry {
    /// Bytes of the line, its `'\n'` included (the text's last line has
    /// none), with [`ESTIMATED`] set while the line is not wrapped.
    len: usize,
    /// The line's rows; `None` is one row over the whole line.
    pub(super) rows: Option<Box<LineRows>>,
}

impl LineEntry {
    /// A line of `len` bytes with `rows` as a wrap made them; rows that are
    /// an estimate ([`LineRows::estimate`]) mark the line not wrapped.
    pub(super) fn new(len: usize, rows: Option<Box<LineRows>>) -> Self {
        match rows {
            Some(r) if r.0.is_empty() && r.2 > 0 => Self {
                len: len | ESTIMATED,
                rows: (r.2 > 1).then_some(r),
            },
            rows => Self { len, rows },
        }
    }

    /// Bytes of the line, its `'\n'` included.
    pub(super) fn len(&self) -> usize {
        self.len & !ESTIMATED
    }

    /// Whether the line's rows are an estimate: it is not wrapped yet.
    pub(super) fn is_estimated(&self) -> bool {
        self.len & ESTIMATED != 0
    }

    /// How many rows the line shows (or, not wrapped yet, is estimated to).
    pub(super) fn row_count(&self) -> usize {
        match &self.rows {
            None => 1,
            Some(r) if self.is_estimated() => r.2.max(1),
            Some(r) => r.0.len().max(1),
        }
    }

    fn sums(&self) -> Sums {
        [1, self.len(), self.row_count()]
    }
}

/// Where row `k` of a line of `len` bytes (its text without the `'\n'`)
/// not wrapped yet, estimated at `count` rows, is taken to be: an even share
/// of the line's bytes, as `start..end` of the line. Nothing reads such rows
/// for what they show: the lines in view are wrapped first (`lazy_wrap.rs`);
/// they keep rows and bytes in order for a reader that meets one.
pub(super) fn estimated_row(len: usize, count: usize, k: usize) -> (usize, usize) {
    let count = count.max(1);
    let at = |k: usize| (len as u128 * k.min(count) as u128 / count as u128) as usize;
    (at(k), at(k + 1))
}

/// A run of lines and their sums.
#[derive(Default)]
struct Chunk {
    lines: Vec<LineEntry>,
    sums: Sums,
}

impl Chunk {
    fn new(lines: Vec<LineEntry>) -> Self {
        let sums = sum_of(&lines);
        Self { lines, sums }
    }
}

fn sum_of(lines: &[LineEntry]) -> Sums {
    lines.iter().fold([0; 3], |acc, e| add(acc, e.sums()))
}

fn add(a: Sums, b: Sums) -> Sums {
    [
        a[0].wrapping_add(b[0]),
        a[1].wrapping_add(b[1]),
        a[2].wrapping_add(b[2]),
    ]
}

fn sub(a: Sums, b: Sums) -> Sums {
    [
        a[0].wrapping_sub(b[0]),
        a[1].wrapping_sub(b[1]),
        a[2].wrapping_sub(b[2]),
    ]
}

/// Where a line is: its chunk and place in it, its number, and the bytes
/// and rows before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Located {
    chunk: usize,
    idx: usize,
    /// The line's number.
    pub(super) line: usize,
    /// The byte where the line starts.
    pub(super) start: usize,
    /// The line's first row.
    pub(super) first_row: usize,
}

/// The lines and rows of a text; see the module header. An empty tree has
/// no lines (nothing indexed yet); an indexed empty text has one empty line.
#[derive(Default)]
pub(super) struct LineTree {
    chunks: Vec<Chunk>,
    /// Fenwick tree over the chunks' sums, 1-based (`fen[0]` unused).
    fen: Vec<Sums>,
    total: Sums,
}

impl LineTree {
    /// A tree of `lines`, in order.
    pub(super) fn build(lines: impl IntoIterator<Item = LineEntry>) -> Self {
        let mut tree = Self::default();
        let mut lines = lines.into_iter().peekable();
        while lines.peek().is_some() {
            let chunk: Vec<LineEntry> = lines.by_ref().take(CHUNK_FILL).collect();
            note_touched(chunk.len());
            tree.chunks.push(Chunk::new(chunk));
        }
        tree.rebuild_fenwick();
        tree
    }

    /// Lines, bytes and rows in the tree (see [`LINES`], [`BYTES`], [`ROWS`]).
    pub(super) fn total(&self, measure: usize) -> usize {
        self.total[measure]
    }

    fn rebuild_fenwick(&mut self) {
        let n = self.chunks.len();
        self.fen = vec![[0; 3]; n + 1];
        for (i, chunk) in self.chunks.iter().enumerate() {
            self.fen[i + 1] = chunk.sums;
        }
        for i in 1..=n {
            let parent = i + (i & i.wrapping_neg());
            if parent <= n {
                self.fen[parent] = add(self.fen[parent], self.fen[i]);
            }
        }
        self.total = sum_of_chunks(&self.chunks);
        note_touched(n);
    }

    fn fenwick_add(&mut self, chunk: usize, delta: Sums) {
        let n = self.chunks.len();
        let mut i = chunk + 1;
        while i <= n {
            self.fen[i] = add(self.fen[i], delta);
            i += i & i.wrapping_neg();
        }
        self.total = add(self.total, delta);
    }

    /// The first chunk whose running sum of `measure` passes `x`, and the
    /// sums of the chunks before it; `None` when `x` is at or past the total.
    fn chunk_at(&self, measure: usize, x: usize) -> Option<(usize, Sums)> {
        if x >= self.total[measure] {
            return None;
        }
        let n = self.chunks.len();
        let mut pos = 0;
        let mut before = [0; 3];
        // The highest power of two at most `n`.
        let mut step = if n == 0 {
            0
        } else {
            1 << (usize::BITS - 1 - n.leading_zeros())
        };
        while step > 0 {
            let next = pos + step;
            if next <= n && add(before, self.fen[next])[measure] <= x {
                pos = next;
                before = add(before, self.fen[next]);
            }
            step /= 2;
        }
        (pos < n).then_some((pos, before))
    }

    /// The line holding position `x` of `measure` (a line number, a byte or
    /// a row): the first whose running sum passes `x`; `None` at or past the
    /// total.
    pub(super) fn locate(&self, measure: usize, x: usize) -> Option<Located> {
        let (chunk, mut before) = self.chunk_at(measure, x)?;
        let lines = &self.chunks[chunk].lines;
        for (idx, entry) in lines.iter().enumerate() {
            let after = add(before, entry.sums());
            if after[measure] > x {
                return Some(Located {
                    chunk,
                    idx,
                    line: before[LINES],
                    start: before[BYTES],
                    first_row: before[ROWS],
                });
            }
            before = after;
        }
        None
    }

    /// Line number `line`, located.
    pub(super) fn line(&self, line: usize) -> Option<Located> {
        self.locate(LINES, line)
    }

    /// The entry at `at`.
    pub(super) fn entry(&self, at: Located) -> &LineEntry {
        &self.chunks[at.chunk].lines[at.idx]
    }

    /// The lines from `at` on, in order.
    pub(super) fn iter_from(&self, at: Located) -> LineIter<'_> {
        LineIter { tree: self, at }
    }

    /// Replace the entries of `lines` with `new`, in order.
    pub(super) fn replace(&mut self, lines: Range<usize>, new: Vec<LineEntry>) {
        let count = self.total[LINES];
        let a = lines.start.min(count);
        let b = lines.end.min(count).max(a);
        if self.chunks.is_empty() {
            *self = Self::build(new);
            return;
        }
        // Where the range starts, and where it ends within the chunk of its
        // last line (so a range ending on a chunk's last line stays in it).
        let end_of_last = |tree: &Self| {
            let last = tree.chunks.len() - 1;
            (last, tree.chunks[last].lines.len())
        };
        let (ca, ia) = self
            .line(a)
            .map_or_else(|| end_of_last(self), |l| (l.chunk, l.idx));
        let (cb, ib) = if b > a {
            self.line(b - 1)
                .map_or_else(|| end_of_last(self), |l| (l.chunk, l.idx + 1))
        } else {
            (ca, ia)
        };
        if ca == cb {
            let chunk = &mut self.chunks[ca];
            let old = sum_of(&chunk.lines[ia..ib]);
            let fresh = sum_of(&new);
            note_touched(chunk.lines.len() - ia + new.len());
            chunk.lines.splice(ia..ib, new);
            chunk.sums = add(sub(chunk.sums, old), fresh);
            let len = chunk.lines.len();
            if len == 0 || len > CHUNK_MAX {
                let lines = std::mem::take(&mut chunk.lines);
                self.recut(ca..ca + 1, lines);
            } else {
                self.fenwick_add(ca, sub(fresh, old));
            }
            return;
        }
        let mut merged = std::mem::take(&mut self.chunks[ca].lines);
        merged.truncate(ia);
        merged.extend(new);
        merged.extend(self.chunks[cb].lines.drain(ib..));
        self.recut(ca..cb + 1, merged);
    }

    /// Replace chunks `range` with `lines`, cut into chunks.
    fn recut(&mut self, range: Range<usize>, lines: Vec<LineEntry>) {
        note_touched(lines.len());
        let chunks: Vec<Chunk> = if lines.len() > CHUNK_MAX {
            let mut out = Vec::with_capacity(lines.len() / CHUNK_FILL + 1);
            let mut rest = lines.into_iter().peekable();
            while rest.peek().is_some() {
                out.push(Chunk::new(rest.by_ref().take(CHUNK_FILL).collect()));
            }
            out
        } else if lines.is_empty() {
            Vec::new()
        } else {
            vec![Chunk::new(lines)]
        };
        self.chunks.splice(range, chunks);
        self.rebuild_fenwick();
    }

    /// Take the rows out of line `line`, leaving it one plain row. The rows
    /// of a line not wrapped yet come out as [`LineRows::estimate`] does.
    pub(super) fn take_rows(&mut self, line: usize) -> Option<Box<LineRows>> {
        let at = self.line(line)?;
        let entry = &mut self.chunks[at.chunk].lines[at.idx];
        let before = entry.sums();
        let rows = if entry.is_estimated() {
            let count = entry.row_count();
            entry.rows = None;
            LineRows::estimate(count)
        } else {
            entry.rows.take()?
        };
        let delta = sub(entry.sums(), before);
        self.chunks[at.chunk].sums = add(self.chunks[at.chunk].sums, delta);
        self.fenwick_add(at.chunk, delta);
        Some(rows)
    }

    /// Put the rows a wrap made into line `line`, which was not wrapped
    /// (see the module header); returns how many rows it had and has now.
    pub(super) fn resolve(
        &mut self,
        line: usize,
        rows: Option<Box<LineRows>>,
    ) -> Option<(usize, usize)> {
        let at = self.line(line)?;
        let entry = &mut self.chunks[at.chunk].lines[at.idx];
        let before = entry.sums();
        *entry = LineEntry::new(entry.len(), rows);
        let after = entry.sums();
        let delta = sub(after, before);
        self.chunks[at.chunk].sums = add(self.chunks[at.chunk].sums, delta);
        self.fenwick_add(at.chunk, delta);
        Some((before[ROWS], after[ROWS]))
    }
}

fn sum_of_chunks(chunks: &[Chunk]) -> Sums {
    chunks.iter().fold([0; 3], |acc, c| add(acc, c.sums))
}

/// The lines of a [`LineTree`] in order from one of them: each as where it
/// is and its entry.
pub(super) struct LineIter<'a> {
    tree: &'a LineTree,
    at: Located,
}

impl<'a> Iterator for LineIter<'a> {
    type Item = (Located, &'a LineEntry);

    fn next(&mut self) -> Option<Self::Item> {
        let mut at = self.at;
        while at.chunk < self.tree.chunks.len() && at.idx >= self.tree.chunks[at.chunk].lines.len()
        {
            at.chunk += 1;
            at.idx = 0;
        }
        let entry = self.tree.chunks.get(at.chunk)?.lines.get(at.idx)?;
        self.at = Located {
            chunk: at.chunk,
            idx: at.idx + 1,
            line: at.line + 1,
            start: at.start + entry.len(),
            first_row: at.first_row + entry.row_count(),
        };
        Some((at, entry))
    }
}
