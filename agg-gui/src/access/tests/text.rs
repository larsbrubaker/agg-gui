//! Texts: the runs told of them, and what an edit sends.

use super::page::{lines_of, Reader};
use super::*;
use crate::access::runs::check;

fn area(text: &str, columns: usize) -> Reader {
    Reader::new(AccessRole::MultilineTextInput, text, columns)
}

#[test]
fn a_text_is_told_line_by_line() {
    for (text, columns, lines) in [
        ("", 9, &[""][..]),
        ("one", 9, &["one"]),
        ("one\n", 9, &["one\n", ""]),
        ("\n\n", 9, &["\n", "\n", ""]),
        ("one two three", 4, &["one ", "two ", "thre", "e"]),
        ("a\r\nb", 9, &["a\r\n", "b"]),
    ] {
        let reader = area(text, columns);
        assert_eq!(reader.values(), lines, "{text:?}");
        assert_eq!(reader.tree.text(reader.node().id).as_deref(), Some(text));
        for run in reader.runs() {
            assert_eq!((run.previous_on_line, run.next_on_line), (None, None));
        }
    }
}

#[test]
fn every_character_has_its_length_and_place() {
    let reader = area("aé漢😀e\u{301}\n", 99);
    let run = &reader.runs()[0];
    assert_eq!(run.text.character_lengths, [1, 2, 3, 4, 1, 2, 1]);
    let xs: Vec<f32> = (0..7).map(|at| at as f32 * 10.0).collect();
    assert_eq!(run.text.character_positions, xs);
    assert_eq!(run.text.character_widths, [10.0; 7]);
    // The last run is empty, and has the caret.
    assert_eq!(reader.caret(), (1, 0));
    let empty = &reader.runs()[1].text;
    assert!(empty.character_lengths.is_empty() && empty.character_positions.is_empty());
}

#[test]
fn a_long_line_is_runs_that_know_each_other() {
    let text = format!("{} {}", "é".repeat(400), "x".repeat(199));
    let reader = area(&text, 1000);
    let runs = reader.runs();
    let counts: Vec<_> = runs
        .iter()
        .map(|r| r.text.character_lengths.len())
        .collect();
    assert_eq!(counts, [255, 255, 90]);
    assert_eq!(reader.values().concat(), text);
    let ids: Vec<_> = runs.iter().map(|run| Some(run.id)).collect();
    let links: Vec<_> = runs
        .iter()
        .map(|run| (run.previous_on_line, run.next_on_line))
        .collect();
    assert_eq!(links, [(None, ids[1]), (ids[0], ids[2]), (ids[1], None)]);
    // One after the other on the window, each counting from its own left edge.
    assert_eq!(runs[1].bounds.x, runs[0].bounds.x + 2550.0);
    assert_eq!(runs[1].bounds.width, 2550.0);
    assert_eq!(runs[2].bounds.width, 900.0);
    assert_eq!(runs[1].text.character_positions[..2], [0.0, 10.0]);
    assert_eq!(runs[0].text.word_starts, [0]);
    assert_eq!(runs[1].text.word_starts, [146], "at 401");
    assert!(runs[2].text.word_starts.is_empty(), "inside the word");
}

#[test]
fn runs_are_placed_as_the_node_is() {
    let mut reader = area("one\ntwo", 9);
    let node = reader.node().bounds;
    let at = |reader: &Reader, run: usize| reader.runs()[run].bounds;
    // The page is 100 high from the window's bottom, as the window is.
    assert_eq!(node, Rect::new(10.0, 0.0, 100.0, 100.0));
    assert_eq!(at(&reader, 0), Rect::new(15.0, 0.0, 40.0, 20.0));
    assert_eq!(at(&reader, 1), Rect::new(15.0, 20.0, 30.0, 20.0));

    reader.state.borrow_mut().scrolled = 12.0;
    let update = reader.update();
    assert!(update.nodes.is_empty(), "only the runs moved");
    assert_eq!(update.runs.len(), 2);
    assert_eq!(at(&reader, 1), Rect::new(15.0, 8.0, 30.0, 20.0));
    assert!(reader.update().is_empty());

    let widget = &mut root_children(&mut reader.app)[0];
    widget.set_bounds(Rect::new(20.0, 0.0, 100.0, 100.0));
    assert_eq!(reader.update().runs.len(), 2);
    assert_eq!(at(&reader, 1).x, 25.0);
}

