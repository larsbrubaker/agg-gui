//! Texts longer than [`ACCESS_TEXT_LIMIT`]: a part of them is told, around the
//! caret and the view, and what each update costs.

use super::*;
use std::time::{Duration, Instant};

const LINE: &str = "Of a long text a client is told a part, whole lines around the caret.\n";

/// Lines that say their number, `count` of them.
fn numbered(count: usize) -> String {
    (0..count)
        .map(|n| format!("line {n:07} of the text\n"))
        .collect()
}

fn long() -> TextArea {
    area(&numbered(20_000))
}

fn first_told(page: &Page) -> String {
    page.told().lines().next().expect("a line").to_owned()
}

#[test]
fn a_text_as_long_as_the_limit_is_whole_and_a_longer_one_is_not() {
    let text = LINE.repeat(ACCESS_TEXT_LIMIT / LINE.len() + 1);
    let mut page = Page::focused(area(&text[..ACCESS_TEXT_LIMIT]));
    let is_partial = |page: &Page| page.node().text.expect("a text").partial;
    assert!(!is_partial(&page));
    assert_eq!(page.told().len(), ACCESS_TEXT_LIMIT);
    let first = page.runs()[0].id;
    page.type_text("x");
    assert!(is_partial(&page));
    assert!(page.told().starts_with('x') && page.told().len() < ACCESS_TEXT_LIMIT);
    assert_eq!(page.runs()[0].id, first, "the runs told stay the same ones");
    let node = page.node().node;
    assert!(!node.actions.contains(&AccessActionKind::SetText));
    assert!(!page.set("short"), "a client was not told of all of it");
    page.key(Key::Backspace);
    assert!(!is_partial(&page));
    assert_eq!(page.runs()[0].id, first);
}

#[test]
fn a_caret_going_line_by_line_leaves_the_part_as_it_is() {
    let mut page = Page::focused(long());
    let middle = numbered(10_000).len();
    page.put_caret(middle);
    page.screen.painted_frame();
    let first = first_told(&page);
    for _ in 0..80 {
        page.screen
            .app
            .on_key_down(Key::ArrowDown, Modifiers::default());
        page.screen.app.layout(VIEW);
        page.screen.tree.update(&page.screen.app, "Test");
        assert_eq!(first_told(&page), first);
        let (line, _) = page.caret();
        let state = page.state.borrow();
        let own = state.text[..state.cursor].matches('\n').count();
        drop(state);
        assert!(page.texts()[line].starts_with(&format!("line {own:07}")));
    }
    // Typing keeps it too.
    page.type_text("a letter");
    assert_eq!(first_told(&page), first);
}

#[test]
fn the_part_goes_on_with_the_caret_and_keeps_the_runs_both_have() {
    let mut page = Page::focused(long());
    assert!(page.told().starts_with("line 0000000"));
    let mut moves = 0;
    let mut ids: std::collections::HashMap<String, AccessNodeId> = Default::default();
    let mut first = first_told(&page);
    for _ in 0..120 {
        page.screen
            .app
            .on_key_down(Key::PageDown, Modifiers::default());
        page.screen.app.layout(VIEW);
        page.screen.tree.update(&page.screen.app, "Test");
        let drawn = page.screen.app.ime_cursor_area().expect("a caret");
        let told = page.lines()[page.caret().0].bounds;
        assert!((told.y - drawn.y).abs() < 0.01, "{told:?}, {drawn:?}");
        if first_told(&page) != first {
            moves += 1;
            first = first_told(&page);
            let now = page.runs();
            let kept = now
                .iter()
                .filter(|run| ids.get(&run.text.value) == Some(&run.id));
            assert!(kept.count() > 200);
        }
        ids = page
            .runs()
            .iter()
            .map(|r| (r.text.value.clone(), r.id))
            .collect();
    }
    assert!((1..8).contains(&moves), "{moves} moves");
}

