//! [`Edit`]: one replacement in a [`TextArea`](super::TextArea)'s text, as
//! the undo history (`undo_stack.rs`) records it: where it starts, the text
//! it took out and the text it put in. An undo step is a list of these,
//! applied in order to redo and taken back in reverse order to undo, so a
//! step costs the bytes it changed, not a copy of the whole text.
//!
//! The edit funnels (`edit_ops.rs`) write the buffer through
//! [`replace_recorded`], which hands back the edit it made; a change made
//! some other way (from outside the area, or by a key-chord intercept) is
//! found by [`diff`], which compares the text before and after once, by
//! their common prefix and suffix, and describes the change as one
//! replacement of the middle (the whole text, when nothing is shared).

use std::ops::Range;

/// Length of the common prefix of `a` and `b` in bytes, compared a block at a
/// time so a large unchanged text costs a few `memcmp`s.
pub(super) fn common_prefix(a: &[u8], b: &[u8]) -> usize {
    const BLOCK: usize = 64;
    let max = a.len().min(b.len());
    let mut i = 0;
    while i + BLOCK <= max && a[i..i + BLOCK] == b[i..i + BLOCK] {
        i += BLOCK;
    }
    while i < max && a[i] == b[i] {
        i += 1;
    }
    i
}

/// Length of the common suffix of `a` and `b`, at most `max` bytes.
pub(super) fn common_suffix(a: &[u8], b: &[u8], max: usize) -> usize {
    const BLOCK: usize = 64;
    let (la, lb) = (a.len(), b.len());
    let mut n = 0;
    while n + BLOCK <= max && a[la - n - BLOCK..la - n] == b[lb - n - BLOCK..lb - n] {
        n += BLOCK;
    }
    while n < max && a[la - n - 1] == b[lb - n - 1] {
        n += 1;
    }
    n
}

/// [`diff`] of a text made of `old`'s parts, in order, against `new`, as
/// `(at, removed bytes, inserted bytes)`, without putting the parts
/// together. `None` when the texts are the same.
pub(super) fn diff_parts(old: &[&str], new: &str) -> Option<(usize, usize, usize)> {
    let nb = new.as_bytes();
    let (ol, nl) = (old.iter().map(|p| p.len()).sum::<usize>(), nb.len());
    let mut p = 0;
    for part in old {
        let b = part.as_bytes();
        let n = common_prefix(b, nb.get(p..).unwrap_or(&[]));
        p += n;
        if n < b.len() {
            break;
        }
    }
    if p == ol && p == nl {
        return None;
    }
    // The old text's byte at `i`, for its char boundaries.
    let old_byte = |mut i: usize| {
        for part in old {
            match part.as_bytes().get(i) {
                Some(&b) => return Some(b),
                None => i -= part.len(),
            }
        }
        None
    };
    let old_boundary = |i: usize| old_byte(i).is_none_or(|b| b & 0xC0 != 0x80);
    // The prefix is pulled back to a char boundary before the suffix is
    // measured, as `diff` does, so the suffix may reach as far as it does
    // there.
    while !(old_boundary(p) && new.is_char_boundary(p)) {
        p -= 1;
    }
    let max = ol.min(nl) - p;
    let mut s = 0;
    for part in old.iter().rev() {
        let b = part.as_bytes();
        let rest = nb.get(..nl - s).unwrap_or(&[]);
        let n = common_suffix(b, rest, (max - s).min(b.len()));
        s += n;
        if n < b.len() || s == max {
            break;
        }
    }
    while !(old_boundary(ol - s) && new.is_char_boundary(nl - s)) {
        s -= 1;
    }
    Some((p, ol - s - p, nl - s - p))
}

/// One replacement: at byte `at`, `removed` was taken out and `inserted` put
/// in its place. Both ends are char boundaries of the texts before and after.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Edit {
    pub(super) at: usize,
    pub(super) removed: String,
    pub(super) inserted: String,
}

impl Edit {
    /// Whether the edit leaves the text as it was.
    pub(super) fn is_noop(&self) -> bool {
        self.removed == self.inserted
    }

    /// Bytes of text the edit holds.
    pub(super) fn bytes(&self) -> usize {
        self.removed.len() + self.inserted.len()
    }

    /// Apply the edit to `text`, when `text` holds `removed` at `at`;
    /// `false` (and `text` untouched) when it does not, which means the text
    /// is not the one the edit was recorded on.
    pub(super) fn apply(&self, text: &mut String) -> bool {
        let end = self.at + self.removed.len();
        if text.get(self.at..end) != Some(self.removed.as_str()) {
            return false;
        }
        text.replace_range(self.at..end, &self.inserted);
        true
    }

    /// Take the edit back in `text`, when `text` holds `inserted` at `at`;
    /// `false` (and `text` untouched) otherwise.
    pub(super) fn revert(&self, text: &mut String) -> bool {
        let end = self.at + self.inserted.len();
        if text.get(self.at..end) != Some(self.inserted.as_str()) {
            return false;
        }
        text.replace_range(self.at..end, &self.removed);
        true
    }

    /// Fold `next`, the edit made right after this one, into this one when
    /// the two touch as a run of typing or deleting does: `next` inserting
    /// where this one's insertion ends, or deleting just before or at the
    /// end of it. Returns whether it did.
    pub(super) fn absorb(&mut self, next: &Edit) -> bool {
        let end = self.at + self.inserted.len();
        if next.removed.is_empty() && next.at == end {
            // Typing on: the insertion grows.
            self.inserted.push_str(&next.inserted);
            return true;
        }
        if !next.inserted.is_empty() {
            return false;
        }
        let r = next.removed.len();
        if next.at + r == end && r <= self.inserted.len() {
            // Backspace into what this edit inserted.
            self.inserted.truncate(self.inserted.len() - r);
            return true;
        }
        if self.inserted.is_empty() && next.at + r == self.at {
            // A Backspace run: the removal grows to the left.
            self.removed.insert_str(0, &next.removed);
            self.at = next.at;
            return true;
        }
        if self.inserted.is_empty() && next.at == self.at {
            // A Delete run: the removal grows to the right.
            self.removed.push_str(&next.removed);
            return true;
        }
        false
    }
}

/// Replace `range` of `text` with `with`, returning the edit made. `range`
/// must lie on char boundaries of `text` (as every funnel's does).
pub(super) fn replace_recorded(text: &mut String, range: Range<usize>, with: &str) -> Edit {
    let removed = text[range.clone()].to_string();
    text.replace_range(range.clone(), with);
    Edit {
        at: range.start,
        removed,
        inserted: with.to_string(),
    }
}

/// The one replacement that turns `old` into `new`: everything between
/// their common prefix and common suffix, both pulled back to char
/// boundaries. `None` when the texts are the same. The history compares a
/// text kept in parts with [`diff_parts`] (`undo_baseline.rs`); the tests
/// compare whole texts with this.
#[cfg(test)]
pub(super) fn diff(old: &str, new: &str) -> Option<Edit> {
    let (ob, nb) = (old.as_bytes(), new.as_bytes());
    if ob == nb {
        return None;
    }
    let (ol, nl) = (ob.len(), nb.len());
    let mut p = common_prefix(ob, nb);
    while !(old.is_char_boundary(p) && new.is_char_boundary(p)) {
        p -= 1;
    }
    let mut s = common_suffix(ob, nb, ol.min(nl) - p);
    while !(old.is_char_boundary(ol - s) && new.is_char_boundary(nl - s)) {
        s -= 1;
    }
    Some(Edit {
        at: p,
        removed: old[p..ol - s].to_string(),
        inserted: new[p..nl - s].to_string(),
    })
}