#[test]
fn the_caret_is_on_the_character_after_it() {
    let mut reader = area("ab\ncdef", 2);
    assert_eq!(reader.values(), ["ab", "\n", "cd", "ef"]);
    for (offset, place) in [
        (0, (0, 0)),
        (1, (0, 1)),
        (2, (1, 0)),
        (3, (2, 0)),
        (5, (3, 0)),
        (6, (3, 1)),
        (7, (3, 2)),
    ] {
        reader.state.borrow_mut().caret = offset;
        reader.update();
        assert_eq!(reader.caret(), place, "at {offset}");
    }
    let (anchor, caret) = reader.told().selection.expect("a selection");
    assert_eq!(anchor, caret);
    reader.state.borrow_mut().anchor = 1;
    let update = reader.update();
    assert_eq!((update.nodes.len(), update.runs.len()), (1, 0));
    let anchor = reader.told().selection.expect("a selection").0;
    assert_eq!((anchor.run, anchor.character), (reader.told().runs[0], 1));
}

#[test]
fn a_part_of_a_text_holds_the_nearer_end_of_a_selection_outside() {
    let mut reader = area("one\ntwo\nthree", 9);
    {
        let mut state = reader.state.borrow_mut();
        (state.part, state.anchor, state.caret) = (Some(1..3), 0, 5);
    }
    reader.update();
    assert_eq!(reader.values(), ["two\n", "three"]);
    let told = reader.told();
    assert!(told.partial);
    let place = |run: usize, character| AccessTextPosition {
        run: told.runs[run],
        character,
    };
    assert_eq!(told.selection, Some((place(0, 0), place(0, 1))));
}

#[test]
fn words_start_where_the_word_keys_stop() {
    use crate::widgets::text_field_core::next_word_boundary;
    let text = "  don't  stop, héllo_wörld -- a\n\n  b😀c // ++x\n";
    let starts = access_word_starts(text, 0..text.len());
    let mut stops = vec![0];
    while *stops.last().unwrap() < text.len() {
        stops.push(next_word_boundary(text, *stops.last().unwrap()));
    }
    stops.pop();
    assert_eq!(starts, stops);
    // Any part agrees with the whole.
    let bounds: Vec<_> = (0..=text.len())
        .filter(|&at| text.is_char_boundary(at))
        .collect();
    for (i, &from) in bounds.iter().enumerate() {
        for &to in &bounds[i..] {
            let part = access_word_starts(text, from..to);
            let whole = starts.iter().copied().filter(|at| (from..to).contains(at));
            assert_eq!(part, whole.collect::<Vec<_>>(), "{from}..{to}");
        }
    }
    assert!(access_word_starts("é", 1..2).is_empty());
    assert!(access_word_starts("a", 0..9).is_empty());

    // A word broken by a wrap starts once.
    let reader = area("ab cdef", 5);
    let words: Vec<_> = reader
        .runs()
        .iter()
        .map(|r| r.text.word_starts.clone())
        .collect();
    assert_eq!(words, [vec![0, 3], vec![]]);
}

/// The ids of the page's runs.
fn ids(reader: &Reader) -> Vec<AccessNodeId> {
    reader.told().runs.to_vec()
}

#[test]
fn typing_sends_the_field_and_the_run() {
    let text: String = (0..100).map(|n| format!("line {n}\n")).collect();
    let mut reader = area(&text, 80);
    let before = ids(&reader);
    let at = text.find("50").expect("there");
    reader.state.borrow_mut().type_at(at, "x");
    let update = reader.update();
    assert_eq!(update.nodes.len(), 1, "the caret moved");
    let [run] = &update.runs[..] else {
        panic!("{} runs", update.runs.len());
    };
    assert_eq!(
        (run.id, run.text.value.as_str()),
        (before[50], "line x50\n")
    );
    assert_eq!(ids(&reader), before);
    assert!(reader.update().is_empty());
}

#[test]
fn runs_keep_their_ids_over_lines_added_and_removed() {
    let mut reader = area("a\nb\nc\nd", 9);
    let old = ids(&reader);
    // Return in the middle of "b\n" after typing.
    reader.state.borrow_mut().set("a\nb1\nb2\nc\nd");
    let update = reader.update();
    let new = ids(&reader);
    assert_eq!([new[0], new[1], new[3], new[4]], old[..]);
    assert!(!old.contains(&new[2]));
    // "a" stayed where it was.
    assert_eq!(update.runs.len(), 4);
    assert_eq!(update.nodes.len(), 1);

    reader.state.borrow_mut().set("a\nd");
    reader.update();
    assert_eq!(ids(&reader), [old[0], old[3]]);
    // A line that comes back is a new one.
    reader.state.borrow_mut().set("a\nb\nd");
    reader.update();
    let again = ids(&reader);
    assert_eq!([again[0], again[2]], [old[0], old[3]]);
    assert!(!old.contains(&again[1]) && !new.contains(&again[1]));
    assert_eq!(reader.values(), ["a\n", "b\n", "d"]);
}

