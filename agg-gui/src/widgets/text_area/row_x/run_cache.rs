//! The pens of the [`TextArea`](super::super::TextArea) rows measured whole
//! (`row_x.rs`), kept per thread so the caret, both selection edges, the
//! input-method area and a highlighted row's paint shape a row once per text
//! rather than each of them every frame.
//!
//! A row is measured whole when it is shorter than a long row (`row_pens.rs`)
//! or when its text does not shape a window at a time (right-to-left and
//! complex-script text, `shapes_by_window`), which can be megabytes. The
//! cache keeps them in two parts, each dropping its least recently used rows
//! first:
//!
//! - Rows shorter than [`LARGE_ROW`] are bounded by count ([`MAX_ROWS`]) and
//!   by an estimate of the memory they hold ([`MAX_BYTES`], from
//!   [`entry_bytes`]: the text, eight bytes of pen and one of cluster start
//!   per byte, and the maps' and allocations' overhead), so many tiny rows
//!   cannot grow it past a few megabytes.
//! - Longer rows each take one of [`LARGE_SLOTS`] slots, while the slots hold
//!   at most [`MAX_LARGE_BYTES`] between them (the row asked last always
//!   stays), so a long line, or the two lines a selection spans, are shaped
//!   once while they are asked about, whatever their size, and a long line
//!   never pushes the short rows out.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::text::{with_pen_shaper, Font, PenRun, TextShapeHints};

/// One row shaped whole: its hints and its pens.
pub(in crate::widgets::text_area) struct ShortRun {
    pub(in crate::widgets::text_area) hints: TextShapeHints,
    pub(in crate::widgets::text_area) run: PenRun,
}

/// Font, size, tabular digits and letter-spacing interval of a shaping.
type RunKey = (u64, u64, bool, u64);

/// The cache's hasher: foldhash with a fixed seed, as the shape cache's
/// (`shape_cache.rs`); the cache holds the app's own text.
type FastHash = foldhash::fast::FixedState;

/// Rows at least this many bytes long are kept in the large slots.
pub(in crate::widgets::text_area) const LARGE_ROW: usize = 64 * 1024;

/// Most rows shorter than [`LARGE_ROW`] kept.
pub(in crate::widgets::text_area) const MAX_ROWS: usize = 4096;

/// Most estimated bytes ([`entry_bytes`]) the rows shorter than
/// [`LARGE_ROW`] hold.
pub(in crate::widgets::text_area) const MAX_BYTES: usize = 16 << 20;

/// Large rows kept.
const LARGE_SLOTS: usize = 4;

/// Most estimated bytes the large rows hold between them; the row asked last
/// is kept whatever its size.
const MAX_LARGE_BYTES: usize = 128 << 20;

/// Bytes of a cached row besides its text and pens: the boxed text's, the
/// shared run's and the two pen vectors' headers, the map slot, and an
/// allocation's bookkeeping for each of its four allocations.
const ENTRY_OVERHEAD: usize = 192;

/// One kept row and the tick it was last asked about at.
struct Entry {
    run: Rc<ShortRun>,
    bytes: usize,
    used: u64,
}

/// One kept large row.
struct LargeEntry {
    key: RunKey,
    text: Box<str>,
    entry: Entry,
}

/// The kept rows; see the module header.
#[derive(Default)]
struct RunCache {
    rows: HashMap<RunKey, HashMap<Box<str>, Entry, FastHash>, FastHash>,
    /// Rows in `rows`.
    len: usize,
    /// Estimated bytes of the rows in `rows`.
    bytes: usize,
    large: Vec<LargeEntry>,
    /// Advanced at every ask.
    tick: u64,
}

thread_local! {
    static RUNS: RefCell<RunCache> = RefCell::new(RunCache::default());
}

