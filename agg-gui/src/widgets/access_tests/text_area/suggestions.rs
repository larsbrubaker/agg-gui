//! The caret suggestion list of an area, for a screen reader. What the list
//! itself tells and takes is the same as a text field's and is tested there
//! (`access_tests/suggestions.rs`); here, that the area passes it on.

use super::*;

const FRUIT: [&str; 4] = ["apple", "apricot", "avocado", "banana"];

/// Offers the [`FRUIT`] that starts with the word at the caret.
fn fruit() -> TextSuggestionController {
    TextSuggestionController::new(|text: &str, caret: usize| {
        let start = text[..caret].rfind([' ', '\n']).map_or(0, |at| at + 1);
        let typed = &text[start..caret];
        let rows = FRUIT
            .iter()
            .filter(|word| !typed.is_empty() && word.starts_with(typed) && **word != typed);
        let rows = rows.map(|word| TextSuggestion::new(*word)).collect();
        TextSuggestionList::new(start, caret - start, rows)
    })
}

/// A focused area with the caret after "one\n", its list and its changes.
fn page() -> (Page, TextSuggestionController, Rc<RefCell<Vec<String>>>) {
    let (changes, mut change) = log::<String>();
    let list = fruit();
    let area = area("one\n")
        .with_text_suggestions(list.clone())
        .on_change(move |t| change(t.to_owned()));
    let mut page = Page::focused(area.with_access_name("Fruit"));
    page.put_caret(4);
    page.screen.painted_frame();
    (page, list, changes)
}

/// The row called `name`; the list can be called the same.
fn row_id(page: &Page, name: &str) -> AccessNodeId {
    let mut nodes = page.screen.all().into_iter();
    let is_row = |n: &AccessSnapshotNode| {
        n.node.role == AccessRole::ListBoxOption && n.node.name.as_deref() == Some(name)
    };
    nodes.find(is_row).expect("a row").id
}

#[test]
fn the_row_a_key_would_take_is_spoken_while_the_focus_is_on_the_text() {
    let (mut page, ..) = page();
    let spoken = |page: &Page| -> Vec<String> {
        let nodes = page.screen.all().into_iter().filter(|n| n.node.live);
        nodes.filter_map(|n| n.node.name).collect()
    };
    assert!(spoken(&page).is_empty());
    page.type_text("a");
    assert_eq!(spoken(&page), ["apple"]);
    page.key(Key::ArrowDown);
    assert!(spoken(&page).is_empty(), "the focus says it");
    assert!(page.ask(AccessAction::Focus));
    assert_eq!(spoken(&page), ["apricot"]);
    page.type_text("v");
    assert_eq!(spoken(&page), ["avocado"]);
}

#[test]
fn the_open_list_is_a_part_of_the_area() {
    let (mut page, list, _) = page();
    assert_eq!(page.screen.outline(), ["MultilineTextInput Fruit"]);
    assert_eq!(page.node().node.expanded, None);
    page.type_text("a");
    let open = [
        "MultilineTextInput Fruit",
        "ListBox apple",
        "ListBoxOption apple",
        "ListBoxOption apricot",
        "ListBoxOption avocado",
    ];
    assert_eq!(page.screen.outline(), open);
    let node = page.node().node;
    assert_eq!(node.expanded, Some(true));
    assert_eq!(node.popup, Some(AccessPopup::ListBox));
    assert_eq!(page.told(), "one\na");
    let row = list.row_bounds(1).expect("in view");
    let told = page.screen.named("apricot").bounds;
    assert_eq!((told.x, told.height), (row.x, row.height));
    assert_eq!(told.y, VIEW.height - row.y - row.height);
}

