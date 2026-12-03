//! Enter on the list (`BrowserList` over a `MemoryFolder`, driven through agg-gui's `App` with
//! real pointer and key events) opens what is selected as a double click on it would: an item
//! through the app's hook (as `Activation::Enter`), a folder by opening it; with several rows
//! selected every selected item, in the list's order, the folders among them left (one list shows
//! one folder); and with nothing selected Enter is left to the app (`activate_selection` answers
//! false), so a dialog's own Enter still reaches it.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use agg_gui::text::Font;
use agg_gui::{App, Key, Modifiers, MouseButton, Point, Rect, Size, Widget};
use agg_gui_file_browser::{
    Activation, BrowserActions, BrowserConfig, BrowserList, BrowserOptions, BrowserRef,
    BrowserState, DoubleClickTarget, Entry, ItemEvent, ViewMode,
};
use agg_gui_files::{Folder, MemoryFolder};

const WIDTH: f64 = 400.0;
const HEIGHT: f64 = 300.0;

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(agg_gui::fonts::NOTO_SANS_REGULAR).expect("bundled font loads"))
}

/// Home holding the folders Projects (holding Brackets) and Notes, and the files b.txt, a.txt,
/// c.txt.
fn home() -> MemoryFolder {
    let home = MemoryFolder::new("Home");
    let projects = home.add_folder("Projects").expect("Projects is free");
    projects.add_folder("Brackets").expect("Brackets is free");
    home.add_folder("Notes").expect("Notes is free");
    home.add_file("b.txt", b"b".to_vec());
    home.add_file("a.txt", b"a".to_vec());
    home.add_file("c.txt", b"c".to_vec());
    home
}

/// An app showing the list of a browser at `root` with `config`, in rows, laid out.
fn list_app(root: Box<dyn Folder>, config: BrowserConfig) -> (App, Rc<RefCell<BrowserState>>) {
    agg_gui::set_device_scale(1.0);
    let state = BrowserState::new(root, config);
    state.borrow_mut().set_view_mode(ViewMode::Rows);
    let mut app = App::new(Box::new(BrowserList::new(&state, font())));
    app.layout(Size::new(WIDTH, HEIGHT));
    (app, state)
}

/// The rectangle of the widget named `id` in the root's coordinates (Y up).
fn find(widget: &dyn Widget, id: &str, origin: Point) -> Option<Rect> {
    let b = widget.bounds();
    let here = Point::new(origin.x + b.x, origin.y + b.y);
    if widget.id() == Some(id) {
        return Some(Rect::new(here.x, here.y, b.width, b.height));
    }
    widget
        .children()
        .iter()
        .find_map(|child| find(child.as_ref(), id, here))
}

/// A click with `mods` on the centre of the row named `id`, then a layout, as a frame would.
fn click_row(app: &mut App, id: &str, mods: Modifiers) {
    let r = find(app.root(), id, Point::new(0.0, 0.0)).unwrap_or_else(|| panic!("no {id}"));
    let (x, y) = (r.x + r.width / 2.0, HEIGHT - (r.y + r.height / 2.0));
    app.on_mouse_move(x, y);
    app.on_mouse_down_clicks(x, y, MouseButton::Left, mods, 1);
    app.on_mouse_up(x, y, MouseButton::Left, mods);
    app.layout(Size::new(WIDTH, HEIGHT));
}

fn press_enter(app: &mut App) {
    app.on_key_down(Key::Enter, Modifiers::default());
    app.layout(Size::new(WIDTH, HEIGHT));
}

const CTRL: Modifiers = Modifiers {
    shift: false,
    ctrl: true,
    alt: false,
    meta: false,
};

/// Actions recording each activation, by name and how.
#[derive(Default)]
struct Recording {
    activated: RefCell<Vec<(String, Activation)>>,
}

impl BrowserActions for Recording {
    fn activate(&self, _state: &BrowserRef, entry: &Entry, how: Activation) -> bool {
        self.activated
            .borrow_mut()
            .push((entry.name().to_string(), how));
        true
    }
}

fn recording_app() -> (App, Rc<RefCell<BrowserState>>, Rc<Recording>) {
    let actions = Rc::new(Recording::default());
    let config = BrowserConfig::builder().actions(actions.clone()).build();
    let (app, state) = list_app(Box::new(home()), config);
    (app, state, actions)
}

#[test]
fn enter_opens_the_selected_item_through_the_apps_hook() {
    let (mut app, _, actions) = recording_app();
    click_row(&mut app, "Row Item b.txt", Modifiers::default());
    assert!(
        actions.activated.borrow().is_empty(),
        "a click only selects"
    );
    press_enter(&mut app);
    assert_eq!(
        *actions.activated.borrow(),
        [("b.txt".to_string(), Activation::Enter)]
    );
}

#[test]
fn enter_opens_the_selected_folder() {
    let (mut app, state, actions) = recording_app();
    click_row(
        &mut app,
        "Projects Row Item Collection",
        Modifiers::default(),
    );
    press_enter(&mut app);
    assert_eq!(state.borrow().path_names(), ["Home", "Projects"]);
    assert!(
        find(
            app.root(),
            "Brackets Row Item Collection",
            Point::new(0.0, 0.0)
        )
        .is_some(),
        "the list shows the opened folder"
    );
    assert!(
        actions.activated.borrow().is_empty(),
        "a folder is not the app's"
    );
}

#[test]
fn enter_on_several_rows_opens_every_selected_item_in_the_lists_order() {
    let (mut app, state, actions) = recording_app();
    click_row(&mut app, "Row Item c.txt", Modifiers::default());
    click_row(&mut app, "Notes Row Item Collection", CTRL);
    click_row(&mut app, "Row Item a.txt", CTRL);
    press_enter(&mut app);
    assert_eq!(
        *actions.activated.borrow(),
        [
            ("a.txt".to_string(), Activation::Enter),
            ("c.txt".to_string(), Activation::Enter),
        ]
    );
    assert_eq!(
        state.borrow().path_names(),
        ["Home"],
        "a folder among several selected rows stays closed"
    );
}

#[test]
fn enter_with_nothing_to_open_is_left_to_the_app() {
    let (mut app, state, actions) = recording_app();
    assert!(
        !BrowserState::activate_selection(&state),
        "nothing selected"
    );
    press_enter(&mut app);
    assert!(actions.activated.borrow().is_empty());
    // Several folders and no item: no one folder to open.
    click_row(
        &mut app,
        "Projects Row Item Collection",
        Modifiers::default(),
    );
    click_row(&mut app, "Notes Row Item Collection", CTRL);
    assert!(!BrowserState::activate_selection(&state));
    assert_eq!(state.borrow().path_names(), ["Home"]);
    assert!(actions.activated.borrow().is_empty());
}

#[test]
fn a_host_hears_enter_on_an_item_as_its_activation() {
    let options = BrowserOptions {
        double_click: DoubleClickTarget::Host,
        ..Default::default()
    };
    let config = BrowserConfig::builder().options(options).build();
    let (mut app, state) = list_app(Box::new(home()), config);
    click_row(&mut app, "Row Item a.txt", Modifiers::default());
    state.borrow_mut().take_item_events();
    assert!(BrowserState::activate_selection(&state));
    let events = state.borrow_mut().take_item_events();
    let seen: Vec<String> = events
        .iter()
        .map(|e| match e {
            ItemEvent::Clicked(entry) => format!("click {}", entry.name()),
            ItemEvent::Activated(entry) => format!("activate {}", entry.name()),
        })
        .collect();
    assert_eq!(seen, ["activate a.txt"]);
}
