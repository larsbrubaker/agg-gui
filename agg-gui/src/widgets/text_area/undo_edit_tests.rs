//! Tests for the edit-based undo history (`undo_stack.rs`, `text_edit.rs`,
//! `undo_baseline.rs`): hundreds of random edits of every kind (typing,
//! deletes, word deletes, paste over a selection, Enter, indent and outdent,
//! a key chord's own edit, outside writes, text set without a step, undo and
//! redo between them) undo and redo through exactly the texts they made, and
//! a keystroke into a large text costs the bytes it changed, not a copy.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use super::text_edit::{diff, Edit};
use super::*;
use crate::widget::Widget;

const FONT_BYTES: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(FONT_BYTES).expect("font"))
}

/// A small deterministic generator (xorshift), so a failure repeats.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn key(ta: &mut TextArea, key: Key, modifiers: Modifiers) {
    ta.on_event(&Event::KeyDown { key, modifiers });
}

fn plain() -> Modifiers {
    Modifiers::default()
}

fn ctrl() -> Modifiers {
    Modifiers {
        ctrl: true,
        ..Modifiers::default()
    }
}

/// Text pieces the random edits insert, multi-byte characters included.
const PIECES: &[&str] = &["a", "word", " ", "é", "日本", "🙂", "\n", "x\ny", "    "];

/// A random char-boundary offset into `text`.
fn offset(rng: &mut Rng, text: &str) -> usize {
    let floor = crate::widgets::text_field_core::floor_char_boundary;
    floor(text, rng.below(text.len() + 1))
}

/// What the test expects a step to undo to and redo to.
struct Expected {
    undo: Vec<(String, String)>,
    redo: Vec<(String, String)>,
}

impl Expected {
    fn push(&mut self, before: String, after: String) {
        self.redo.clear();
        self.undo.push((before, after));
        if self.undo.len() > MAX_UNDO_STEPS {
            self.undo.remove(0);
        }
    }
}

/// One random action on `ta`: an edit, an outside write, text set without a
/// step, or an undo or redo. Checks undo and redo against `expected` as it
/// goes.
fn random_action(ta: &mut TextArea, rng: &mut Rng, expected: &mut Expected) {
    let before = ta.text();
    let (a, c) = (offset(rng, &before), offset(rng, &before));
    let choice = rng.below(14);
    match choice {
        0 => {
            ta.undo();
            if let Some((b, a)) = expected.undo.pop() {
                assert_eq!(ta.text(), b, "undo");
                expected.redo.push((b, a));
            }
            return;
        }
        1 => {
            ta.redo();
            if let Some((b, a)) = expected.redo.pop() {
                assert_eq!(ta.text(), a, "redo");
                expected.undo.push((b, a));
            }
            return;
        }
        2 => {
            // Text set without a step: undo jumps back past it.
            let mut text = before.clone();
            text.insert_str(a, PIECES[rng.below(PIECES.len())]);
            ta.set_text(&text);
            return;
        }
        3 => {
            // An outside write, recorded as its own step.
            let piece = PIECES[rng.below(PIECES.len())];
            let edit = ta.edit_state();
            {
                let mut st = edit.borrow_mut();
                let (lo, hi) = (a.min(c), a.max(c));
                st.text.replace_range(lo..hi, piece);
                st.cursor = st.cursor.min(st.text.len());
                st.anchor = st.anchor.min(st.text.len());
                st.cursor =
                    crate::widgets::text_field_core::floor_char_boundary(&st.text, st.cursor);
                st.anchor =
                    crate::widgets::text_field_core::floor_char_boundary(&st.text, st.anchor);
                st.note_text_change();
            }
            ta.history().record_outside_change();
        }
        _ => {
            ta.break_undo_group();
            let collapsed = rng.below(2) == 0;
            ta.set_anchor_and_caret(if collapsed { c } else { a }, c);
            match choice {
                4 | 5 => key(
                    ta,
                    Key::Char("ab é日🙂".chars().nth(rng.below(6)).unwrap_or('a')),
                    plain(),
                ),
                6 => key(ta, Key::Backspace, plain()),
                7 => key(ta, Key::Delete, plain()),
                8 => key(ta, Key::Backspace, ctrl()),
                9 => key(ta, Key::Delete, ctrl()),
                10 => key(ta, Key::Enter, plain()),
                11 => key(
                    ta,
                    Key::Tab,
                    Modifiers {
                        shift: rng.below(2) == 0,
                        ..Modifiers::default()
                    },
                ),
                12 => {
                    ta.on_event(&Event::TextInput {
                        text: PIECES[rng.below(PIECES.len())].to_string(),
                    });
                }
                _ => key(ta, Key::Char('u'), ctrl()),
            }
        }
    }
    let after = ta.text();
    if after != before {
        expected.push(before, after);
    }
}

