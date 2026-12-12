//! Tests that the incremental word wrap (`wrap_cache.rs`) leaves the rows a
//! whole wrap of the text makes in the cases its edit journal
//! (`edit_journal.rs`) gets unusual input: a journal entry the text does not
//! bear out, edits of several spans (indent, outdent, undo of a grouped
//! step), an input-method composition put in and taken out, writes from
//! outside the area that the history has not recorded, and a parked layout
//! taken over after another area edited the buffer.

use std::sync::Arc;

use super::wrap::{wrap_text_indexed, WrappedLine};
use super::wrap_harness::TestWrap;
use super::*;

fn code_font() -> Arc<Font> {
    Arc::new(
        Font::from_slice(include_bytes!("../../../../demo/assets/CascadiaCode.ttf")).expect("font"),
    )
}

/// Rows as comparable tuples.
fn rows(lines: &[WrappedLine]) -> Vec<(usize, usize, String, bool)> {
    lines
        .iter()
        .map(|l| (l.start, l.end, l.text.clone(), l.hard_break))
        .collect()
}

/// A journal entry claiming a one-line edit of a long line the new text
/// does not bear out: the wrap indexes the text afresh, and must not hand
/// the edited line's old rows to whatever line now starts where it did.
#[test]
fn a_journal_entry_the_text_does_not_bear_out_rewraps_plainly() {
    let font = code_font();
    let (size, width) = (14.0, 300.0);
    let old = "ab ".repeat(7000);
    let mut wrap = TestWrap::default();
    wrap.update(&font, &old, size, width);
    let new = "é ".repeat(8000);
    wrap.update_by_spans(&font, &new, vec![(9999, 3, 3)], Some("ab "), (size, width));
    assert_eq!(
        rows(&wrap.rows()),
        rows(&wrap_text_indexed(&font, &new, size, width))
    );
}

fn big_area() -> TextArea {
    let text: String = (0..2000)
        .map(|i| format!("line {i} of the text\n"))
        .collect();
    let mut area = TextArea::new(code_font())
        .with_font_size(14.0)
        .with_text(text);
    area.layout(Size::new(400.0, 300.0));
    area
}

/// Write `piece` into the area's buffer at `at` from outside, as an app's
/// other view does, without telling the history.
fn write_outside(area: &mut TextArea, at: usize, piece: &str) {
    let edit = area.edit_state();
    let mut st = edit.borrow_mut();
    st.text.insert_str(at, piece);
    st.note_text_change();
}

/// Writes from outside the area that the history has not recorded, one
/// after another with a layout between, each re-wrap the lines they touched:
/// the journal leads from each to the next, not only from the history's
/// baseline.
#[test]
fn consecutive_unrecorded_outside_writes_rewrap_only_what_they_touched() {
    let mut area = big_area();
    for (k, at) in [100usize, 5000, 120, 9000].into_iter().enumerate() {
        let before = area.wrap_cache.paragraphs_wrapped;
        write_outside(&mut area, at, "xy");
        area.layout(Size::new(400.0, 300.0));
        let wrapped = area.wrap_cache.paragraphs_wrapped - before;
        assert!(
            wrapped <= 2,
            "write {k}: {wrapped} lines wrapped for a write inside one line"
        );
        let text = area.edit.borrow().text.clone();
        assert_eq!(
            rows(&area.cached_lines()),
            rows(&wrap_text_indexed(
                &area.font,
                &text,
                14.0,
                area.wrap_width(area.wrapped_width)
            )),
            "write {k}"
        );
    }
}

/// A keystroke inside a long wrapped line asks whether the line shapes by
/// windows (`wrap_resume.rs`); after the first, the answer is the line's
/// kept one and what the key put in, not a read of the whole line.
#[test]
fn a_keystroke_in_a_long_line_does_not_read_the_line_for_its_script() {
    use super::row_pens::window_checked_bytes;
    use crate::event::{Event, Key, Modifiers};
    use crate::widget::Widget;
    let line: String = (0..20_000).map(|i| format!("w{i} ")).collect();
    let mut area = TextArea::new(code_font())
        .with_font_size(14.0)
        .with_text(&line);
    let size = Size::new(400.0, 300.0);
    area.layout(size);
    area.on_event(&Event::FocusGained);
    let at = line.len() / 2;
    area.set_anchor_and_caret(at, at);
    for k in 0..4 {
        let before = window_checked_bytes();
        area.on_event(&Event::KeyDown {
            key: Key::Char('q'),
            modifiers: Modifiers::default(),
        });
        area.layout(size);
        let read = window_checked_bytes() - before;
        if k > 0 {
            assert!(read < 1024, "key {k}: {read} bytes read");
        }
    }
}

