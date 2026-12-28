//! Tab views for a screen reader: the bar's tabs and button, which page and
//! whether the sidebar is told, and a selection the app changes meanwhile.

use super::*;
use crate::{Key, Modifiers, MouseButton};

/// Pages "One" and "Two", each a button "In one", "In two".
fn pages() -> TabView {
    let page = |name: &str| Box::new(Button::new(name, font())) as Box<dyn Widget>;
    TabView::new(font())
        .add_tab("One", page("In one"))
        .add_tab("Two", page("In two"))
}

fn screen_of(view: TabView) -> Screen {
    Screen::of(Box::new(view))
}

fn selected(screen: &Screen) -> Vec<Option<bool>> {
    ["One", "Two"]
        .iter()
        .map(|name| screen.named(name).node.selected)
        .collect()
}

#[test]
fn a_tab_view_holds_its_tabs_its_button_and_the_page_on_show() {
    let view = pages().with_action_button("Pin", || {});
    let mut screen = screen_of(view.with_access_name("Settings"));
    assert_eq!(
        screen.outline(),
        [
            "Group Settings",
            "TabList -",
            "Tab One",
            "Tab Two",
            "Button Pin",
            "Button In one"
        ],
        "the name is heard once"
    );
    let list = screen.role(AccessRole::TabList);
    assert_eq!(list.item_count, Some(2));
    assert_eq!(
        list.children,
        [screen.named("One").id, screen.named("Two").id]
    );
    let two = screen.named("Two");
    assert_eq!(two.node.position, Some(AccessPosition::new(1, 2)));
    assert_eq!(two.node.actions, [AccessActionKind::Click]);
    assert!(!two.focusable, "the keys go to the tab on show");
    assert_eq!(screen.named("One").node.actions, CLICK_FOCUS);
    assert_eq!(screen.named("Pin").node.actions, CLICK_FOCUS);
    assert_eq!(selected(&screen), [Some(true), Some(false)]);
    assert!(screen.tree.update(&screen.app, "Test").is_empty());
}

#[test]
fn a_tab_switches_the_page_as_the_mouse_does() {
    let cell = Rc::new(Cell::new(0));
    let mut screen = screen_of(pages().with_active_tab_cell(Rc::clone(&cell)));
    let ids = screen.role(AccessRole::TabList).children;
    assert!(screen.click("Two"));
    assert_eq!(cell.get(), 1);
    assert_eq!(selected(&screen), [Some(false), Some(true)]);
    assert!(screen.find("In one").is_none() && screen.find("In two").is_some());
    assert!(screen.click("Two"), "nothing to change is no refusal");
    assert_eq!(screen.role(AccessRole::TabList).children, ids);
}

#[test]
fn the_parts_of_the_bar_are_where_the_mouse_presses_them() {
    let (count, add) = counter();
    let add = RefCell::new(add);
    let view = pages().with_action_button("Pin", move || (add.borrow_mut())());
    let mut screen = screen_of(view);
    let press = |screen: &mut Screen, name: &str| {
        let at = screen.named(name).bounds.center();
        let mods = Modifiers::default();
        screen
            .app
            .on_mouse_down(at.x, at.y, MouseButton::Left, mods);
        screen.app.on_mouse_up(at.x, at.y, MouseButton::Left, mods);
        screen.frame();
    };
    press(&mut screen, "Two");
    assert_eq!(selected(&screen), [Some(false), Some(true)]);
    press(&mut screen, "One");
    assert_eq!(selected(&screen), [Some(true), Some(false)]);
    press(&mut screen, "Pin");
    assert_eq!(count.get(), 1);
}

#[test]
fn the_action_button_is_a_toggle_and_calls_once() {
    let (count, add) = counter();
    let add = RefCell::new(add);
    let mut screen = screen_of(pages().with_action_button("Pin", move || (add.borrow_mut())()));
    assert_eq!(screen.named("Pin").node.toggled, Some(AccessToggled::Off));
    assert!(screen.click("Pin"));
    assert_eq!(count.get(), 1);
    assert_eq!(screen.named("Pin").node.toggled, Some(AccessToggled::On));
    assert_eq!(selected(&screen), [Some(true), Some(false)]);
}

#[test]
fn nothing_is_told_of_a_bar_before_it_is_laid_out() {
    let cell = Rc::new(Cell::new(1));
    let app = App::new(Box::new(pages().with_active_tab_cell(cell)));
    let mut screen = Screen {
        app,
        tree: AccessTree::new(),
    };
    screen.tree.update(&screen.app, "Test");
    assert_eq!(screen.outline(), ["Group -"]);
    screen.frame();
    assert_eq!(selected(&screen), [Some(false), Some(true)]);
}

#[test]
fn a_selection_the_app_makes_is_told_with_its_page() {
    let cell = Rc::new(Cell::new(0));
    let mut screen = screen_of(pages().with_active_tab_cell(Rc::clone(&cell)));
    cell.set(1);
    screen.tree.update(&screen.app, "Test");
    assert_eq!(selected(&screen), [Some(true), Some(false)]);
    assert!(screen.find("In one").is_some(), "as on the screen");
    screen.frame();
    assert_eq!(selected(&screen), [Some(false), Some(true)]);
    assert!(screen.find("In two").is_some());
}

#[test]
fn a_tab_asked_for_after_the_app_chose_another_wins() {
    let cell = Rc::new(Cell::new(0));
    let mut screen = screen_of(pages().with_active_tab_cell(Rc::clone(&cell)));
    cell.set(1);
    assert!(screen.click("One"));
    assert_eq!(cell.get(), 0);
    assert_eq!(selected(&screen), [Some(true), Some(false)]);
}

