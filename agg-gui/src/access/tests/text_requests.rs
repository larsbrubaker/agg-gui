//! What a client may ask of a text, and passwords.

use super::page::Reader;
use super::*;

fn area(text: &str) -> Reader {
    Reader::new(AccessRole::MultilineTextInput, text, 9)
}

fn set_text(text: &str) -> AccessAction {
    AccessAction::SetText(text.into())
}

fn select(anchor: usize, caret: usize) -> AccessAction {
    AccessAction::SetTextSelection { anchor, caret }
}

fn asked(reader: &Reader) -> Vec<AccessAction> {
    std::mem::take(&mut reader.state.borrow_mut().asked)
}

#[test]
fn a_text_is_replaced() {
    let mut reader = area("one");
    assert!(reader.ask(set_text("two\nthree")));
    reader.update();
    assert_eq!(reader.values(), ["two\n", "three"]);
}

#[test]
fn a_text_that_cannot_be_edited_is_not_replaced() {
    type Change = fn(&Reader);
    let changes: [(Change, bool); 3] = [
        (|r| r.state.borrow_mut().read_only = true, true),
        (|r| r.state.borrow_mut().part = Some(1..2), true),
        (|r| r.state.borrow_mut().enabled = false, false),
    ];
    for (change, selects) in changes {
        // Whether or not the client has heard of the change.
        for heard in [true, false] {
            let mut reader = area("one\ntwo");
            change(&reader);
            if heard {
                reader.update();
                let kinds = reader.node().node.actions;
                assert!(!kinds.contains(&AccessActionKind::SetText));
            }
            assert!(!reader.ask(set_text("gone")));
            assert!(asked(&reader).is_empty());
            assert_eq!(reader.ask(select(4, 5)), selects);
        }
    }
}

/// The client would replace what it was not told of.
#[test]
fn a_text_told_in_part_is_not_replaced_until_all_of_it_is_told() {
    let mut reader = area("one\ntwo");
    reader.state.borrow_mut().part = Some(1..2);
    reader.update();
    reader.state.borrow_mut().part = None;
    assert!(!reader.ask(set_text("gone")));
    assert!(asked(&reader).is_empty());
    reader.update();
    assert!(reader.ask(set_text("new")));
}

#[test]
fn a_node_without_a_text_takes_no_text() {
    let node = AccessNode::new(AccessRole::TextInput)
        .with_name("page")
        .with_action(AccessActionKind::SetText)
        .with_action(AccessActionKind::SetTextSelection);
    let mut app = app_of(vec![probe(Some(node)).on_action(|_, _, _| true)]);
    let mut tree = AccessTree::new();
    let id = named(&tree.update(&app, "Test"), "page").id;
    assert!(!tree.perform(&mut app, id, &set_text("x")));
    assert!(!tree.perform(&mut app, id, &select(0, 0)));
    let run = AccessTextPosition {
        run: id,
        character: 0,
    };
    assert!(!tree.select_text(&mut app, id, run, run));
}

#[test]
fn a_selection_in_runs_reaches_the_widget_in_bytes() {
    let mut reader = area("é😀\nab");
    let runs = reader.told().runs;
    assert!(reader.select((runs[0], 1), (runs[1], 2)));
    assert_eq!(asked(&reader), [select(2, 9)]);
    // The end of a run and the start of the next are one place.
    assert!(reader.select((runs[1], 0), (runs[0], 3)));
    assert_eq!(asked(&reader), [select(7, 7)]);

    // An edit elsewhere, not told yet: the place moves with its line.
    reader.state.borrow_mut().set("é😀\nnew\nab");
    assert!(reader.select((runs[1], 1), (runs[1], 1)));
    assert_eq!(asked(&reader), [select(12, 12)]);
}

#[test]
fn a_selection_in_a_run_that_changed_is_refused() {
    let mut reader = area("one\ntwo\nthree");
    let runs = reader.told().runs;
    reader.state.borrow_mut().type_at(4, "x");
    assert!(!reader.select((runs[1], 1), (runs[1], 1)));
    assert!(!reader.select((runs[0], 1), (runs[1], 1)), "one end");
    assert!(reader.select((runs[0], 1), (runs[2], 1)));
    // Told of the change, the client may.
    reader.update();
    assert!(reader.select((runs[1], 1), (runs[1], 1)));

    // The line is gone, told or not.
    let last = reader.told().runs[2];
    reader.state.borrow_mut().set("one");
    assert!(!reader.select((last, 0), (last, 0)));
    reader.update();
    assert!(!reader.select((last, 0), (last, 0)));
}

