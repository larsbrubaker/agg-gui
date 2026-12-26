//! Texts as AccessKit's adapters read them: they panic on runs that do not add
//! up, so reading a text by every unit is the check of what is sent.

use std::time::Instant;

use accesskit::{Action, ActionData, TextPosition, TextSelection};
use accesskit_consumer::{NodeRef, Tree};
use agg_gui::access::{access_word_starts, AccessRole, AccessTree};

use super::super::mapping::tree_update;
use super::page::{page, Client};
use super::publisher::NoChanges;

const TEXTS: [&str; 8] = [
    "",
    "one",
    "one\n",
    "\n\n",
    "one two three four\nfive",
    "é 漢字 😀😀 e\u{301}x\n\n end",
    "a, b -- 'c'\tdef\n  indented\r\nlast",
    "• •",
];

fn area(text: &str, columns: usize) -> Client {
    Client::new(AccessRole::MultilineTextInput, text, columns)
}

/// The places a step takes from the start to the end of the text, in
/// characters, by `step`.
fn stops<'a>(
    node: &'a NodeRef<'a>,
    step: impl Fn(&accesskit_consumer::TextPosition<'a>) -> accesskit_consumer::TextPosition<'a>,
) -> Vec<usize> {
    let mut at = node.document_start();
    let mut stops = vec![at.to_global_usv_index()];
    while !at.is_document_end() {
        at = step(&at);
        let next = at.to_global_usv_index();
        assert!(next > *stops.last().expect("one"), "it goes on");
        stops.push(next);
    }
    stops
}

fn characters_before(text: &str, byte: usize) -> usize {
    text[..byte].chars().count()
}

/// Read all of the text by character, word and line, and its caret.
#[track_caller]
fn assert_reads(client: &Client) {
    let state = client.state.borrow();
    let text = state.text.as_str();
    assert_eq!(client.read(), text);
    let node = client.node();
    assert!(node.supports_text_ranges());
    let count = text.chars().count();
    let last = node.document_end();
    assert_eq!(last.to_global_usv_index(), count);
    assert_eq!(last.to_global_utf16_index(), text.encode_utf16().count());

    if count > 0 {
        let by_character = stops(&node, |at| at.forward_to_character_start());
        assert_eq!(by_character, (0..=count).collect::<Vec<_>>());
        // The start of every paragraph counts as a word's too.
        let mut words: Vec<_> = access_word_starts(text, 0..text.len())
            .into_iter()
            .chain(text.match_indices('\n').map(|(at, _)| at + 1))
            .chain([0, text.len()])
            .map(|at| characters_before(text, at))
            .collect();
        words.sort_unstable();
        words.dedup();
        assert_eq!(stops(&node, |at| at.forward_to_word_start()), words);
    }

    let (anchor, caret) = (state.anchor, state.caret);
    let at = |byte| characters_before(text, byte);
    let told = node.text_selection_focus().expect("a caret");
    assert_eq!(told.to_global_usv_index(), at(caret));
    let told = node.text_selection_anchor().expect("an anchor");
    assert_eq!(told.to_global_usv_index(), at(anchor));
    let selected = node.text_selection().expect("a selection").text();
    assert_eq!(selected, text[anchor.min(caret)..anchor.max(caret)]);
}

#[test]
fn a_text_reads_back_by_every_unit() {
    for text in TEXTS {
        for columns in [1, 4, 99] {
            for role in [AccessRole::MultilineTextInput, AccessRole::TextInput] {
                let client = Client::new(role, text, columns);
                assert_reads(&client);
                // A field of one line has its text as its value; an area none.
                let one_line = role == AccessRole::TextInput;
                assert_eq!(client.node().value(), one_line.then(|| text.to_owned()));
                let placeholder = text.is_empty().then_some("Write here");
                assert_eq!(client.node().placeholder(), placeholder);
            }
        }
    }
}