/// A key chord that upper-cases the text from outside the funnels, so the
/// history must find the edit by comparing texts.
fn with_upper_case_chord(ta: TextArea) -> TextArea {
    let edit = ta.edit_state();
    ta.with_key_intercept(move |key, modifiers| {
        if *key != Key::Char('u') || !modifiers.ctrl {
            return false;
        }
        let mut st = edit.borrow_mut();
        let lo = st.cursor.min(st.anchor);
        let hi = st.cursor.max(st.anchor);
        let upper = st.text[lo..hi].to_uppercase();
        st.text.replace_range(lo..hi, &upper);
        st.cursor = lo + upper.len();
        st.anchor = st.cursor;
        st.note_text_change();
        true
    })
}

fn random_run(seed: u64, actions: usize) {
    let start = "fn main() {\n    let a = 1;\n}\n// é 日本 🙂\n".repeat(3);
    let mut ta = with_upper_case_chord(TextArea::new(font()).with_text(&start));
    ta.history().set_byte_budget(usize::MAX);
    ta.layout(Size::new(400.0, 300.0));
    ta.on_event(&Event::FocusGained);
    let mut rng = Rng(seed);
    let mut expected = Expected {
        undo: Vec::new(),
        redo: Vec::new(),
    };
    for _ in 0..actions {
        random_action(&mut ta, &mut rng, &mut expected);
        assert_eq!(
            ta.history().step_count(),
            expected.undo.len(),
            "seed {seed}"
        );
        assert_eq!(
            ta.history().redo_step_count(),
            expected.redo.len(),
            "seed {seed}"
        );
    }
    // Undo everything, then redo everything, through every text.
    let mut undone = Vec::new();
    while let Some((before, after)) = expected.undo.pop() {
        assert!(ta.can_undo(), "seed {seed}");
        ta.undo();
        assert_eq!(ta.text(), before, "seed {seed}: undo");
        undone.push((before, after));
    }
    assert!(!ta.can_undo(), "seed {seed}");
    // Redo takes the oldest undone step first, then the steps undone before.
    for (_, after) in undone.iter().rev().chain(expected.redo.iter().rev()) {
        assert!(ta.can_redo(), "seed {seed}");
        ta.redo();
        assert_eq!(&ta.text(), after, "seed {seed}: redo");
    }
    assert!(!ta.can_redo(), "seed {seed}");
}

#[test]
fn hundreds_of_random_edits_undo_and_redo_through_every_text() {
    for seed in [
        0x9E37_79B9_7F4A_7C15,
        0x2545_F491_4F6C_DD1D,
        12345,
        987_654_321,
    ] {
        random_run(seed, 400);
    }
}