#[test]
fn the_focus_goes_to_a_row_with_the_arrows_only() {
    let (mut page, _, _) = page();
    page.type_text("a");
    assert_eq!(page.screen.focused(), "Fruit");
    page.key(Key::ArrowDown);
    assert_eq!(page.screen.focused(), "apricot");
    page.type_text("p");
    assert_eq!(page.screen.focused(), "Fruit", "typing");
    page.key(Key::ArrowDown);
    page.key(Key::Escape);
    assert_eq!(page.screen.focused(), "Fruit");
    assert!(page.screen.find("apple").is_none());
}

#[test]
fn a_client_goes_to_a_row_and_picks_one() {
    let (mut page, list, changes) = page();
    page.type_text("a");
    let id = row_id(&page, "avocado");
    assert!(page.screen.act(id, AccessAction::Focus));
    assert_eq!(page.screen.focused(), "avocado");
    assert_eq!(list.highlight_index(), 2);
    assert!(page.screen.act(id, AccessAction::Click));
    assert_eq!(page.text(), "one\navocado");
    assert_eq!(*changes.borrow(), ["one\na", "one\navocado"], "once");
    assert_eq!(page.caret(), (1, 7));
    assert_eq!(page.screen.focused(), "Fruit");
    assert!(!page.screen.act(id, AccessAction::Click), "it is gone");
    page.area().undo();
    assert_eq!(page.text(), "one\na", "one step");
}

#[test]
fn a_client_closes_the_list() {
    let (mut page, list, changes) = page();
    assert!(!page.ask(AccessAction::Collapse), "it is closed");
    page.type_text("a");
    assert!(page.ask(AccessAction::Collapse));
    assert!(!list.is_open());
    assert_eq!(page.screen.outline().len(), 1);
    assert_eq!(changes.borrow().len(), 1);
}

/// The list is of the text and caret it was asked at.
#[test]
fn a_list_the_owner_wrote_behind_is_not_told() {
    let (mut page, _, _) = page();
    page.type_text("a");
    let row = row_id(&page, "apple");
    page.state.borrow_mut().text.insert_str(0, "é ");
    page.state.borrow_mut().note_text_change();
    assert!(!page.screen.act(row, AccessAction::Click));
    assert_eq!(page.screen.outline(), ["MultilineTextInput Fruit"]);
    assert_eq!(page.text(), "é one\na");
}

#[test]
fn a_disabled_area_and_an_open_menu_come_before_the_list() {
    let _desktop = desktop();
    let (mut page, _, _) = page();
    page.type_text("a");
    let row = row_id(&page, "apple");
    page.area().set_enabled(false);
    assert!(!page.screen.act(row, AccessAction::Click));
    page.area().set_enabled(true);
    let id = page.id();
    assert!(page.screen.act(id, AccessAction::Focus));
    page.type_text("p");
    let row = row_id(&page, "apple");
    click_with(
        &mut page.screen,
        Point::new(200.0, 300.0),
        MouseButton::Right,
    );
    page.screen.role(AccessRole::Menu);
    assert!(!page.screen.act(row, AccessAction::Click));
    let node = page.node().node;
    assert!(!node.actions.contains(&AccessActionKind::Collapse));
    assert_eq!(page.text(), "one\nap");
}

#[test]
fn a_request_on_the_text_takes_the_focus_back_to_it() {
    let set = |text: &str| AccessAction::SetText(text.to_owned());
    let caret = AccessAction::SetTextSelection {
        anchor: 5,
        caret: 5,
    };
    // Whether the list stays open; a new text asks the provider again.
    for (action, stays) in [
        (AccessAction::Focus, true),
        (caret, false),
        (set("two"), false),
        (set("two\nb"), true),
    ] {
        let (mut page, list, _) = page();
        page.type_text("a");
        page.key(Key::ArrowDown);
        assert_eq!(page.screen.focused(), "apricot");
        assert!(page.ask(action.clone()));
        assert_eq!(page.screen.focused(), "Fruit", "{action:?}");
        assert_eq!(list.is_open(), stays, "{action:?}");
        assert_eq!(
            page.screen.find("banana").is_some(),
            page.text() == "two\nb"
        );
    }
}