#[test]
fn the_view_counts_without_the_focus_and_the_caret_with_it() {
    let mut page = Page::new(long());
    page.put_caret(0);
    page.screen.frame();
    page.area().set_scroll_offset(150_000.0);
    page.screen.frame();
    let told = page.told();
    let in_view: Vec<Line> = page
        .lines()
        .into_iter()
        .filter(|line| line.bounds.y > 10.0 && line.bounds.y < VIEW.height - 30.0)
        .collect();
    assert!(in_view.len() > 25, "what is in view is told where it is");
    let row = (150_000.0 / page.lines()[0].bounds.height) as usize + 1;
    assert!(told.contains(&format!("line {row:07}")));
    // The caret is outside, and told at the nearer end.
    assert_eq!(page.selection(), (0, 0));
    let id = page.id();
    assert!(page.screen.act(id, AccessAction::Focus));
    assert!(page.told().starts_with("line 0000000"), "around the caret");
    assert!(page.lines()[0].bounds.y < -140_000.0);
}

#[test]
fn a_selection_reaching_out_of_the_part_ends_at_its_edge() {
    let mut page = Page::focused(long());
    let len = page.text().len();
    let middle = numbered(10_000).len();
    page.state.borrow_mut().anchor = 0;
    page.state.borrow_mut().cursor = middle;
    page.screen.frame();
    let (from, told) = (page.told_from(), page.told().len());
    assert!(from > 0 && from + told < len);
    assert_eq!(page.selection(), (0, middle - from));
    page.state.borrow_mut().anchor = len;
    page.screen.frame();
    assert_eq!(page.selection(), (told, middle - from));
}

#[test]
fn a_single_huge_line_is_told_in_pieces() {
    let words = "ñandú wörter ".repeat(30_000);
    for wrap in [true, false] {
        let area = TextArea::new(sans())
            .with_text(words.as_str())
            .with_word_wrap(wrap);
        let mut page = Page::focused(area);
        let word = words[..words.len() / 2].rfind('w').expect("a word");
        for at in [0, word, words.len()] {
            page.put_caret(at);
            page.screen.painted_frame();
            let (from, told) = (page.told_from(), page.told());
            assert!(told.len() <= ACCESS_TEXT_LIMIT && told.len() > 50_000);
            assert_eq!(words.get(from..from + told.len()), Some(told.as_str()));
            assert_eq!(page.lines().len() == 1, !wrap);
            let (line, character) = page.caret();
            let lines = page.lines();
            let drawn = page.screen.app.ime_cursor_area().expect("a caret");
            assert!(
                (lines[line].xs[character] - drawn.x).abs() < 0.1,
                "{wrap} {at}"
            );
            assert!((lines[line].bounds.y - drawn.y).abs() < 0.1);
            // Into the last word, where it is told as it stands in the line.
            page.type_text("x");
            page.key(Key::Backspace);
            assert_eq!((page.told_from(), page.told()), (from, told));
        }
    }
}

/// Of a long line only what is about an edit is measured again, and all of it
/// is where measuring the line anew puts it.
#[test]
fn typing_into_a_long_line_leaves_it_as_made_anew() {
    let text = format!("short\n{}\nend", "Wörter fi AVA, ".repeat(1_500));
    let mut page = Page::focused(TextArea::new(sans()).with_text(text).with_word_wrap(false));
    let at = |page: &Page, near: usize| page.text()[..near].rfind('A').expect("one");
    for (near, k) in [
        (12_000, Key::Char('W')),
        (12_000, Key::Char('i')),
        (20_000, Key::Backspace),
        (300, Key::Char('é')),
        (60, Key::Backspace),
        (23_000, Key::Char('V')),
        (4, Key::Char('A')),
        (8_000, Key::Enter),
        (8_100, Key::Backspace),
    ] {
        let place = if near > 40 { at(&page, near) } else { near };
        assert!(page.select(place, place));
        page.key(k.clone());
        random::assert_as_new(&page, false, &format!("{near} {k:?}"));
    }
}

