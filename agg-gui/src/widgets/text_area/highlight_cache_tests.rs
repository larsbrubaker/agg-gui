//! Unit tests for the stateful highlighter's per-line cache
//! (`highlight_cache.rs`): the line index follows edits exactly as a fresh
//! index would, block comments carry across lines, an edit stops
//! re-highlighting where the state settles, and the cached result always
//! equals highlighting the whole text from scratch. The widget-level tests
//! (laziness, repaint coverage) are `stateful_highlight_tests.rs`.

use std::cell::Cell;
use std::rc::Rc;

use super::highlight_cache::{HighlightEngine, StateCache};
use super::line_index::{LineIndex, LineSplice};
use super::stateful_highlight::{HighlightSpan, StatefulHighlighter};
use super::text_edit::diff;
use crate::color::Color;

pub(super) const COMMENT: Color = Color::rgb(0.4, 0.5, 0.6);

/// `/* … */` block comments, the state being "inside one". Counts its calls.
pub(super) struct BlockComments(pub(super) Rc<Cell<u64>>);

impl StatefulHighlighter for BlockComments {
    type State = bool;
    fn highlight_line(&self, line: &str, state_in: &bool) -> (Vec<HighlightSpan>, bool) {
        self.0.set(self.0.get() + 1);
        block_comment_spans(line, *state_in)
    }
}

/// The tokenizer behind [`BlockComments`], shared with the from-scratch
/// reference in these tests.
pub(super) fn block_comment_spans(line: &str, mut inside: bool) -> (Vec<HighlightSpan>, bool) {
    let mut out = Vec::new();
    let mut i = 0;
    while i < line.len() {
        if inside {
            let start = i;
            match line[i..].find("*/") {
                Some(p) => {
                    i += p + 2;
                    inside = false;
                }
                None => i = line.len(),
            }
            out.push((start, i, COMMENT));
        } else {
            match line[i..].find("/*") {
                Some(p) => {
                    i += p;
                    inside = true;
                    out.push((i, i + 2, COMMENT));
                    i += 2;
                }
                None => break,
            }
        }
    }
    (merge_adjacent(out), inside)
}

fn merge_adjacent(spans: Vec<HighlightSpan>) -> Vec<HighlightSpan> {
    let mut out: Vec<HighlightSpan> = Vec::new();
    for s in spans {
        match out.last_mut() {
            Some(last) if last.1 == s.0 => last.1 = s.1,
            _ => out.push(s),
        }
    }
    out
}

/// Move `index`, which holds `old` (or nothing yet), to `new` by the bytes
/// that changed, as the word wrap moves it by the edits it is told of
/// (`wrap_cache.rs`). Returns which lines changed (all of them when the
/// index is built), `None` when the text is the same.
fn apply(index: &mut LineIndex, old: &str, new: &str) -> Option<LineSplice> {
    if !index.is_built() {
        index.reset(new);
        return Some(LineSplice {
            first: 0,
            old_end: 0,
            new_end: index.line_count(),
        });
    }
    let edit = diff(old, new)?;
    let span = (
        edit.at,
        edit.at + edit.removed.len(),
        edit.at + edit.inserted.len(),
    );
    index.apply_span(new, span, &mut |_, _, _| None, &mut |_, _, _| None)
}

/// A cache with the line index it follows and the text indexed, as the
/// widget pairs them (the index being the word wrap's there,
/// `wrap_cache.rs`, and the text the buffer).
struct Indexed {
    index: LineIndex,
    text: String,
    cache: StateCache<BlockComments>,
}

impl Indexed {
    /// Move the index to `text` and hand the cache the edit.
    fn sync(&mut self, text: &str) {
        self.cache.check_made_under();
        if let Some(splice) = apply(&mut self.index, &self.text, text) {
            self.cache.follow(splice);
        }
        self.text = text.to_string();
    }
    fn highlight_through(&mut self, upto: usize) -> Option<(usize, usize)> {
        self.cache.highlight_through(&self.index, &self.text, upto)
    }
    fn spans(&self, i: usize) -> Option<&[HighlightSpan]> {
        self.cache.spans(i)
    }
    fn index(&self) -> &LineIndex {
        &self.index
    }
    /// Source line `i` of the text.
    fn line(&self, i: usize) -> &str {
        self.index.line(&self.text, i)
    }
}