#[test]
fn a_text_reads_line_by_line() {
    let long = "word ".repeat(120);
    let client = area(&format!("ab cd\nef\n{long}"), 600);
    let node = client.node();
    assert_eq!(long.len(), 600);
    let line = |index| node.line_range_from_index(index).map(|range| range.text());
    assert_eq!(line(0).as_deref(), Some("ab cd\n"));
    assert_eq!(line(1).as_deref(), Some("ef\n"));
    assert_eq!(line(2).as_deref(), Some(long.as_str()), "of three runs");
    assert_eq!(
        node.text_selection_focus()
            .expect("a caret")
            .to_line_index(),
        2
    );
}

#[test]
fn characters_are_found_where_they_are_drawn() {
    let mut client = area("abc\ndef", 9);
    client.state.borrow_mut().scrolled = 5.0;
    client.update();
    let node = client.node();
    // The page fills the window, 100 high; the second line's top is at 20,
    // less the 5 it is scrolled up.
    let e = node
        .text_position_from_global_usv_index(5)
        .expect("in the text");
    let mut range = e.to_degenerate_range();
    range.set_end(e.forward_to_character_end());
    assert_eq!(range.text(), "e");
    let boxes = range.bounding_boxes();
    assert_eq!(
        boxes,
        [accesskit::Rect {
            x0: 10.0,
            y0: 15.0,
            x1: 20.0,
            y1: 35.0
        }]
    );
    let found = node.text_position_at_point(accesskit::Point::new(12.0, 30.0));
    assert_eq!(found, e);
}

#[test]
fn a_password_reads_as_bullets() {
    let secret = "pä 😀w";
    let mut client = Client::new(AccessRole::PasswordInput, secret, 99);
    assert_eq!(client.read(), "•••••");
    assert_eq!(client.node().value().as_deref(), Some("•••••"));
    let node = client.node();
    assert!(node.is_password_input());
    let caret = node.text_selection_focus().expect("a caret");
    assert_eq!(caret.to_global_usv_index(), 5);

    // As an adapter asks: the second bullet to the fourth.
    let selection = {
        let node = client.node();
        let at = |index| node.text_position_from_global_usv_index(index).expect("in");
        let mut range = at(1).to_degenerate_range();
        range.set_end(at(4));
        range.to_text_selection()
    };
    let data = ActionData::SetTextSelection(selection);
    assert!(client.ask(Action::SetTextSelection, data));
    {
        let state = client.state.borrow();
        assert!(&state.text[state.anchor..state.caret] == "ä 😀");
    }
    let sent = client.update();
    assert_eq!(client.node().text_selection().expect("one").text(), "•••");
    let sent = format!("{sent:?}");
    assert!(!sent.contains('ä') && !sent.contains('😀'));
}

#[test]
fn a_text_is_set_by_a_string_only() {
    let mut client = area("one", 9);
    assert!(!client.ask(Action::SetValue, ActionData::NumericValue(2.0)));
    assert!(client.ask(Action::SetValue, ActionData::Value("two\n".into())));
    client.update();
    assert_eq!(client.read(), "two\n");
    assert_reads(&client);
}

/// The next number of a fixed sequence, below `below`.
fn random(seed: &mut u64, below: usize) -> usize {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    (*seed % below.max(1) as u64) as usize
}

