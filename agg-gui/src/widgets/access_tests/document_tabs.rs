//! Document tabs for a screen reader: each tab with its close button, what is
//! said of a document, and requests that come as the app changes its tabs. The
//! context menu is in `access_tests/menu.rs`.

use super::*;
use crate::{Modifiers, MouseButton};

type Tabs = Rc<RefCell<Vec<DocumentTab>>>;
type Events = Rc<RefCell<Vec<DocumentTabsEvent>>>;

/// Documents 1, 2, ... titled `names`, the first active.
fn docs(names: &[&str]) -> Tabs {
    let tab = |(i, name): (usize, &&str)| DocumentTab::new(i as u64 + 1, *name).active(i == 0);
    Rc::new(RefCell::new(names.iter().enumerate().map(tab).collect()))
}

/// A strip over `tabs`, whose app does what it is asked, and what it was asked.
fn strip(tabs: &Tabs) -> (DocumentTabs, Events) {
    let events = Events::default();
    let (read, write, log) = (Rc::clone(tabs), Rc::clone(tabs), Rc::clone(&events));
    let strip = DocumentTabs::new(
        font(),
        move || read.borrow().clone(),
        move |event| {
            let mut tabs = write.borrow_mut();
            match event {
                DocumentTabsEvent::Activate { id, .. } => {
                    tabs.iter_mut().for_each(|t| t.active = t.id == id);
                }
                DocumentTabsEvent::Close { index, .. } => drop(tabs.remove(index)),
                DocumentTabsEvent::New => tabs.push(DocumentTab::new(99, "new")),
                _ => {}
            }
            log.borrow_mut().push(event);
        },
    );
    (strip, events)
}

fn screen_over(tabs: &Tabs) -> (Screen, Events) {
    let (strip, events) = strip(tabs);
    (Screen::one(strip), events)
}

/// Ask with no frame since the app's last change.
fn ask_at_once(screen: &mut Screen, id: AccessNodeId) -> bool {
    let click = AccessAction::Click;
    screen.tree.perform(&mut screen.app, id, &click)
}

#[test]
fn each_tab_is_followed_by_its_close_button() {
    let tabs = docs(&["a", "b"]);
    let (strip, _) = strip(&tabs);
    let mut screen = Screen::one(strip.with_access_name("Open files"));
    assert_eq!(
        screen.outline(),
        [
            "TabList Open files",
            "Tab a",
            "Button Close a",
            "Tab b",
            "Button Close b",
            "Button New tab"
        ]
    );
    let list = screen.role(AccessRole::TabList);
    assert_eq!(list.item_count, Some(2), "the buttons do not count");
    assert_eq!(list.children.len(), 5, "side by side");
    let (a, b) = (screen.named("a"), screen.named("b"));
    assert_eq!(
        (a.node.selected, b.node.selected),
        (Some(true), Some(false))
    );
    assert_eq!(b.node.position, Some(AccessPosition::new(1, 2)));
    assert_eq!(b.node.actions, [AccessActionKind::Click]);
    assert!(!b.focusable, "the strip takes no focus");
    assert!(screen.tree.update(&screen.app, "Test").is_empty());
    screen.painted_frame();
    assert!(screen.tree.update(&screen.app, "Test").is_empty());
}

#[test]
fn without_a_new_button_none_is_told() {
    let (strip, _) = strip(&docs(&["a"]));
    let screen = Screen::one(strip.with_new_button(false));
    assert_eq!(screen.outline(), ["TabList -", "Tab a", "Button Close a"]);
}