fn cache(calls: &Rc<Cell<u64>>) -> Indexed {
    Indexed {
        index: LineIndex::default(),
        text: String::new(),
        cache: StateCache::new(BlockComments(Rc::clone(calls))),
    }
}

/// Sync `cache` to `text` and highlight every line.
fn sync_all(cache: &mut Indexed, text: &str, _epoch: u64) {
    cache.sync(text);
    cache.highlight_through(usize::MAX);
}

/// Every line's spans, as the cache has them.
fn cached_spans(cache: &Indexed) -> Vec<Vec<HighlightSpan>> {
    (0..cache.index().line_count())
        .map(|i| cache.spans(i).expect("highlighted").to_vec())
        .collect()
}

/// Every line's spans, highlighting `text` from the top with no cache.
fn reference_spans(text: &str) -> Vec<Vec<HighlightSpan>> {
    let mut state = false;
    text.split('\n')
        .map(|line| {
            let (spans, out) = block_comment_spans(line, state);
            state = out;
            spans
        })
        .collect()
}

fn is_comment(cache: &Indexed, line: usize) -> bool {
    let len = cache.line(line).len();
    cache.spans(line) == Some(&[(0, len, COMMENT)][..])
}

#[test]
fn line_index_follows_edits_like_a_fresh_index() {
    let edits: &[(&str, &str)] = &[
        ("", "a"),
        ("a", ""),
        ("one\ntwo\nthree", "one\ntwo\nthree"),
        ("one\ntwo\nthree", "one\ntwX\nthree"),
        ("one\ntwo\nthree", "one\nt\nw\no\nthree"),
        ("one\ntwo\nthree", "one\nthree"),
        ("one\ntwo\nthree", "one\ntwo\nthree\n"),
        ("one\ntwo\nthree\n", "one\ntwo\nthree"),
        ("\n\n\n", "\n\n"),
        ("\n\n", "\n\n\n"),
        ("ab\nab\nab", "ab\nab\nab\nab"),
        ("x\ny", "\nx\ny"),
        ("héllo\nwörld", "hèllo\nwörld"),
        ("héllo\nwörld", "héllo\nwórld"),
        ("日本\n語", "日本語"),
        ("a\nb\nc\nd\ne", "a\nb\nXc\nd\ne"),
    ];
    for &(old, new) in edits {
        let mut index = LineIndex::default();
        index.reset(old);
        let splice = apply(&mut index, old, new);
        let mut fresh = LineIndex::default();
        fresh.reset(new);
        assert_eq!(
            index.starts(),
            fresh.starts(),
            "starts after {old:?} -> {new:?}"
        );
        for i in 0..fresh.starts().len() {
            assert_eq!(
                index.line(new, i),
                fresh.line(new, i),
                "line {i} after {old:?} -> {new:?}"
            );
        }
        match splice {
            None => assert_eq!(old, new),
            Some(s) => {
                let old_n = old.split('\n').count();
                let new_n = new.split('\n').count();
                assert_eq!(old_n - s.old_end, new_n - s.new_end, "kept tail {old:?}");
                let old_lines: Vec<&str> = old.split('\n').collect();
                let new_lines: Vec<&str> = new.split('\n').collect();
                assert_eq!(old_lines[..s.first], new_lines[..s.first], "head {old:?}");
                assert_eq!(
                    old_lines[s.old_end..],
                    new_lines[s.new_end..],
                    "tail {old:?}"
                );
            }
        }
    }
}

#[test]
fn a_block_comment_opened_then_closed_colours_the_lines_between() {
    let calls = Rc::new(Cell::new(0));
    let mut c = cache(&calls);
    sync_all(&mut c, "code\nx /* open\ninside\nstill */ y\nafter", 1);
    assert_eq!(c.spans(0), Some(&[][..]), "before the comment: plain");
    assert_eq!(
        c.spans(1),
        Some(&[(2, 9, COMMENT)][..]),
        "from the opener on"
    );
    assert!(
        is_comment(&c, 2),
        "a line inside the comment is all comment"
    );
    assert_eq!(c.spans(3), Some(&[(0, 8, COMMENT)][..]), "up to the closer");
    assert_eq!(c.spans(4), Some(&[][..]), "after the comment: plain");
}

