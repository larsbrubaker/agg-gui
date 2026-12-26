//! Requests of a client that come at a bad moment: without the focus, during a
//! drag of the mouse, while an input method composes.

use super::*;

#[test]
fn a_text_set_without_the_focus_completes_the_edit_at_once() {
    let (changes, mut change) = log::<String>();
    let (completed, mut complete) = log::<String>();
    let area = area("old")
        .on_change(move |t| change(t.to_owned()))
        .on_edit_complete(move |t| complete(t.to_owned()));
    let mut page = Page::new(area);
    assert!(page.set("new"));
    assert_eq!(*changes.borrow(), ["new"]);
    assert_eq!(*completed.borrow(), ["new"], "nothing leaves it later");
    assert!(page.set("new"));
    assert_eq!(completed.borrow().len(), 1, "it is the same text");
    // The owner writes, and a client puts back what was completed last.
    page.area().set_text("owner");
    page.screen.frame();
    assert!(page.set("new"));
    assert_eq!(*completed.borrow(), ["new", "new"]);
    // The focus coming and going adds nothing.
    let id = page.id();
    assert!(page.screen.act(id, AccessAction::Focus));
    assert!(page.set("focused"));
    assert_eq!(completed.borrow().len(), 2, "the edit goes on");
    page.area().on_event(&crate::Event::FocusLost);
    assert_eq!(completed.borrow()[2..], ["focused"]);
    page.area().on_event(&crate::Event::FocusLost);
    assert_eq!(completed.borrow().len(), 3);
}

/// What a drag selects from is a place in the text the press was made in.
#[test]
fn a_request_ends_the_drag_of_the_mouse() {
    let _desktop = desktop();
    let mods = Modifiers::default();
    for by_word in [false, true] {
        for set in [false, true] {
            let mut page = Page::focused(area("one two three"));
            let line = page.lines()[0].clone();
            let at = Point::new(line.xs[5] + 1.0, line.bounds.y + 5.0);
            if by_word {
                press(&mut page.screen, at);
            }
            page.screen
                .app
                .on_mouse_down(at.x, at.y, MouseButton::Left, mods);
            page.screen.painted_frame();
            let text = if set {
                "ééééééé"
            } else {
                "one two three"
            };
            if set {
                assert!(page.set(text));
            }
            assert!(page.select(2, 4));
            page.screen.app.on_mouse_move(line.xs[2], at.y);
            page.screen.painted_frame();
            assert_eq!(page.selection(), (2, 4), "word {by_word}, set {set}");
            page.screen
                .app
                .on_mouse_up(line.xs[2], at.y, MouseButton::Left, mods);
            page.type_text("x");
            assert_eq!(page.text(), format!("{}x{}", &text[..2], &text[4..]));
        }
    }
}

#[test]
fn a_text_the_filter_refuses_leaves_the_composition() {
    let (changes, mut change) = log::<String>();
    let area = area("one two")
        .with_text_filter(|new, _| !new.contains('!'))
        .on_change(move |t| change(t.to_owned()));
    let mut page = Page::focused(area);
    assert!(page.select(4, 7));
    assert!(page.screen.app.on_ime_preedit("ni", Some((2, 2))));
    page.screen.painted_frame();
    assert!(!page.set("!"));
    assert_eq!((page.told().as_str(), page.selection()), ("one ni", (6, 6)));
    assert!(page.area().preedit().is_some());
    assert!(changes.borrow().is_empty());
    assert!(page.screen.app.on_text_input("ok"));
    page.screen.frame();
    assert_eq!(page.told(), "one ok", "the composition went on");
}

/// A composition hides the selection it is to replace: what is told is short,
/// and what would be replaced is not.
#[test]
fn a_text_that_is_whole_only_for_a_composition_is_not_set() {
    let text = "a line of it\n".repeat(ACCESS_TEXT_LIMIT / 10);
    let mut page = Page::focused(area(&text));
    page.state.borrow_mut().cursor = 13 * 6_000;
    page.screen.painted_frame();
    assert!(page.screen.app.on_ime_preedit("ni", Some((2, 2))));
    page.screen.painted_frame();
    assert!(!page.node().text.expect("a text").partial);
    assert!(!page.set("short"));
    assert!(page.area().preedit().is_some());
    assert!(page.screen.app.on_ime_preedit("", None));
    assert_eq!(page.text(), text);
}

/// A filter may answer the same question differently the second time.
#[test]
fn a_text_the_filter_refuses_after_all_is_not_set() {
    let asked = Rc::new(Cell::new(0));
    let count = Rc::clone(&asked);
    let area = area("one two").with_text_filter(move |_, _| {
        count.set(count.get() + 1);
        count.get() == 1
    });
    let mut page = Page::focused(area);
    assert!(page.select(6, 2));
    assert!(!page.set("x"));
    assert!(asked.get() > 1);
    assert_eq!(
        (page.text().as_str(), page.selection()),
        ("one two", (6, 2))
    );
}