/// Scrolling a long text tells of another part of it.
#[test]
fn runs_keep_their_ids_when_another_part_is_told() {
    let mut reader = area("a\n\n\nb\n\nc", 9);
    let part = |reader: &mut Reader, lines| {
        reader.state.borrow_mut().part = Some(lines);
        let sent = reader.update().runs.len();
        (ids(reader), sent)
    };
    let (high, _) = part(&mut reader, 0..4);
    let (low, sent) = part(&mut reader, 2..6);
    assert_eq!(low[..2], high[2..]);
    assert_eq!(sent, 2);
    let (again, sent) = part(&mut reader, 0..4);
    assert_eq!(again[2..], low[..2]);
    assert_eq!(sent, 2);
}

#[test]
fn a_text_at_rest_sends_nothing_though_its_lines_are_made_again() {
    let mut reader = area("one two\nthree", 4);
    let text = reader.state.borrow().text.clone();
    reader.state.borrow_mut().set(&text);
    assert!(reader.update().is_empty());
}

#[test]
fn a_moved_line_shares_its_contents() {
    let lines = lines_of("ab\n", 9, &[]);
    let moved = lines[0].moved_to(7, Rect::new(1.0, 2.0, 3.0, 4.0));
    assert_eq!((moved.range(), moved.text()), (7..10, "ab\n"));
    assert_eq!(moved.bounds(), Rect::new(1.0, 2.0, 3.0, 4.0));
    assert!(Rc::ptr_eq(&moved.contents, &lines[0].contents));
}

#[test]
fn a_text_that_breaks_the_rules_is_refused() {
    let line = |text: &str, range: std::ops::Range<usize>| {
        let count = text.get(range.clone()).unwrap_or_default().chars().count();
        let xs = (0..=count).map(|x| x as f64).collect();
        AccessTextLine::new(text, range, Rect::default(), xs, &[])
    };
    let ok = |lines: &[AccessTextLine]| check(lines, false, false).is_ok();
    assert!(ok(&[line("", 0..0)]));
    assert!(ok(&[line("ab", 0..1), line("ab", 1..2)]));
    assert!(ok(&[line("a\n", 0..2), line("a\n", 2..2)]));

    assert!(!ok(&[]), "no line");
    assert!(!ok(&[line("ab", 1..2)]), "starts late");
    assert!(
        check(&[line("ab", 1..2)], true, false).is_ok(),
        "a part may"
    );
    assert!(!ok(&[line("abc", 0..1), line("abc", 2..3)]), "a gap");
    assert!(!ok(&[line("abc", 0..2), line("abc", 1..3)]), "an overlap");
    assert!(!ok(&[line("a\n", 0..2)]), "no last line");
    assert!(!ok(&[line("a", 0..1), line("a", 1..1)]), "one too many");
    assert!(!ok(&[line("a", 0..0), line("a", 0..1)]), "an empty line");
    assert!(!ok(&[line("a\nb", 0..3)]), "a line break inside");
    assert!(!ok(&[line("é", 0..1)]) && !ok(&[line("a", 0..9)]));
    #[allow(clippy::reversed_empty_ranges)]
    let backwards = line("abc", 2..1);
    assert!(!ok(&[backwards]));
    let with = |bounds, xs| AccessTextLine::new("a", 0..1, bounds, xs, &[]);
    assert!(!ok(&[with(Rect::default(), vec![0.0])]));
    assert!(!ok(&[with(Rect::default(), vec![0.0, f64::NAN])]));
    assert!(!ok(&[with(
        Rect::new(f64::NAN, 0.0, 1.0, 1.0),
        vec![0.0, 1.0]
    )]));
    let told = check(&[line("hunter2", 0..7)], false, true).expect_err("not masked");
    assert!(!told.contains("hunter2"));
}

#[test]
fn a_node_with_a_text_has_no_value_and_an_empty_one_a_placeholder() {
    let lines = lines_of("", 9, &[]);
    let node = AccessNode::new(AccessRole::TextInput)
        .with_name("page")
        .with_value("other")
        .with_placeholder(" Search ")
        .with_text(AccessText::new(lines));
    let update = full(&app_of(vec![probe(Some(node))]));
    let told = named(&update, "page");
    assert_eq!(told.node.value, None);
    assert_eq!(told.node.text, None, "it is told in runs");
    assert_eq!(told.node.placeholder.as_deref(), Some("Search"));
    assert_eq!(told.text.as_ref().map(|t| t.selection), Some(None));
}