#[test]
fn a_keystroke_in_a_ten_megabyte_text_costs_its_own_bytes() {
    let line = "    let value = compute(alpha, beta); // a note\n";
    let text = line.repeat(10 * 1024 * 1024 / line.len());
    let history = TextAreaHistory::new(Rc::new(RefCell::new(TextEditState {
        text: text.clone(),
        cursor: text.len() / 2,
        anchor: text.len() / 2,
        epoch: 0,
    })));
    let mut ta = TextArea::new(font()).with_history(history.clone());
    ta.layout(Size::new(800.0, 600.0));
    ta.on_event(&Event::FocusGained);
    let start = history.memory_bytes();
    for i in 0..50 {
        ta.break_undo_group();
        key(
            &mut ta,
            Key::Char(if i % 2 == 0 { 'x' } else { ' ' }),
            plain(),
        );
    }
    assert_eq!(history.step_count(), 50);
    let grown = history.memory_bytes() - start;
    assert!(grown <= 50 * 8, "50 keystrokes hold {grown} bytes");
    for _ in 0..50 {
        ta.undo();
    }
    assert!(ta.text() == text, "undo puts the text back");
    for _ in 0..50 {
        ta.redo();
    }
    assert_eq!(ta.text().len(), text.len() + 50);
}

#[test]
fn diff_finds_the_changed_middle_on_char_boundaries() {
    assert_eq!(diff("abc", "abc"), None);
    let edit = diff("hello world", "hello brave world").expect("a change");
    assert_eq!(
        (edit.at, edit.removed.as_str(), edit.inserted.as_str()),
        (6, "", "brave ")
    );
    // "é" and "è" share their first byte: the edit starts on the boundary.
    let edit = diff("aé", "aè").expect("a change");
    assert_eq!(
        (edit.at, edit.removed.as_str(), edit.inserted.as_str()),
        (1, "é", "è")
    );
    let edit = diff("", "new").expect("a change");
    assert_eq!((edit.at, edit.inserted.as_str()), (0, "new"));
    let mut text = "aé".to_string();
    assert!(edit_round_trip(&mut text, "aè"));
}

/// Diff `text` against `new`, apply and revert the edit.
fn edit_round_trip(text: &mut String, new: &str) -> bool {
    let Some(edit) = diff(text, new) else {
        return text == new;
    };
    let old = text.clone();
    edit.apply(text) && text == new && edit.revert(text) && *text == old
}

#[test]
fn an_edit_refuses_text_it_was_not_made_on() {
    let edit = Edit {
        at: 1,
        removed: "b".to_string(),
        inserted: "XY".to_string(),
    };
    let mut text = "abc".to_string();
    assert!(edit.apply(&mut text));
    assert_eq!(text, "aXYc");
    assert!(
        !edit.apply(&mut text),
        "the text no longer holds \"b\" there"
    );
    assert_eq!(text, "aXYc");
    assert!(edit.revert(&mut text));
    assert_eq!(text, "abc");
    assert!(!edit.revert(&mut text));
}

#[test]
fn runs_of_typing_and_deleting_grow_one_edit() {
    let at = |at: usize, removed: &str, inserted: &str| Edit {
        at,
        removed: removed.to_string(),
        inserted: inserted.to_string(),
    };
    let mut typed = at(3, "sel", "a");
    assert!(typed.absorb(&at(4, "", "b")));
    assert_eq!(typed, at(3, "sel", "ab"));
    let mut back = at(5, "e", "");
    assert!(back.absorb(&at(4, "d", "")));
    assert_eq!(back, at(4, "de", ""));
    let mut forward = at(5, "e", "");
    assert!(forward.absorb(&at(5, "f", "")));
    assert_eq!(forward, at(5, "ef", ""));
    assert!(!at(3, "", "a").absorb(&at(9, "", "b")), "apart");
}

#[test]
fn the_baseline_follows_edits_far_apart_and_compares_without_a_copy() {
    let text = "0123456789".repeat(300_000);
    let mut st = TextEditState {
        text: text.clone(),
        ..TextEditState::default()
    };
    let mut baseline = super::undo_baseline::Baseline::new(&st);
    let mut edits = Vec::new();
    for at in [5, 2_999_000, 10, 1_500_000] {
        let edit = super::text_edit::replace_recorded(&mut st.text, at..at + 1, "é");
        st.note_text_change();
        baseline.follow_applied(std::slice::from_ref(&edit), &st);
        edits.push(edit);
        assert!(baseline.text_is(&st.text));
        assert!(!baseline.text_is(&text));
        assert!(baseline.text() == st.text);
    }
}
