//! Typing-error costs for the suggestion engine: how unlikely each kind of
//! slip is on a phone keyboard, and one row of the edit-distance table that
//! [`super::search`] grows letter by letter while it walks the dictionary.
//!
//! Costs are whole numbers where [`FULL_EDIT`] is one ordinary mistake, so
//! sums are exact and orderings stable. A slip onto a neighbouring key costs
//! about half of one onto a far key; swapped letters, a missed or doubled
//! letter and a missed apostrophe are cheaper still, because those are the
//! mistakes fingers make on glass.
//!
//! Key positions follow the letters page of the keyboard in `layouts.rs`
//! (and `layouts_ios.rs`, which has the same letter geometry): one key pitch
//! per unit, the home row shifted half a key right, the bottom letter row a
//! key and a half (past Shift). A path decoder for swipe typing can reuse
//! [`key_center`] for the same reason.

use std::sync::OnceLock;

/// One ordinary mistake: a far-key substitution, an extra or missing letter.
pub const FULL_EDIT: u16 = 10;
/// Two letters typed in the wrong order ("teh" for "the").
pub const TRANSPOSE: u16 = 4;
/// Substitution onto a key that touches the intended one.
const NEIGHBOUR_KEY: u16 = 5;
/// Substitution onto a key one further out.
const NEAR_KEY: u16 = 8;
/// A doubled letter typed once ("adress") or a single one typed twice ("untill").
const DOUBLED_LETTER: u16 = 4;
/// An extra letter whose key touches the letter typed before or after it: one
/// finger landing on two keys.
const FAT_FINGER_EXTRA: u16 = 7;
/// An apostrophe left out ("dont" for "don't"): phones always restore it.
pub const MISSED_APOSTROPHE: u16 = 1;
/// An apostrophe typed where the word has none.
const EXTRA_APOSTROPHE: u16 = 5;

/// Centre of a letter key in key pitches (x right, y down), or `None` for a
/// character that isn't on the letters page.
pub fn key_center(c: u8) -> Option<(f64, f64)> {
    const ROWS: [(&[u8], f64); 3] = [(b"qwertyuiop", 0.0), (b"asdfghjkl", 0.5), (b"zxcvbnm", 1.5)];
    let c = c.to_ascii_lowercase();
    for (row, (letters, offset)) in ROWS.iter().enumerate() {
        if let Some(col) = letters.iter().position(|&l| l == c) {
            return Some((col as f64 + offset, row as f64));
        }
    }
    None
}

/// Distance between two keys' centres in key pitches, `None` when either
/// character has no key on the letters page.
fn key_distance(a: u8, b: u8) -> Option<f64> {
    let (ax, ay) = key_center(a)?;
    let (bx, by) = key_center(b)?;
    let (dx, dy) = (ax - bx, ay - by);
    Some((dx * dx + dy * dy).sqrt())
}

fn keys_touch(a: u8, b: u8) -> bool {
    key_distance(a, b).is_some_and(|d| d <= 1.2)
}

/// Cost of typing `typed` where the word has `wanted`.
pub fn substitution(wanted: u8, typed: u8) -> u16 {
    if wanted == typed {
        return 0;
    }
    match key_distance(wanted, typed) {
        Some(d) if d <= 1.2 => NEIGHBOUR_KEY,
        Some(d) if d <= 2.3 => NEAR_KEY,
        _ => FULL_EDIT,
    }
}

/// Cost of the word's letter `wanted` (at `wi`) being left out of what was typed.
fn missed(word: &[u8], wi: usize) -> u16 {
    let wanted = word[wi];
    if wanted == b'\'' {
        MISSED_APOSTROPHE
    } else if wi > 0 && word[wi - 1] == wanted {
        DOUBLED_LETTER
    } else {
        FULL_EDIT
    }
}

/// Cost of the typed letter at `ti` being extra.
fn extra(typed: &[u8], ti: usize) -> u16 {
    let c = typed[ti];
    if c == b'\'' {
        return EXTRA_APOSTROPHE;
    }
    let prev = ti.checked_sub(1).map(|p| typed[p]);
    let next = typed.get(ti + 1).copied();
    if prev == Some(c) {
        DOUBLED_LETTER
    } else if prev.is_some_and(|p| keys_touch(p, c)) || next.is_some_and(|n| keys_touch(n, c)) {
        FAT_FINGER_EXTRA
    } else {
        FULL_EDIT
    }
}

/// Table slot of a lower-case byte: letters 0..26, apostrophe 26, anything else 27.
fn slot(c: u8) -> usize {
    match c {
        b'a'..=b'z' => usize::from(c - b'a'),
        b'\'' => 26,
        _ => 27,
    }
}