const SIZE: Size = Size::new(400.0, 300.0);

/// Assert `area`'s rows are a whole wrap of its text.
fn assert_rows_whole(area: &TextArea, what: &str) {
    let text = area.edit.borrow().text.clone();
    let width = area.wrap_width(area.wrapped_width);
    assert_eq!(
        rows(&area.cached_lines()),
        rows(&wrap_text_indexed(&area.font, &text, area.font_size, width)),
        "{what}"
    );
}

fn key(area: &mut TextArea, key: crate::event::Key, shift: bool, ctrl: bool) {
    use crate::event::{Event, Modifiers};
    use crate::widget::Widget;
    area.on_event(&Event::KeyDown {
        key,
        modifiers: Modifiers {
            shift,
            ctrl,
            ..Modifiers::default()
        },
    });
    area.layout(SIZE);
}

/// A text of short lines and long ones that wrap at [`SIZE`].
fn mixed_text() -> String {
    (0..40)
        .map(|i| {
            if i % 3 == 0 {
                format!("long line {i} {}\n", "that wraps past the edge ".repeat(4))
            } else {
                format!("line {i}\n")
            }
        })
        .collect()
}

/// Edits of many spans at once (an indent and an outdent of a selection of
/// lines, and undoing and redoing them and a grouped run of typing) leave
/// the rows a whole wrap makes.
#[test]
fn multi_span_edits_and_their_undo_wrap_as_a_whole_wrap() {
    use crate::event::{Event, Key};
    use crate::widget::Widget;
    let text = mixed_text();
    let mut area = TextArea::new(code_font())
        .with_font_size(14.0)
        .with_text(&text);
    area.layout(SIZE);
    area.on_event(&Event::FocusGained);
    let (a, b) = (
        text.find("line 2\n").unwrap_or(0),
        text.find("line 20\n").unwrap_or(0),
    );
    area.set_anchor_and_caret(a, b);
    key(&mut area, Key::Tab, false, false);
    assert_rows_whole(&area, "indent");
    key(&mut area, Key::Tab, false, false);
    assert_rows_whole(&area, "indent again");
    key(&mut area, Key::Tab, true, false);
    assert_rows_whole(&area, "outdent");
    let end = area.edit.borrow().text.len();
    area.set_anchor_and_caret(end / 2, end / 2);
    for c in "typed words ".chars() {
        key(&mut area, Key::Char(c), false, false);
    }
    assert_rows_whole(&area, "typing");
    for step in 0..4 {
        key(&mut area, Key::Char('z'), false, true);
        assert_rows_whole(&area, &format!("undo {step}"));
    }
    for step in 0..4 {
        key(&mut area, Key::Char('y'), false, true);
        assert_rows_whole(&area, &format!("redo {step}"));
    }
}

/// An input-method composition shown in the buffer, changed, cancelled and
/// committed, leaves the rows a whole wrap makes at every step.
#[test]
fn a_composition_put_in_and_taken_out_wraps_as_a_whole_wrap() {
    use crate::event::Event;
    use crate::widget::Widget;
    let text = mixed_text();
    let mut area = TextArea::new(code_font())
        .with_font_size(14.0)
        .with_text(&text);
    area.layout(SIZE);
    area.on_event(&Event::FocusGained);
    let at = text.find("line 4\n").unwrap_or(0) + 4;
    area.set_anchor_and_caret(at, at);
    let preedit = |area: &mut TextArea, text: &str| {
        area.on_event(&Event::ImePreedit {
            text: text.to_string(),
            cursor: Some((text.len(), text.len())),
        });
        area.layout(SIZE);
    };
    preedit(&mut area, "か");
    assert_rows_whole(&area, "preedit");
    preedit(&mut area, &"かな漢字 ".repeat(12));
    assert_rows_whole(&area, "longer preedit");
    preedit(&mut area, "");
    assert_rows_whole(&area, "cancelled");
    assert_eq!(area.edit.borrow().text, text, "nothing left behind");
    preedit(&mut area, "かな");
    area.on_event(&Event::TextInput {
        text: "仮名".to_string(),
    });
    area.layout(SIZE);
    assert_rows_whole(&area, "committed");
}

