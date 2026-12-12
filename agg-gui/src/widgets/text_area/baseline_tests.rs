//! Tests of the undo history's baseline (`undo_baseline.rs`) and of the
//! room a text area's buffer keeps (`undo.rs`, `buffer_capacity`): after
//! any run of edits followed span by span the baseline is the buffer's text,
//! a keystroke after a jump across a large text copies a window around it
//! rather than the text, and neither the buffer nor the baseline's copy
//! doubles on the first keys typed into a large text.

use std::sync::Arc;

use super::undo_baseline::Baseline;
use super::*;
use crate::event::{Event, Key, Modifiers};
use crate::widget::Widget;
use crate::widgets::text_field_core::TextEditState;

fn font() -> Arc<Font> {
    Arc::new(
        Font::from_slice(include_bytes!("../../../../demo/assets/CascadiaCode.ttf")).expect("font"),
    )
}

fn key(ta: &mut TextArea, k: Key, ctrl: bool) {
    ta.on_event(&Event::KeyDown {
        key: k,
        modifiers: Modifiers {
            ctrl,
            ..Modifiers::default()
        },
    });
}

/// A large text, a few lines repeated.
fn large(bytes: usize) -> String {
    let line = "let value = compute(alpha, beta); // a line of code\n";
    line.repeat(bytes / line.len() + 1)
}

#[test]
fn the_first_keys_into_a_large_text_do_not_double_the_buffer() {
    let text = large(4 << 20);
    let len = text.len();
    let mut ta = TextArea::new(font()).with_text(text);
    ta.layout(Size::new(400.0, 300.0));
    let cap = ta.edit.borrow().text.capacity();
    assert!(cap >= len + len / 8, "room for edits: {cap} for {len}");
    assert!(cap <= len + len / 8 + 64, "no more than an eighth: {cap}");
    ta.on_event(&Event::FocusGained);
    for c in "typed".chars() {
        key(&mut ta, Key::Char(c), false);
    }
    assert_eq!(ta.edit.borrow().text.capacity(), cap, "grown in place");
    // Text set as a baseline gets the same room.
    let new = large(2 << 20);
    ta.set_text_as_undo_baseline(&new, 0);
    assert!(ta.edit.borrow().text.capacity() >= new.len() + new.len() / 8);
}

#[test]
fn a_key_after_a_jump_across_a_large_text_copies_a_window_not_the_text() {
    let text = large(4 << 20);
    let mut ta = TextArea::new(font()).with_text(text);
    ta.layout(Size::new(400.0, 300.0));
    ta.on_event(&Event::FocusGained);
    key(&mut ta, Key::Home, true);
    key(&mut ta, Key::Char('a'), false);
    let (base_before, _) = ta.history.inner().undo.baseline_bytes();
    key(&mut ta, Key::End, true);
    for c in "bcd".chars() {
        key(&mut ta, Key::Char(c), false);
    }
    let (base, windows) = ta.history.inner().undo.baseline_bytes();
    assert_eq!(base, base_before, "the copy is not taken again");
    assert!(windows < 64, "{windows} bytes of windows");
    let history = ta.history.inner();
    assert!(!history.undo.differs_from_baseline(&ta.edit.borrow().text));
}

/// A small deterministic generator.
struct Lcg(u64);

impl Lcg {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n.max(1) as u64) as usize
    }
}

fn floor(text: &str, mut at: usize) -> usize {
    at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

#[test]
fn the_baseline_is_the_buffer_after_any_run_of_edits() {
    let pieces = ["", "a", "é", "日本", "\n", "longer piece of text ", "x"];
    for seed in [1u64, 7, 99, 2024] {
        let mut rng = Lcg(seed);
        let mut st = TextEditState {
            text: large(20_000),
            cursor: 0,
            anchor: 0,
            epoch: 1,
        };
        let mut baseline = Baseline::new(&st);
        for step in 0..400 {
            // One to four edits at once, near each other or far apart.
            let mut spans = Vec::new();
            for _ in 0..1 + rng.below(4) {
                let a = floor(&st.text, rng.below(st.text.len() + 1));
                let b = floor(&st.text, a + rng.below(30)).max(a);
                let piece = pieces[rng.below(pieces.len())];
                st.text.replace_range(a..b, piece);
                spans.push((a, b - a, piece.len()));
            }
            st.epoch += 1;
            baseline.follow(spans, None, &st);
            assert!(baseline.text_is(&st.text), "seed {seed} step {step}");
            assert_eq!(baseline.text(), st.text, "seed {seed} step {step}");
            assert!(baseline.diff_to(&st.text).is_none());
        }
    }
}

#[test]
fn a_buffer_made_with_headroom_has_room_for_edits() {
    let text = large(1 << 20);
    let buf = crate::text_with_headroom(&text);
    assert_eq!(buf, text);
    assert!(buf.capacity() >= text.len() + text.len() / 8);
    let mut own = text.clone();
    crate::reserve_text_headroom(&mut own);
    assert!(own.capacity() >= text.len() + text.len() / 8);
}

#[test]
fn a_buffer_sized_before_its_text_needs_no_more_room() {
    // An app reading a file straight into a buffer sizes it from the file's
    // length; the area then finds the room it keeps already there.
    let text = large(1 << 20);
    assert_eq!(
        crate::text_buffer_capacity(text.len()),
        text.len() + text.len() / 8
    );
    assert_eq!(
        crate::text_buffer_capacity(1 << 30),
        (1 << 30) + (16 << 20),
        "at most 16 MB of room"
    );
    let mut own = String::with_capacity(crate::text_buffer_capacity(text.len()));
    own.push_str(&text);
    let capacity = own.capacity();
    crate::reserve_text_headroom(&mut own);
    assert_eq!(own.capacity(), capacity, "no second allocation");
}