#[test]
fn places_that_are_nowhere_are_refused() {
    let mut reader = area("é\nab");
    let node = reader.node().id;
    let runs = reader.told().runs;
    let good = (runs[0], 0);
    let nowhere = AccessNodeId::from_raw(u64::MAX).expect("not 0");
    for bad in [
        (runs[0], 3),
        (runs[1], usize::MAX),
        (node, 0),
        (nowhere, 0),
        (nowhere, usize::MAX),
    ] {
        assert!(!reader.select(bad, good));
        assert!(!reader.select(good, bad));
    }
    for bad in [1, 6, usize::MAX] {
        assert!(!reader.ask(select(bad, 0)));
        assert!(!reader.ask(select(0, bad)));
    }
    assert!(asked(&reader).is_empty());
    assert!(reader.ask(select(5, 2)));
}

const SECRET: &str = "pä 😀w";

/// No character of [`SECRET`] but the bullets' is in `told`.
#[track_caller]
fn assert_hidden(told: &str) {
    // The letters are in the names of types too.
    assert!(!told.contains('ä') && !told.contains('😀') && !told.contains("pä"));
    assert!(!told.contains("\\u{e4}") && !told.contains("1f600"));
}

#[test]
fn a_password_is_told_in_bullets() {
    let mut reader = Reader::new(AccessRole::PasswordInput, SECRET, 99);
    assert_eq!(reader.values(), ["•••••"]);
    let run = &reader.runs()[0];
    assert!(run.text.word_starts.is_empty());
    assert_eq!(run.text.character_lengths, [3; 5]);
    assert_eq!(reader.caret(), (0, 5));
    assert_hidden(&format!("{:?}", reader.tree.full()));
    let widget = root_children(&mut reader.app)[0].access_node();
    assert_hidden(&format!("{widget:?}"));

    // Bullets are counted, whatever they hide.
    let run = run.id;
    assert!(reader.select((run, 1), (run, 4)));
    assert_eq!(asked(&reader), [select(3, 12)]);
    let state = reader.state.borrow();
    assert!(&SECRET[state.anchor..state.caret] == "ä 😀");
}

#[test]
fn a_password_set_by_a_client_is_in_no_debug_text() {
    let mut reader = Reader::new(AccessRole::PasswordInput, "", 99);
    let action = set_text(SECRET);
    assert_eq!(format!("{action:?}"), "SetText(..)");
    assert!(reader.ask(action));
    assert!(reader.state.borrow().text == SECRET);
    assert_hidden(&format!("{:?}", reader.update()));
}

#[test]
fn a_password_field_tells_no_value() {
    let node = AccessNode::new(AccessRole::PasswordInput)
        .with_name("page")
        .with_value(SECRET);
    let update = full(&app_of(vec![probe(Some(node))]));
    assert_eq!(named(&update, "page").node.value, None);
}

/// A field that forgets to mask is caught in development, and tells nothing in
/// a release.
#[test]
fn a_password_that_is_not_masked_is_not_told() {
    let lines = super::page::lines_of(SECRET, 99, &[]);
    let node = AccessNode::new(AccessRole::PasswordInput)
        .with_name("page")
        .with_action(AccessActionKind::SetText)
        .with_text(AccessText::new(lines));
    let app = app_of(vec![probe(Some(node))]);
    let told = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| full(&app)));
    if cfg!(debug_assertions) {
        let message = *told.expect_err("asserted").downcast::<String>().unwrap();
        assert!(message.contains("not masked"), "another panic");
        assert_hidden(&message);
    } else {
        let update = told.expect("no panic");
        let node = named(&update, "page");
        assert!(node.text.is_none() && node.node.actions.is_empty());
        assert!(update.runs.is_empty());
    }
}

#[test]
fn offsets_go_through_the_mask_and_back() {
    for (at, c) in SECRET.char_indices() {
        let masked = AccessMask::offset(SECRET, at);
        assert_eq!(AccessMask::own_offset(SECRET, masked), at);
        // Inside a character, before it.
        assert_eq!(AccessMask::offset(SECRET, at + c.len_utf8() - 1), masked);
    }
    let end = AccessMask::text(SECRET).len();
    assert_eq!(AccessMask::offset(SECRET, SECRET.len()), end);
    assert_eq!(AccessMask::offset(SECRET, usize::MAX), end);
    for past in [end, end + 1, usize::MAX] {
        assert_eq!(AccessMask::own_offset(SECRET, past), SECRET.len());
    }
}