/// [`substitution`] for every pair of table slots, built once: the search
/// fills millions of cells a second and a lookup keeps each one cheap.
fn substitution_table() -> &'static [[u8; 28]; 28] {
    static TABLE: OnceLock<[[u8; 28]; 28]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = [[FULL_EDIT as u8; 28]; 28];
        let chars = b"abcdefghijklmnopqrstuvwxyz'";
        for &a in chars {
            for &b in chars {
                // Costs are at most FULL_EDIT (10), so they fit a byte.
                table[slot(a)][slot(b)] = substitution(a, b) as u8;
            }
        }
        table
    })
}

/// A typed word prepared for many comparisons: its lower-case bytes, their
/// table slots and what each would cost as an extra letter.
pub struct Query {
    pub typed: Vec<u8>,
    slots: Vec<usize>,
    extra: Vec<u16>,
    sub: &'static [[u8; 28]; 28],
}

impl Query {
    /// `typed` must be lower case.
    pub fn new(typed: &[u8]) -> Query {
        Query {
            typed: typed.to_vec(),
            slots: typed.iter().map(|&c| slot(c)).collect(),
            extra: (0..typed.len()).map(|i| extra(typed, i)).collect(),
            sub: substitution_table(),
        }
    }

    /// Whether a word starting with `c` (lower case) is worth comparing.
    /// People rarely miss the first letter by more than a neighbouring key,
    /// so only words that start with the typed first letter, a key touching
    /// it, or the typed second letter (swapped or extra first letter) are
    /// searched; that skips most of the list.
    pub fn first_letter_allowed(&self, c: u8) -> bool {
        match self.typed.first() {
            None => true,
            Some(&t) => {
                c == t
                    || self.typed.get(1) == Some(&c)
                    || u16::from(self.sub[slot(c)][slot(t)]) <= NEIGHBOUR_KEY
            }
        }
    }

    /// Costs per row: one per typed prefix, empty one included.
    pub fn width(&self) -> usize {
        self.typed.len() + 1
    }

    /// The first row: each typed prefix before any of the word's letters,
    /// all of it extra.
    pub fn first_row(&self, row: &mut [u16]) {
        row[0] = 0;
        for j in 1..=self.typed.len() {
            row[j] = row[j - 1].saturating_add(self.extra[j - 1]);
        }
    }

    /// Fills `row` (the costs for the first `depth` letters of `word`
    /// against every typed prefix) from the two rows above it, and returns
    /// the row's smallest cost: once that passes the search's limit, no word
    /// that starts with these letters can come back under it.
    ///
    /// `word` is lower case; `prev2` is the row two above, when `depth >= 2`.
    pub fn fill_row(
        &self,
        word: &[u8],
        depth: usize,
        prev: &[u16],
        prev2: Option<&[u16]>,
        row: &mut [u16],
    ) -> u16 {
        let wi = depth - 1;
        let w = word[wi];
        let sub_row = &self.sub[slot(w)];
        let miss = missed(word, wi);
        let before = (wi >= 1).then(|| word[wi - 1]);
        row[0] = prev[0].saturating_add(miss);
        let mut best = row[0];
        for j in 1..=self.typed.len() {
            let t = self.typed[j - 1];
            let mut cost = prev[j - 1].saturating_add(u16::from(sub_row[self.slots[j - 1]]));
            cost = cost.min(prev[j].saturating_add(miss));
            cost = cost.min(row[j - 1].saturating_add(self.extra[j - 1]));
            if let (Some(p2), Some(b)) = (prev2, before) {
                if j >= 2 && w == self.typed[j - 2] && b == t && w != t {
                    cost = cost.min(p2[j - 2].saturating_add(TRANSPOSE));
                }
            }
            row[j] = cost;
            best = best.min(cost);
        }
        best
    }

    /// Full cost of typing this query for `word` (lower case), for the
    /// handful of words searched outside the dictionary walk (learned words).
    pub fn word_cost(&self, word: &[u8]) -> u16 {
        let width = self.width();
        let mut rows = vec![0u16; width * (word.len() + 1)];
        self.first_row(&mut rows[..width]);
        for depth in 1..=word.len() {
            let (above, rest) = rows.split_at_mut(depth * width);
            let prev = &above[(depth - 1) * width..];
            let prev2 = (depth >= 2).then(|| &above[(depth - 2) * width..(depth - 1) * width]);
            self.fill_row(word, depth, prev, prev2, &mut rest[..width]);
        }
        rows[word.len() * width + self.typed.len()]
    }
}
