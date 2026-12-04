//! Finding candidates in the dictionary: completions of a typed prefix and
//! corrections within a cost limit of a typed word.
//!
//! Corrections walk the sorted word array as if it were a trie. Words that
//! share a prefix sit together, so the edit-distance table built for one
//! word's first letters is reused by the next word that starts the same way
//! (one row per letter, [`Query::fill_row`]); when a row's
//! cheapest cell is over the limit and the row above it can't reach back
//! under through a swapped pair of letters either, no word with that prefix
//! can, and a binary search jumps past all of them. That keeps
//! a search to a few thousand rows out of the 68,000 words, with no index
//! beyond the array itself, which matters for memory on a phone.
//!
//! Results are ordered by score, then word length, then the word's bytes,
//! so equal scores always come out the same way.

use super::dictionary::Dictionary;
use super::edit_cost::{Query, TRANSPOSE};

/// Most letters a correction may have beyond the typed word's length: each
/// costs at least a cheap missed letter, so more can't stay under the limit.
pub const MAX_EXTRA_LETTERS: usize = 4;

/// A dictionary word found for a typed word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// Edit cost plus frequency penalty; lower is better.
    pub score: u16,
    /// Edit cost alone (0 for a completion).
    pub cost: u16,
    pub index: usize,
}

/// Keeps the best `cap` candidates by (score, capitals last, length, word):
/// on a tie the lower-case spelling ("will") goes before a name ("Will").
pub struct Best<'d> {
    dict: &'d Dictionary,
    cap: usize,
    items: Vec<Candidate>,
}

impl<'d> Best<'d> {
    pub fn new(dict: &'d Dictionary, cap: usize) -> Self {
        Best {
            dict,
            cap,
            items: Vec::with_capacity(cap + 1),
        }
    }

    fn key(&self, c: &Candidate) -> (u16, bool, usize, &'static [u8]) {
        let word = self.dict.word_bytes(c.index);
        (
            c.score,
            word.iter().any(u8::is_ascii_uppercase),
            word.len(),
            word,
        )
    }

    pub fn offer(&mut self, c: Candidate) {
        if self.items.len() == self.cap {
            if let Some(last) = self.items.last() {
                if self.key(&c) >= self.key(last) {
                    return;
                }
            }
        }
        let k = self.key(&c);
        let at = self.items.partition_point(|x| self.key(x) <= k);
        self.items.insert(at, c);
        self.items.truncate(self.cap);
    }

    pub fn into_vec(self) -> Vec<Candidate> {
        self.items
    }
}

/// The `cap` most common words that start with `prefix` (lower case), are
/// longer than it and that `accept` takes (by index).
pub fn completions(
    dict: &Dictionary,
    prefix: &[u8],
    cap: usize,
    accept: &dyn Fn(usize) -> bool,
) -> Vec<Candidate> {
    let mut best = Best::new(dict, cap);
    for index in dict.prefix_range(prefix) {
        if dict.word_bytes(index).len() == prefix.len() || !accept(index) {
            continue;
        }
        let score = u16::from(dict.penalty(index));
        best.offer(Candidate {
            score,
            cost: 0,
            index,
        });
    }
    best.into_vec()
}

/// The `cap` best words within `limit` edit cost of the query's word,
/// excluding the typed word itself and any word `accept` (by index) refuses.
pub fn corrections(
    dict: &Dictionary,
    query: &Query,
    limit: u16,
    cap: usize,
    accept: &dyn Fn(usize) -> bool,
) -> Vec<Candidate> {
    let typed = &query.typed;
    let width = query.width();
    let max_depth = typed.len() + MAX_EXTRA_LETTERS;
    let mut rows = vec![0u16; width * (max_depth + 1)];
    // The smallest cost in each row, for the pruning test below.
    let mut mins = vec![0u16; max_depth + 1];
    query.first_row(&mut rows[..width]);
    let mut best = Best::new(dict, cap);
    let mut prev: &[u8] = &[];
    // Rows 0..=valid hold the table for prev's first `valid` letters.
    let mut valid = 0usize;
    let mut index = 0usize;
    let n = dict.len();
    while index < n {
        let word = dict.word_bytes(index);
        let first = word.first().map_or(0, u8::to_ascii_lowercase);
        if !query.first_letter_allowed(first) {
            index = dict.end_of_prefix(index, &[first]).max(index + 1);
            valid = 0;
            continue;
        }
        let shared = word
            .iter()
            .zip(prev)
            .take_while(|(a, b)| a.eq_ignore_ascii_case(b))
            .count()
            .min(valid);
        let mut depth = shared;
        let mut pruned = None;
        let mut lower = [0u8; 64];
        let word_len = word.len().min(63);
        for (slot, b) in lower.iter_mut().zip(word) {
            *slot = b.to_ascii_lowercase();
        }
        let lower = &lower[..word_len];
        while depth < lower.len() {
            if depth + 1 > max_depth {
                pruned = Some(depth + 1);
                break;
            }
            depth += 1;
            let (above, rest) = rows.split_at_mut(depth * width);
            let row_prev = &above[(depth - 1) * width..];
            let row_prev2 = (depth >= 2).then(|| &above[(depth - 2) * width..(depth - 1) * width]);
            mins[depth] = query.fill_row(lower, depth, row_prev, row_prev2, &mut rest[..width]);
            // A row's cells come from the row above or, through a swap of
            // two letters, from the row two above; so the words under this
            // prefix are out of reach only when neither can lead back
            // under the limit.
            if mins[depth] > limit && mins[depth - 1].saturating_add(TRANSPOSE) > limit {
                pruned = Some(depth);
                break;
            }
        }
        valid = depth;
        prev = word;
        match pruned {
            Some(at) => {
                // Every following word that starts with these `at` letters
                // costs at least as much: skip them all.
                let prefix_len = at.min(lower.len());
                index = dict
                    .end_of_prefix(index, &lower[..prefix_len])
                    .max(index + 1);
            }
            None => {
                let cost = rows[depth * width + typed.len()];
                if cost > 0 && cost <= limit && accept(index) {
                    best.offer(Candidate {
                        score: cost + u16::from(dict.penalty(index)),
                        cost,
                        index,
                    });
                }
                index += 1;
            }
        }
    }
    best.into_vec()
}
