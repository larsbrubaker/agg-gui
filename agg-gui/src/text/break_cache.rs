//! [`broken_lines`]: the lines [`break_paragraph`] cuts a text into, kept for
//! the next layout.
//!
//! A program lays its text out again on every change of the window, and a
//! text that grows (a log, a reply that is still being written) on every
//! addition, while nearly all of it is as it was. Breaking a text shapes it
//! and then each of its lines, so what was broken is remembered on the thread
//! that did it, past the widget that asked: programs rebuild those too.
//!
//! An entry is found by everything its lines depend on (its look,
//! the width and the text itself), so no change has to clear it: another width, font,
//! size or letter spacing asks for another entry. The cache is bounded by the
//! memory it takes, [`BUDGET`], and drops the entries not used for longest.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{BuildHasher, Hash};
use std::rc::Rc;

use super::break_lines::{break_paragraph, BreakOff, BrokenLine};
use super::{with_pen_shaper, Font, PenShaper, TextShapeHints};

/// How the text to break is drawn.
#[derive(Clone, Copy)]
pub(crate) struct BreakLook<'a> {
    pub(crate) font: &'a Font,
    pub(crate) size: f64,
    /// Every line is drawn with [`TextShapeHints::left_to_right`], not with
    /// the default hints.
    pub(crate) left_to_right: bool,
}

impl BreakLook<'_> {
    fn hints_of(self, line: &str) -> TextShapeHints {
        if self.left_to_right {
            TextShapeHints::left_to_right(line)
        } else {
            TextShapeHints::default()
        }
    }
}

/// `text` (without a newline) broken into lines no wider than `max_width`, as
/// [`break_paragraph`] does.
pub(crate) fn broken_lines(
    look: BreakLook<'_>,
    text: &str,
    max_width: f64,
    break_off: BreakOff,
) -> Rc<[BrokenLine]> {
    remembered(look, text, max_width, break_off, || {
        break_uncached(look, text, max_width, break_off)
    })
}

/// [`broken_lines`] for a caller that breaks many texts of one look, with its
/// `shaper` for that look.
pub(crate) fn broken_lines_with(
    shaper: &mut PenShaper,
    look: BreakLook<'_>,
    text: &str,
    max_width: f64,
    break_off: BreakOff,
) -> Rc<[BrokenLine]> {
    remembered(look, text, max_width, break_off, || {
        break_paragraph(text, max_width, break_off, shaper, |l| look.hints_of(l)).into()
    })
}

/// [`broken_lines`] without the cache.
pub(super) fn break_uncached(
    look: BreakLook<'_>,
    text: &str,
    max_width: f64,
    break_off: BreakOff,
) -> Rc<[BrokenLine]> {
    with_pen_shaper(look.font, look.size, |shaper| {
        break_paragraph(text, max_width, break_off, shaper, |l| look.hints_of(l)).into()
    })
}

/// The lines held for `text`, else those of `break_text`, held from now on.
fn remembered(
    look: BreakLook<'_>,
    text: &str,
    max_width: f64,
    break_off: BreakOff,
    break_text: impl FnOnce() -> Rc<[BrokenLine]>,
) -> Rc<[BrokenLine]> {
    let key = Key {
        font: look.font.shape_id(),
        tabular_digits: look.font.tabular_digits,
        size: look.size.to_bits(),
        interval: crate::font_settings::current_interval().to_bits(),
        left_to_right: look.left_to_right,
        max_width: max_width.to_bits(),
        break_off,
    };
    if let Some(lines) = CACHE.with(|cache| cache.borrow().get(&key, text)) {
        return lines;
    }
    let lines = break_text();
    CACHE.with(|cache| cache.borrow_mut().insert(key, text, Rc::clone(&lines)));
    lines
}

/// The memory the cache may take, in bytes. A path of 75 characters over three
/// lines counts as about 410 and a word of a few letters as about 300, so this
/// is some ten thousand of them: several documents full of long paths.
const BUDGET: usize = 4 << 20;

/// Everything but the text that its lines depend on.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Key {
    font: u64,
    tabular_digits: bool,
    size: u64,
    interval: u64,
    left_to_right: bool,
    max_width: u64,
    break_off: BreakOff,
}

struct Entry {
    key: Key,
    text: Box<str>,
    lines: Rc<[BrokenLine]>,
    /// The tick of its last use, distinct for each entry.
    last_used: Cell<u64>,
}

/// What an entry counts for its place in the table, most of what a tiny text
/// takes: the free places count too. A table doubles when more than seven of
/// each eight places are taken, so it has at most 16 for every 7 entries, each
/// with a byte of the table's own. ([`BreakCache::evict`] gives back the places
/// that are no longer needed.)
const PLACE: usize = ((size_of::<(u64, Entry)>() + 1) * 16).div_ceil(7);