/// Of a line told from its middle on, a text loaded anew is compared from there
/// only, and what differs before that moves everything after it.
#[test]
fn a_long_line_loaded_with_a_change_before_the_part_is_measured_anew() {
    let text = "ill fill ".repeat(ACCESS_TEXT_LIMIT / 3);
    let area = TextArea::new(sans())
        .with_text(text.as_str())
        .with_word_wrap(false);
    let mut page = Page::focused(area);
    page.put_caret(text.len() / 2);
    page.screen.painted_frame();
    let (from, told) = (page.told_from(), page.told());
    assert!(from > 1_000);
    let is_drawn_there = |page: &Page| {
        let (line, character) = page.caret();
        let drawn = page.screen.app.ime_cursor_area().expect("a caret").x;
        let told = page.lines()[line].xs[character];
        eprintln!(
            "told {told} drawn {drawn} first {} caret {character}",
            page.lines()[line].xs[0]
        );
        assert!((told - drawn).abs() < 0.1, "told {told}, drawn {drawn}");
    };
    is_drawn_there(&page);
    let wider = format!("{}{}{}", &text[..100], "W".repeat(100), &text[200..]);
    page.area()
        .set_text_as_undo_baseline(&wider, text.len() / 2);
    page.screen.painted_frame();
    assert_eq!((page.told_from(), page.told()), (from, told));
    is_drawn_there(&page);
}

/// What an update of the tree costs with a client, beside the layout and paint
/// that are due without one. Run in release:
/// `cargo test --release -p agg-gui --lib cost_of_a_text_area -- --ignored --nocapture`.
#[test]
#[ignore = "prints timings"]
fn cost_of_a_text_area() {
    let words = "The quick brown fox jumps over the lazy dog, then it rests a while in the sun ";
    let line = format!("{}\n", words.trim_end());
    let paragraph = format!("{}\n", words.repeat(6).trim_end());
    let texts = [
        ("10 KB", line.repeat(10_000 / line.len())),
        ("100 KB", line.repeat(ACCESS_TEXT_LIMIT / line.len())),
        (
            "100 KB, paragraphs",
            paragraph.repeat(ACCESS_TEXT_LIMIT / paragraph.len()),
        ),
        ("100 MB", line.repeat(100_000_000 / line.len())),
        (
            "100 MB, paragraphs",
            paragraph.repeat(100_000_000 / paragraph.len()),
        ),
        ("one line of 5 MB", words.repeat(5_000_000 / words.len())),
    ];
    for (name, text) in texts {
        for (kind, font, wrap) in [
            ("mono", font(), true),
            ("sans", sans(), true),
            ("sans, unwrapped", sans(), false),
        ] {
            println!("{name}, {kind}");
            let area = TextArea::new(font)
                .with_text(text.as_str())
                .with_word_wrap(wrap);
            let state = area.edit_state();
            let mut app = App::new(Box::new(area));
            app.on_key_down(Key::Tab, Modifiers::default());
            let middle = text.len() / 2;
            let middle = text[..middle].rfind(' ').expect("a space");
            state.borrow_mut().cursor = middle;
            state.borrow_mut().anchor = middle;
            let mut pixels = crate::Framebuffer::new(400, 600);
            let mut size = VIEW;
            let mut draw = |app: &mut App, size: Size| {
                let start = Instant::now();
                app.layout(size);
                app.paint(&mut crate::GfxCtx::new(&mut pixels));
                start.elapsed()
            };
            draw(&mut app, size);
            app.on_key_down(Key::ArrowLeft, Modifiers::default());
            draw(&mut app, size);
            let mut tree = AccessTree::new();
            for what in [
                "first",
                "at rest",
                "a letter",
                "a caret move",
                "a scroll",
                "a resize",
            ] {
                let (mut frames, mut updates): (Vec<Duration>, Vec<Duration>) = Default::default();
                for _ in 0..if what == "first" { 1 } else { 9 } {
                    let start = Instant::now();
                    match what {
                        "a letter" => app.on_key_down(Key::Char('x'), Modifiers::default()),
                        "a caret move" => app.on_key_down(Key::ArrowDown, Modifiers::default()),
                        "a scroll" => app.on_mouse_wheel(200.0, 300.0, -1.0),
                        "a resize" => size.width -= 3.0,
                        _ => {}
                    }
                    let event = start.elapsed();
                    frames.push(event + draw(&mut app, size));
                    let start = Instant::now();
                    tree.update(&app, "Test");
                    updates.push(start.elapsed());
                }
                frames.sort();
                updates.sort();
                let middle = frames.len() / 2;
                println!(
                    "  {what:12} frame without {:>9.1?}, update {:>9.1?} (most {:>9.1?})",
                    frames[middle],
                    updates[middle],
                    updates[updates.len() - 1]
                );
            }
        }
    }
}