#[test]
fn the_name_says_what_is_the_matter_with_a_document() {
    let tabs = docs(&["a", "b", "c", "d"]);
    {
        let mut tabs = tabs.borrow_mut();
        tabs[0].dirty = true;
        tabs[1].missing = true;
        tabs[2].preview = true;
        (tabs[3].dirty, tabs[3].missing) = (true, true);
        tabs[0].tooltip = "/docs/a".to_owned();
        tabs[1].tooltip = "b".to_owned();
    }
    let (screen, _) = screen_over(&tabs);
    let description = |name: &str| screen.named(name).node.description;
    assert_eq!(description("a, unsaved").as_deref(), Some("/docs/a"));
    assert_eq!(description("b, file missing"), None, "its title again");
    assert_eq!(description("c, preview"), None);
    assert!(screen.find("d, unsaved, file missing").is_some());
    assert!(screen.find("Close a").is_some());
}

#[test]
fn an_app_says_it_in_its_own_language() {
    let tabs = docs(&["a"]);
    tabs.borrow_mut()[0].dirty = true;
    let (strip, _) = strip(&tabs);
    let strip = strip.with_new_tab_tooltip("Neuer Tab").with_access_names(
        |tab| match tab.dirty {
            true => format!("{}, nicht gespeichert", tab.title),
            false => tab.title.clone(),
        },
        |tab| format!("{} schließen", tab.title),
    );
    assert_eq!(
        Screen::one(strip).outline()[1..],
        [
            "Tab a, nicht gespeichert",
            "Button a schließen",
            "Button Neuer Tab"
        ]
    );
}

#[test]
fn each_part_does_what_it_says_once() {
    let tabs = docs(&["a", "b", "c"]);
    let (mut screen, events) = screen_over(&tabs);
    assert!(screen.click("b"));
    assert_eq!(screen.named("b").node.selected, Some(true));
    assert_eq!(screen.named("a").node.selected, Some(false));
    assert!(screen.click("Close a"));
    assert!(screen.find("a").is_none());
    assert!(screen.click("New tab"));
    assert!(screen.find("new").is_some());
    assert_eq!(
        *events.borrow(),
        [
            DocumentTabsEvent::Activate { index: 1, id: 2 },
            DocumentTabsEvent::Close { index: 0, id: 1 },
            DocumentTabsEvent::New,
        ]
    );
}

#[test]
fn the_parts_are_where_the_mouse_presses_them() {
    let tabs = docs(&["a", "b"]);
    let (mut screen, events) = screen_over(&tabs);
    for name in ["b", "Close a", "New tab"] {
        let at = screen.named(name).bounds.center();
        let mods = Modifiers::default();
        screen
            .app
            .on_mouse_down(at.x, at.y, MouseButton::Left, mods);
        screen.app.on_mouse_up(at.x, at.y, MouseButton::Left, mods);
        screen.frame();
    }
    assert_eq!(
        *events.borrow(),
        [
            DocumentTabsEvent::Activate { index: 1, id: 2 },
            DocumentTabsEvent::Close { index: 0, id: 1 },
            DocumentTabsEvent::New,
        ]
    );
}

#[test]
fn a_tab_keeps_its_id_as_others_close_and_move() {
    let tabs = docs(&["a", "b", "c"]);
    let (mut screen, events) = screen_over(&tabs);
    let ids = |s: &Screen| ["b", "Close b", "c", "Close c"].map(|name| s.named(name).id);
    let before = ids(&screen);
    tabs.borrow_mut().remove(0);
    screen.frame();
    assert_eq!(ids(&screen), before);
    // Moved with no frame since: the request finds it where it is now.
    tabs.borrow_mut().reverse();
    assert!(ask_at_once(&mut screen, before[0]));
    let told = events.borrow().clone();
    assert_eq!(told, [DocumentTabsEvent::Activate { index: 1, id: 2 }]);
    screen.frame();
    assert_eq!(ids(&screen), before);
}