#[test]
fn typing_an_opener_recolours_the_lines_below_and_deleting_it_restores_them() {
    let calls = Rc::new(Cell::new(0));
    let mut c = cache(&calls);
    let text = "a\nb\nc\nd */\ne";
    sync_all(&mut c, text, 1);
    let before = cached_spans(&c);
    assert!(!is_comment(&c, 2));

    sync_all(&mut c, "/*a\nb\nc\nd */\ne", 2);
    assert!(is_comment(&c, 1) && is_comment(&c, 2), "b and c are inside");
    assert_eq!(c.spans(3), Some(&[(0, 4, COMMENT)][..]), "d closes it");
    assert_eq!(c.spans(4), Some(&[][..]), "e is past the closer");

    sync_all(&mut c, text, 3);
    assert_eq!(
        cached_spans(&c),
        before,
        "deleting the opener restores every line"
    );
}

#[test]
fn an_edit_that_keeps_the_state_rehighlights_one_line() {
    let calls = Rc::new(Cell::new(0));
    let mut c = cache(&calls);
    let mut text: String = (0..10_000).map(|i| format!("line {i} /* c */\n")).collect();
    sync_all(&mut c, &text, 1);
    assert_eq!(
        calls.get(),
        10_001,
        "the first pass highlights every line once"
    );

    calls.set(0);
    let middle = text.find("line 5000 ").expect("line 5000") + 5;
    text.insert_str(middle, "zz"); // into the number, away from the comment
    sync_all(&mut c, &text, 2);
    assert_eq!(calls.get(), 1, "only the edited line is highlighted again");
    assert_eq!(cached_spans(&c), reference_spans(&text));
}

#[test]
fn highlighting_stops_at_the_requested_line() {
    let calls = Rc::new(Cell::new(0));
    let mut c = cache(&calls);
    let text: String = (0..1_000).map(|i| format!("{i}\n")).collect();
    c.sync(&text);
    assert_eq!(c.highlight_through(9), Some((0, 9)));
    assert_eq!(calls.get(), 10);
    assert!(c.spans(10).is_none(), "line 10 is not highlighted yet");
    assert_eq!(c.highlight_through(9), None, "nothing more to do");
    assert_eq!(c.highlight_through(19), Some((10, 19)), "continues lazily");
    assert_eq!(calls.get(), 20);
}

#[test]
fn a_state_change_below_the_highlighted_lines_is_caught_when_they_are_reached() {
    let calls = Rc::new(Cell::new(0));
    let mut c = cache(&calls);
    let mut text: String = (0..100).map(|i| format!("l{i}\n")).collect();
    sync_all(&mut c, &text, 1);
    // Open a comment on line 0, highlight only the top 10 lines, then open
    // another edit above: the lines past 10 still hold the old chain.
    text.insert_str(0, "/*");
    c.sync(&text);
    c.highlight_through(10);
    text.insert(30, 'q');
    c.sync(&text);
    c.highlight_through(usize::MAX);
    assert_eq!(cached_spans(&c), reference_spans(&text));
}

#[test]
fn the_cache_always_matches_highlighting_from_scratch() {
    // A fixed pseudo-random walk of inserts and deletes of comment markers,
    // newlines and letters, each followed by a partial and then a full pass.
    let calls = Rc::new(Cell::new(0));
    let mut c = cache(&calls);
    let mut text = String::from("alpha\nbeta /* x\ngamma\ndelta */ y\nepsilon\n");
    let pieces = ["/*", "*/", "\n", "k", "é", " "];
    let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    for epoch in 1..400u64 {
        let boundaries: Vec<usize> = (0..=text.len())
            .filter(|&i| text.is_char_boundary(i))
            .collect();
        let at = boundaries[next(boundaries.len())];
        if next(3) == 0 && at < text.len() {
            let end = boundaries
                [(boundaries.partition_point(|&b| b <= at) + next(4)).min(boundaries.len() - 1)];
            text.replace_range(at..end.max(at), "");
        } else {
            text.insert_str(at, pieces[next(pieces.len())]);
        }
        c.sync(&text);
        c.highlight_through(next(8));
        if epoch % 3 == 0 {
            c.highlight_through(usize::MAX);
            assert_eq!(
                cached_spans(&c),
                reference_spans(&text),
                "after edit {epoch}"
            );
        }
    }
}
