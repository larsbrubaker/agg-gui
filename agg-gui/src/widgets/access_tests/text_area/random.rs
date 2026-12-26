//! Random edits of a [`TextArea`], by keys, clients and its owner: whatever
//! they do, the lines told are those of an area made afresh for the text.

use super::*;

/// The next of a fixed run of numbers, below `below`.
fn random(seed: &mut u64, below: usize) -> usize {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    (*seed % below.max(1) as u64) as usize
}

fn random_place(seed: &mut u64, text: &str) -> usize {
    let mut at = random(seed, text.len() + 1);
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

const PIECES: [&str; 16] = [
    "a",
    " ",
    "  ",
    "\n",
    "\t",
    ".",
    "--",
    "word ",
    "é",
    "🙂",
    "e\u{301}",
    "\n\n",
    "  x",
    "ffi",
    "אב",
    "a longer piece of text that wraps, most of the time, around the edge\n",
];

/// The lines told are those of an area made for the text as it is now.
pub(super) fn assert_as_new(page: &Page, wrap: bool, what: &str) {
    let new = TextArea::new(sans())
        .with_text(page.text())
        .with_word_wrap(wrap);
    assert_like(page, &Page::new(new), what);
}

/// The lines told are those of `new`, scrolled or not.
pub(super) fn assert_like(page: &Page, new: &Page, what: &str) {
    let text = page.text();
    let (lines, new) = (page.lines(), new.lines());
    let texts = |lines: &[Line]| lines.iter().map(|l| l.text.clone()).collect::<Vec<_>>();
    assert_eq!(texts(&lines).concat(), text, "{what}");
    assert_eq!(texts(&lines), texts(&new), "{what}");
    let (dx, dy) = (
        lines[0].bounds.x - new[0].bounds.x,
        lines[0].bounds.y - new[0].bounds.y,
    );
    for (told, new) in lines.iter().zip(&new) {
        assert_eq!(told.words, new.words, "{what}: {told:?}");
        let near = |a: f64, b: f64| (a - b).abs() < 0.01;
        assert!(near(told.bounds.y - new.bounds.y, dy), "{what}: {told:?}");
        for (a, b) in told.xs.iter().zip(&new.xs) {
            assert!(near(a - b, dx), "{what}: {told:?} {new:?}");
        }
    }
}

#[test]
fn random_edits_leave_the_lines_as_made_anew() {
    for (mut seed, wrap) in [(0x5EED, true), (0xBEE5, true), (0xCAFE, false)] {
        // Without a wrap, among them lines long enough to be measured by parts.
        let long = PIECES
            .concat()
            .replace('\n', " ")
            .repeat(if wrap { 4 } else { 40 });
        let text = format!("{long}\n{}", PIECES.concat().repeat(4));
        let area = TextArea::new(sans()).with_text(text).with_word_wrap(wrap);
        let mut page = Page::focused(area);
        for step in 0..400 {
            let text = page.text();
            let piece = PIECES[random(&mut seed, PIECES.len())];
            let (from, to) = (
                random_place(&mut seed, &text),
                random_place(&mut seed, &text),
            );
            let near = (from + random(&mut seed, 12)).min(text.len());
            let near = (from..=near).rev().find(|&at| text.is_char_boundary(at));
            let what = random(&mut seed, 12);
            match what {
                0..=4 => {
                    page.select(near.unwrap_or(from), from);
                    piece.chars().for_each(|c| {
                        let k = if c == '\n' { Key::Enter } else { Key::Char(c) };
                        page.screen.app.on_key_down(k, Modifiers::default());
                    });
                }
                5 => {
                    page.select(from, from);
                    page.key(Key::Backspace);
                }
                6 if text.len() > 9_000 => {
                    page.select(from, to);
                    page.key(Key::Delete);
                }
                6 => assert!(page.set(&format!("{text}{piece}{text}"))),
                7 => page.area().undo(),
                8 => page.area().redo(),
                9 => {
                    // The owner writes, between two layouts.
                    let mut state = page.state.borrow_mut();
                    state.text.insert_str(from, piece);
                    state.cursor = from + piece.len();
                    state.anchor = from;
                    state.note_text_change();
                }
                10 => {
                    page.screen.app.on_ime_preedit(piece, Some((0, 0)));
                    page.screen.frame();
                    page.screen.app.on_ime_preedit("", None);
                }
                _ => page
                    .screen
                    .app
                    .on_mouse_wheel(200.0, 300.0, 3.0 - (from % 7) as f64),
            }
            let Screen { app, tree } = &mut page.screen;
            tree.update(app, "Test");
            page.screen.frame();
            assert_as_new(&page, wrap, &format!("step {step}, {what}"));
        }
    }
}

#[test]
fn random_moves_and_edits_of_a_long_text_tell_whole_lines_of_it() {
    let mut seed = 0xF00D;
    let line = "Of a long text a client is told a part, whole lines around the caret.\n";
    let mut page = Page::focused(TextArea::new(sans()).with_text(line.repeat(5_000)));
    for step in 0..150 {
        let text = page.text();
        let at = random_place(&mut seed, &text);
        let piece = PIECES[random(&mut seed, PIECES.len())];
        match random(&mut seed, 6) {
            0 => {
                let (mut state, end) = (page.state.borrow_mut(), text.len());
                (state.cursor, state.anchor) = (at, random(&mut seed, end + 1));
            }
            1 => {
                let mut state = page.state.borrow_mut();
                state.text.insert_str(at, piece);
                state.note_text_change();
            }
            2 => page
                .screen
                .app
                .on_mouse_wheel(200.0, 300.0, 200.0 - (at % 400) as f64),
            3 => page.key(Key::PageDown),
            4 => page.area().undo(),
            _ => page.type_text(piece.trim_end()),
        }
        page.screen.frame();
        let (from, told, text) = (page.told_from(), page.told(), page.text());
        assert!(
            told.len() <= ACCESS_TEXT_LIMIT && told.len() > 20_000,
            "{step}"
        );
        assert!(text[from..].starts_with(&told), "step {step}");
        assert!(from == 0 || text[..from].ends_with('\n'), "step {step}");
        assert!(told.ends_with('\n') || from + told.len() == text.len());
        let caret = page.state.borrow().cursor;
        assert!((from..=from + told.len()).contains(&caret), "step {step}");
        let mut caret = caret;
        while !text.is_char_boundary(caret) {
            caret -= 1;
        }
        assert_eq!(page.selection().1, caret - from, "step {step}");
    }
}