/// Some character boundary of `text`.
fn random_place(seed: &mut u64, text: &str) -> usize {
    let mut at = random(seed, text.len() + 1);
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

#[test]
fn any_edits_read_back_exactly() {
    let long = "long ".repeat(130);
    let pieces = [
        "a", "b", " ", "\n", "\n\n", "é", "😀", "漢字 ", "word ", "x, y\n", &long,
    ];
    let mut seed = 0x9E37_79B9_7F4A_7C15;
    for columns in [7, 300] {
        let mut client = area("", columns);
        for step in 0..250 {
            let text = client.state.borrow().text.clone();
            let before = client.node().document_range().to_text_selection();
            let (from, to) = (
                random_place(&mut seed, &text),
                random_place(&mut seed, &text),
            );
            let (from, to) = (from.min(to), from.max(to));
            // Mostly typing, now and then a deletion or a replacement.
            let to = if step % 5 == 0 { to } else { from };
            let piece = match step % 10 {
                0 => "",
                _ => pieces[random(&mut seed, pieces.len())],
            };
            let text = format!("{}{piece}{}", &text[..from], &text[to..]);
            {
                let mut state = client.state.borrow_mut();
                state.set(text, from + piece.len());
                let text = state.text.clone();
                if step % 3 == 0 {
                    state.anchor = random_place(&mut seed, &text);
                }
            }
            // A request made for the text as it was: done or refused.
            let wild = TextSelection {
                anchor: TextPosition {
                    character_index: random(&mut seed, 300),
                    ..before.anchor
                },
                focus: before.focus,
            };
            if client.ask(Action::SetTextSelection, ActionData::SetTextSelection(wild)) {
                let state = client.state.borrow();
                assert!(state.text.is_char_boundary(state.anchor));
                assert!(state.text.is_char_boundary(state.caret));
            }
            client.update();
            assert_reads(&client);
        }
    }
}

/// What a client costs with a text of each size: agg-gui's part and
/// AccessKit's, for the whole text, for one typed letter and for scrolling, and
/// what an adapter reads on every change (Linux the whole text before and
/// after, macOS and Windows the caret's index). `ACCESS_TEXT_LIMIT` is chosen
/// by this. The lines are made outside the times: that is the widget's.
#[test]
#[ignore = "prints timings"]
fn cost_of_a_text() {
    let line = "The quick brown fox jumps over the lazy dog, then it rests a while in the sun.\n";
    for size in [10_000, 25_000, 50_000, 100_000, 1_000_000] {
        let text = line.repeat(size / line.len());
        let words = Instant::now();
        let starts = access_word_starts(&text, 0..text.len()).len();
        let words = words.elapsed();
        let making = Instant::now();
        let (app, state) = page(AccessRole::MultilineTextInput, &text, 99);
        let making = making.elapsed();
        println!("{size} bytes: {starts} words found in {words:?}, all lines made in {making:?}");
        let mut ours = AccessTree::new();
        let mut theirs: Option<Tree> = None;
        for what in [
            "first", "a letter", "at rest", "a letter", "a line", "scroll",
        ] {
            {
                let mut state = state.borrow_mut();
                let middle = state.text.len() / 2;
                let mut text = state.text.clone();
                match what {
                    "a letter" => text.insert(middle, 'x'),
                    "a line" => text.insert(middle, '\n'),
                    "scroll" => state.scrolled += 7.0,
                    _ => {}
                }
                if text.len() != state.text.len() {
                    state.set(text, middle + 1);
                }
            }
            let core = Instant::now();
            let update = ours.update(&app, "Title");
            let core = core.elapsed();
            let runs = update.runs.len();
            let mapping = Instant::now();
            let update = tree_update(&update, theirs.is_none());
            let mapping = mapping.elapsed();
            let consumer = Instant::now();
            match &mut theirs {
                Some(tree) => tree.update_and_process_changes(update, &mut NoChanges),
                None => theirs = Some(Tree::new(update, true)),
            }
            let consumer = consumer.elapsed();
            let tree = theirs.as_ref().expect("made");
            let page = tree.state().root().children().next().expect("the page");
            let reading = Instant::now();
            let length = page.document_range().text().len();
            let reading = reading.elapsed();
            let caret = Instant::now();
            let at = page
                .text_selection_focus()
                .expect("a caret")
                .to_global_utf16_index();
            let caret = caret.elapsed();
            let lines = Instant::now();
            let line = page
                .text_selection_focus()
                .expect("a caret")
                .to_line_index();
            let lines = lines.elapsed();
            println!(
                "  {what:9} {runs:6} runs: core {core:>10.1?}  mapping {mapping:>10.1?}  \
                 consumer {consumer:>10.1?} | text ({length}) {reading:>9.1?}  \
                 caret index ({at}) {caret:>9.1?}  its line ({line}) {lines:>9.1?}"
            );
        }
    }
}