/// A layout parked by a dropped area and taken over by the next area on the
/// history follows the edits made in between: by another area on the same
/// history, and by a write from outside.
#[test]
fn a_parked_layout_taken_over_after_other_edits_wraps_as_a_whole_wrap() {
    use crate::event::{Event, Key};
    use crate::widget::Widget;
    let history = TextArea::new(code_font()).with_text(mixed_text()).history();
    let build = || {
        let mut area = TextArea::new(code_font())
            .with_font_size(14.0)
            .with_history(history.clone());
        area.layout(SIZE);
        area
    };
    let first = build();
    drop(first);
    // Another area edits (it takes the parked layout over and parks its own
    // when dropped).
    let mut other = build();
    other.on_event(&Event::FocusGained);
    other.set_anchor_and_caret(30, 30);
    for c in "edit\n".chars() {
        key(&mut other, Key::Char(c), false, false);
    }
    drop(other);
    let area = build();
    assert_rows_whole(&area, "after another area's edits");
    drop(area);
    // A write from outside while the layout is parked.
    {
        let edit = history.edit_state();
        let mut st = edit.borrow_mut();
        st.text.insert_str(100, "outside\n");
        st.note_text_change();
    }
    let area = build();
    assert_rows_whole(&area, "after a write from outside");
}

/// [`diff_parts`](super::text_edit::diff_parts) of a text in pieces is
/// [`diff`](super::text_edit::diff) of the text put together.
#[test]
fn a_diff_of_parts_is_the_diff_of_the_whole() {
    use super::text_edit::{diff, diff_parts};
    let texts = [
        "",
        "a",
        "héllo wörld",
        "abcabc",
        "日本語のテキスト",
        "ab\ncd\n",
    ];
    for old in texts {
        for new in texts {
            let want = diff(old, new).map(|e| (e.at, e.removed.len(), e.inserted.len()));
            for cut in 0..=old.len() {
                for cut2 in cut..=old.len() {
                    if !(old.is_char_boundary(cut) && old.is_char_boundary(cut2)) {
                        continue;
                    }
                    let parts = [&old[..cut], &old[cut..cut2], &old[cut2..]];
                    assert_eq!(
                        diff_parts(&parts, new),
                        want,
                        "{old:?} -> {new:?} at {cut},{cut2}"
                    );
                }
            }
        }
    }
}

/// [`a_diff_of_parts_is_the_diff_of_the_whole`] over random texts of
/// multibyte characters, cut into random parts at random char boundaries,
/// against random edits of them: the parts must give exactly `diff`'s
/// result, the prefix pulled back to a char boundary before the suffix is
/// measured.
#[test]
fn a_diff_of_random_parts_is_the_diff_of_the_whole() {
    use super::text_edit::{diff, diff_parts};
    let alphabet = ["日", "本", "a", "é", "\n", "語", "b"];
    for seed in 1..3000u64 {
        let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        let mut next = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };
        let old: String = (0..next(12))
            .map(|_| alphabet[next(alphabet.len())])
            .collect();
        let mut new = old.clone();
        for _ in 0..1 + next(3) / 2 {
            let bounds: Vec<usize> = (0..=new.len())
                .filter(|&i| new.is_char_boundary(i))
                .collect();
            let at = bounds[next(bounds.len())];
            let end =
                bounds[(bounds.partition_point(|&b| b <= at) + next(3)).min(bounds.len() - 1)];
            let insert: String = (0..next(4))
                .map(|_| alphabet[next(alphabet.len())])
                .collect();
            new.replace_range(at..end.max(at), &insert);
        }
        let bounds: Vec<usize> = (0..=old.len())
            .filter(|&i| old.is_char_boundary(i))
            .collect();
        let mut cuts: Vec<usize> = (0..next(5)).map(|_| bounds[next(bounds.len())]).collect();
        cuts.push(0);
        cuts.push(old.len());
        cuts.sort_unstable();
        let parts: Vec<&str> = cuts.windows(2).map(|w| &old[w[0]..w[1]]).collect();
        let want = diff(&old, &new).map(|e| (e.at, e.removed.len(), e.inserted.len()));
        assert_eq!(
            diff_parts(&parts, &new),
            want,
            "seed {seed}: {old:?} as {parts:?} -> {new:?}"
        );
    }
}