#[test]
fn a_page_that_goes_takes_its_focus_along() {
    let (told, mut tell) = log();
    let field = |name: &str| TextField::new(font()).with_access_name(name);
    let first = field("First").on_edit_complete(move |text: &str| tell(text.to_owned()));
    let view = TabView::new(font())
        .add_tab("One", Box::new(first))
        .add_tab("Two", Box::new(field("Second")))
        .with_action_button("Pin", || {});
    let mut screen = screen_of(view);
    let inside = screen.named("First").id;
    assert!(screen.act(inside, AccessAction::Focus));
    screen.type_text("ab");
    assert!(screen.click("Pin") && screen.click("One"));
    assert_eq!(screen.focused(), "First", "its page stays");
    assert!(screen.click("Two"));
    assert!(!screen.app.has_focus(), "the other page was not asked for");
    assert_eq!(*told.borrow(), ["ab"], "the field heard that it lost it");
    assert!(screen.click("One"));
    assert!(!screen.app.has_focus());
}

#[test]
fn a_hidden_sidebar_is_not_told_and_not_reached() {
    let show = Rc::new(Cell::new(false));
    let sidebar = Box::new(Button::new("Side", font()));
    let mut screen = screen_of(pages().with_sidebar(sidebar, Rc::clone(&show)));
    assert!(screen.find("Side").is_none());
    for stop in ["One", "In one", "One", "In one"] {
        screen.key(Key::Tab, Modifiers::default());
        assert_eq!(screen.focused(), stop);
    }
    show.set(true);
    screen.frame();
    screen.key(Key::Tab, Modifiers::default());
    assert_eq!(screen.focused(), "Side");
    // It stays beside whichever page shows.
    assert!(screen.click("Two"));
    assert_eq!(
        screen.outline(),
        [
            "Group -",
            "TabList -",
            "Tab One",
            "Tab Two",
            "Button In two",
            "Button Side"
        ]
    );
    show.set(false);
    screen.frame();
    assert!(screen.find("Side").is_none());
    assert!(!screen.app.has_focus(), "nothing hidden keeps the focus");
    // Another page while it is hidden, and it comes back to the same place.
    assert!(screen.click("One"));
    show.set(true);
    screen.frame();
    assert_eq!(screen.outline()[4..], ["Button In one", "Button Side"]);
}

#[test]
fn a_press_on_the_tab_on_show_wins_over_what_the_app_chose_before() {
    let cell = Rc::new(Cell::new(0));
    let mut screen = screen_of(pages().with_active_tab_cell(Rc::clone(&cell)));
    let at = screen.named("One").bounds.center();
    cell.set(1);
    let mods = Modifiers::default();
    screen
        .app
        .on_mouse_down(at.x, at.y, MouseButton::Left, mods);
    screen.app.on_mouse_up(at.x, at.y, MouseButton::Left, mods);
    screen.frame();
    assert_eq!(cell.get(), 0);
    assert_eq!(selected(&screen), [Some(true), Some(false)]);
}

#[test]
fn the_focus_is_told_on_the_part_of_the_bar_that_has_the_keys() {
    let none = Modifiers::default();
    let mut screen = screen_of(pages().with_action_button("Pin", || {}));
    screen.key(Key::Tab, none);
    assert_eq!(screen.focused(), "One");
    screen.key(Key::ArrowRight, none);
    assert_eq!(screen.focused(), "Two");
    assert_eq!(selected(&screen), [Some(false), Some(true)]);
    screen.key(Key::Tab, none);
    assert_eq!(screen.focused(), "Pin");
    screen.key(Key::Tab, none);
    assert_eq!(screen.focused(), "In two", "the page's own");
    let actions = |name: &str| screen.named(name).node.actions;
    assert_eq!(actions("Two"), CLICK_FOCUS);
    assert_eq!(actions("One"), [AccessActionKind::Click]);
}

#[test]
fn a_part_of_the_bar_asked_for_takes_the_focus() {
    let (count, add) = counter();
    let add = RefCell::new(add);
    let mut screen = screen_of(pages().with_action_button("Pin", move || (add.borrow_mut())()));
    let id = |screen: &Screen, name: &str| screen.named(name).id;
    let (one, two, pin) = (id(&screen, "One"), id(&screen, "Two"), id(&screen, "Pin"));
    let inside = id(&screen, "In one");
    assert!(screen.act(inside, AccessAction::Focus));
    assert!(screen.act(pin, AccessAction::Focus));
    assert_eq!(screen.focused(), "Pin");
    screen.key(Key::Enter, Modifiers::default());
    assert_eq!(count.get(), 1);
    assert!(screen.act(one, AccessAction::Focus));
    assert_eq!(screen.focused(), "One");
    assert!(!screen.act(two, AccessAction::Focus), "it would switch");
    assert_eq!(screen.focused(), "One");
    assert_eq!(selected(&screen), [Some(true), Some(false)]);
    // The view as a whole: its keys stay where they are.
    let view = screen.role(AccessRole::Group).id;
    assert!(screen.act(pin, AccessAction::Focus) && screen.act(view, AccessAction::Focus));
    assert_eq!(screen.focused(), "Pin");
    assert_eq!(count.get(), 1);
}

#[test]
fn a_tab_clicked_while_the_bar_has_the_focus_leaves_it_there() {
    let mut screen = screen_of(pages());
    screen.key(Key::Tab, Modifiers::default());
    assert!(screen.click("Two"));
    assert_eq!(screen.focused(), "Two");
    screen.key(Key::ArrowLeft, Modifiers::default());
    assert_eq!(screen.focused(), "One");
}