/// The memory an allocation of `bytes` takes, with what the allocator keeps
/// beside it and rounds it up to.
const fn allocated(bytes: usize) -> usize {
    (bytes + 16).next_multiple_of(16)
}

impl Entry {
    /// The most memory it takes.
    fn cost(&self) -> usize {
        // An `Rc` keeps its two counts with what it holds.
        let lines = 2 * size_of::<usize>() + size_of_val(&*self.lines);
        PLACE + allocated(self.text.len()) + allocated(lines)
    }
}

pub(super) struct BreakCache {
    /// By the hash of an entry's key and text. Of two texts with one hash the
    /// later is kept; a lookup compares both, so neither is taken for the
    /// other.
    entries: HashMap<u64, Entry, foldhash::fast::FixedState>,
    /// The cost of all `entries`: no less than the memory they and the table
    /// take, but for the few places a table starts with.
    pub(super) cost: usize,
    budget: usize,
    clock: Cell<u64>,
}

thread_local! {
    static CACHE: RefCell<BreakCache> = RefCell::new(BreakCache::new(BUDGET));
}

impl BreakCache {
    pub(super) fn new(budget: usize) -> Self {
        Self {
            entries: HashMap::default(),
            cost: 0,
            budget,
            clock: Cell::new(0),
        }
    }

    fn slot(&self, key: &Key, text: &str) -> u64 {
        self.entries.hasher().hash_one((key, text))
    }

    fn tick(&self) -> u64 {
        self.clock.set(self.clock.get() + 1);
        self.clock.get()
    }

    pub(super) fn get(&self, key: &Key, text: &str) -> Option<Rc<[BrokenLine]>> {
        let entry = self.entries.get(&self.slot(key, text))?;
        if entry.key != *key || *entry.text != *text {
            return None;
        }
        entry.last_used.set(self.tick());
        Some(Rc::clone(&entry.lines))
    }

    pub(super) fn insert(&mut self, key: Key, text: &str, lines: Rc<[BrokenLine]>) {
        let entry = Entry {
            key,
            text: text.into(),
            lines,
            last_used: Cell::new(self.tick()),
        };
        // One that would push out most of the others is not worth it.
        if entry.cost() > self.budget / 2 {
            return;
        }
        self.cost += entry.cost();
        let slot = self.slot(&key, text);
        if let Some(replaced) = self.entries.insert(slot, entry) {
            self.cost -= replaced.cost();
        }
        if self.cost > self.budget {
            self.evict();
        }
    }

    /// Keep the entries used last, up to half the budget, so that the next
    /// eviction is as many insertions away.
    fn evict(&mut self) {
        let mut newest: Vec<(u64, usize)> = self
            .entries
            .values()
            .map(|entry| (entry.last_used.get(), entry.cost()))
            .collect();
        newest.sort_unstable_by_key(|&(last_used, _)| std::cmp::Reverse(last_used));
        let (mut kept, mut oldest_kept) = (0, u64::MAX);
        for (last_used, cost) in newest {
            if kept + cost > self.budget / 2 {
                break;
            }
            kept += cost;
            oldest_kept = last_used;
        }
        self.entries
            .retain(|_, entry| entry.last_used.get() >= oldest_kept);
        self.entries.shrink_to_fit();
        self.cost = kept;
    }
}

#[cfg(test)]
impl BreakCache {
    /// What its entries hold, counted afresh.
    pub(super) fn counted_cost(&self) -> usize {
        self.entries.values().map(Entry::cost).sum()
    }

    /// The memory it takes: the table as large as it is, whose capacity is
    /// seven of each eight places, and what each entry has on the heap.
    pub(super) fn memory(&self) -> usize {
        let places = self.entries.capacity().div_ceil(7) * 8;
        let heap: usize = self.entries.values().map(|e| e.cost() - PLACE).sum();
        places * (size_of::<(u64, Entry)>() + 1) + heap
    }

    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }

    /// Put the entry of `text` where that of `other` is looked for, as if
    /// both had one hash.
    pub(super) fn collide(&mut self, key: &Key, text: &str, other: &str) {
        let entry = self.entries.remove(&self.slot(key, text)).expect("held");
        self.entries.insert(self.slot(key, other), entry);
    }
}

#[cfg(test)]
impl Key {
    /// A key that differs from another in its width alone.
    pub(super) fn of_width(max_width: u64) -> Self {
        Key {
            font: 1,
            tabular_digits: false,
            size: 0,
            interval: 0,
            left_to_right: false,
            max_width,
            break_off: BreakOff::EveryLine,
        }
    }
}

/// Forget every broken text of this thread (tests: a layout as the first one).
#[cfg(test)]
pub(crate) fn clear_break_cache() {
    CACHE.with(|cache| *cache.borrow_mut() = BreakCache::new(BUDGET));
}