#[test]
fn a_request_for_a_tab_that_is_gone_or_renamed_is_refused() {
    let tabs = docs(&["a", "b", "c"]);
    let (mut screen, events) = screen_over(&tabs);
    let [b, close_b, c, close_c] =
        ["b", "Close b", "c", "Close c"].map(|name| screen.named(name).id);
    tabs.borrow_mut().remove(1);
    tabs.borrow_mut()[1].title = "z".to_owned();
    for id in [b, close_b, c, close_c] {
        assert!(!ask_at_once(&mut screen, id));
    }
    screen.frame();
    assert!(!ask_at_once(&mut screen, close_b), "long gone");
    assert!(events.borrow().is_empty());
    assert_eq!(tabs.borrow().len(), 2);
    assert!(screen.click("Close z"), "under the name it has now");
}

#[test]
fn a_tab_scrolled_out_of_view_is_told_and_pressed() {
    let names: Vec<String> = (0..20).map(|i| format!("doc {i}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let (mut screen, _) = screen_over(&docs(&names));
    let list = screen.role(AccessRole::TabList).bounds;
    let last = screen.named("doc 19");
    assert!(last.bounds.x > list.right() && last.bounds.width > 0.0);
    assert!(screen.click("doc 19"));
    screen.frame();
    let last = screen.named("doc 19").bounds;
    assert!(last.x >= list.x && last.right() <= list.right(), "in view");
    assert!(screen.named("doc 0").bounds.right() < 0.0);
}

#[test]
fn a_tab_opened_since_the_layout_is_told_at_the_end() {
    let tabs = docs(&["a"]);
    let (mut screen, events) = screen_over(&tabs);
    let end = screen.named("a").bounds.right();
    tabs.borrow_mut().push(DocumentTab::new(7, "b"));
    screen.tree.update(&screen.app, "Test");
    let b = screen.named("b");
    assert_eq!((b.bounds.x, b.bounds.width), (end, 0.0));
    assert!(ask_at_once(&mut screen, b.id));
    let told = events.borrow().clone();
    assert_eq!(told, [DocumentTabsEvent::Activate { index: 1, id: 7 }]);
}

#[test]
fn a_drag_in_progress_leaves_the_order_as_the_app_has_it() {
    let (mut screen, events) = screen_over(&docs(&["a", "b", "c"]));
    let before = screen.outline();
    let (from, to) = (
        screen.named("a").bounds.center(),
        screen.named("c").bounds.center(),
    );
    let mods = Modifiers::default();
    screen
        .app
        .on_mouse_down(from.x, from.y, MouseButton::Left, mods);
    screen.app.on_mouse_move(from.x + 20.0, from.y);
    screen.app.on_mouse_move(to.x, to.y);
    screen.frame();
    assert!(screen.named("a").bounds.x > from.x, "it is lifted");
    assert_eq!(screen.outline(), before);
    screen.app.on_mouse_up(to.x, to.y, MouseButton::Left, mods);
    assert_eq!(events.borrow().len(), 2, "activated and moved");
}

#[test]
fn a_request_for_one_of_two_tabs_with_the_same_id_is_refused() {
    let tabs = docs(&["a", "b", "c"]);
    tabs.borrow_mut()[1].id = 1;
    let (mut screen, events) = screen_over(&tabs);
    for name in ["a", "b", "Close a", "Close b"] {
        assert!(!screen.click(name), "{name}: which one is not known");
    }
    assert!(events.borrow().is_empty());
    assert!(screen.click("Close c"));
}

#[test]
fn the_app_is_asked_for_its_tabs_no_more_often_without_a_client() {
    let asked = Rc::new(Cell::new(0));
    let count = Rc::clone(&asked);
    let tabs = move || {
        count.set(count.get() + 1);
        vec![DocumentTab::new(1, "a")]
    };
    let mut app = App::new(Box::new(DocumentTabs::new(font(), tabs, |_| {})));
    let mut pixels = crate::Framebuffer::new(VIEW.width as u32, VIEW.height as u32);
    app.layout(VIEW);
    app.paint(&mut crate::GfxCtx::new(&mut pixels));
    assert_eq!(asked.get(), 2, "by the layout and by the paint");
    AccessTree::new().update(&app, "Test");
    assert!(asked.get() > 2, "a client has them read again");
}