#[cfg(test)]
thread_local! {
    /// Rows shaped by [`with_short_run`] on this thread (tests).
    static SHAPINGS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Rows [`with_short_run`] shaped on this thread (tests only).
#[cfg(test)]
pub(in crate::widgets::text_area) fn short_shapings() -> u64 {
    SHAPINGS.with(std::cell::Cell::get)
}

/// The rows shorter than [`LARGE_ROW`] kept on this thread, and their
/// estimated bytes (tests only).
#[cfg(test)]
pub(in crate::widgets::text_area) fn short_rows_kept() -> (usize, usize) {
    RUNS.with(|c| {
        let c = c.borrow();
        (c.len, c.bytes)
    })
}

/// The estimated bytes a row of `text` shaped into `run` holds (see the
/// module header).
fn entry_bytes(text: &str, run: &PenRun) -> usize {
    text.len()
        + run.x.capacity() * std::mem::size_of::<f64>()
        + run.cluster_start.capacity()
        + ENTRY_OVERHEAD
}

impl RunCache {
    /// The kept run of `text` under `key`, marked used.
    fn get(&mut self, key: &RunKey, text: &str) -> Option<Rc<ShortRun>> {
        self.tick += 1;
        let tick = self.tick;
        let entry = if text.len() >= LARGE_ROW {
            self.large
                .iter_mut()
                .find(|l| l.key == *key && *l.text == *text)
                .map(|l| &mut l.entry)
        } else {
            self.rows.get_mut(key).and_then(|rows| rows.get_mut(text))
        }?;
        entry.used = tick;
        Some(Rc::clone(&entry.run))
    }

    /// Keep `run`, the run of `text` under `key`, dropping the rows used
    /// least recently past the bounds.
    fn put(&mut self, key: RunKey, text: &str, run: Rc<ShortRun>) {
        self.tick += 1;
        let entry = Entry {
            bytes: entry_bytes(text, &run.run),
            run,
            used: self.tick,
        };
        if text.len() >= LARGE_ROW {
            self.large.push(LargeEntry {
                key,
                text: text.into(),
                entry,
            });
            self.trim_large();
            return;
        }
        self.len += 1;
        self.bytes += entry.bytes;
        let old = self.rows.entry(key).or_default().insert(text.into(), entry);
        if let Some(old) = old {
            self.len -= 1;
            self.bytes -= old.bytes;
        }
        if self.len > MAX_ROWS || self.bytes > MAX_BYTES {
            self.trim(MAX_ROWS * 3 / 4, MAX_BYTES * 3 / 4);
        }
    }

    /// Drop the large rows used least recently while there are more than
    /// [`LARGE_SLOTS`] or they hold more than [`MAX_LARGE_BYTES`], keeping
    /// the newest.
    fn trim_large(&mut self) {
        loop {
            let bytes: usize = self.large.iter().map(|l| l.entry.bytes).sum();
            if self.large.len() <= 1
                || (self.large.len() <= LARGE_SLOTS && bytes <= MAX_LARGE_BYTES)
            {
                return;
            }
            let oldest = (0..self.large.len()).min_by_key(|&i| self.large[i].entry.used);
            if let Some(i) = oldest {
                self.large.swap_remove(i);
            }
        }
    }

    /// Keep the most recently used rows shorter than [`LARGE_ROW`] that fit
    /// in `rows` rows and `bytes` estimated bytes, dropping the rest; a
    /// margin under the bounds, so the next trim is many rows away.
    fn trim(&mut self, rows: usize, bytes: usize) {
        let mut ages: Vec<(u64, usize)> = self
            .rows
            .values()
            .flat_map(|m| m.values().map(|e| (e.used, e.bytes)))
            .collect();
        ages.sort_unstable_by_key(|&(used, _)| std::cmp::Reverse(used));
        let (mut kept, mut held, mut oldest_kept) = (0, 0, u64::MAX);
        for (used, b) in ages {
            if kept + 1 > rows || held + b > bytes {
                break;
            }
            (kept, held, oldest_kept) = (kept + 1, held + b, used);
        }
        for m in self.rows.values_mut() {
            m.retain(|_, e| e.used >= oldest_kept);
        }
        self.rows.retain(|_, m| !m.is_empty());
        self.len = kept;
        self.bytes = held;
    }
}

/// Run `f` on the hints and pens of `text`, a row measured whole, in `font`
/// at `size`, shaped once and kept (see the module header).
pub(in crate::widgets::text_area) fn with_short_run<R>(
    font: &Font,
    size: f64,
    text: &str,
    f: impl FnOnce(&ShortRun) -> R,
) -> R {
    let interval = crate::font_settings::current_interval();
    let key = (
        font.shape_id(),
        size.to_bits(),
        font.tabular_digits(),
        interval.to_bits(),
    );
    if let Some(found) = RUNS.with(|c| c.borrow_mut().get(&key, text)) {
        return f(&found);
    }
    #[cfg(test)]
    SHAPINGS.with(|c| c.set(c.get() + 1));
    let hints = TextShapeHints::of_text(text);
    let mut run = PenRun::default();
    with_pen_shaper(font, size, |s| s.pen_positions_with(text, &hints, &mut run));
    run.x.shrink_to_fit();
    run.cluster_start.shrink_to_fit();
    let made = Rc::new(ShortRun { hints, run });
    RUNS.with(|c| c.borrow_mut().put(key, text, Rc::clone(&made)));
    f(&made)
}

#[cfg(test)]
#[path = "run_cache_tests.rs"]
mod tests;
