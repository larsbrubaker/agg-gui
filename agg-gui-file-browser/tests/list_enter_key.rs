//! Enter on the list (`BrowserList` over a `MemoryFolder`, driven through agg-gui's `App` with
//! real pointer and key events) opens what is selected as a double click on it would: an item
//! through the app's hook (as `Activation::Enter`), a folder by opening it; with several rows
//! selected every selected item, in the list's order, the folders among them left (one list shows
//! one folder); and with nothing selected Enter is left to the app (`activate_selection` answers
//! false), so a dialog's own Enter still reaches it. A host that sets a limit
//! (`BrowserOptions::open_many`) is asked through its dialogs before Enter opens more items than
//! that: Open opens them all in the list's order, Cancel opens none and keeps the selection.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use agg_gui::text::Font;
use agg_gui::{App, Key, Modifiers, MouseButton, Point, Rect, Size, Widget};
use agg_gui_file_browser::{
    Activation, BrowserActions, BrowserConfig, BrowserDialogs, BrowserEntry, BrowserList,
    BrowserOptions, BrowserRef, BrowserState, Confirmation, DialogKind, DoubleClickTarget, Entry,
    ItemEvent, OpenMany, ViewMode,
};
use agg_gui_files::{Folder, MemoryFolder, WritableFolder};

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

/// The keys that reach the app past the list (the list left them, `EventResult::Ignored`).
fn keys_left_to_the_app(app: &mut App) -> Rc<RefCell<Vec<(Key, Modifiers)>>> {
    let left = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&left);
    app.set_global_key_handler(move |key, mods| {
        record.borrow_mut().push((key, mods));
        false
    });
    left
}

#[test]
fn enter_with_nothing_to_open_is_left_to_the_app() {
    let (mut app, state, actions) = recording_app();
    let left = keys_left_to_the_app(&mut app);
    // A press on the empty space below the rows gives the list the keyboard, selecting nothing.
    let (x, y) = (200.0, HEIGHT - 10.0);
    app.on_mouse_move(x, y);
    app.on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
    app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
    assert!(state.borrow().selected_entries().is_empty());
    assert!(
        !BrowserState::activate_selection(&state),
        "nothing selected"
    );
    press_enter(&mut app);
    assert_eq!(*left.borrow(), [(Key::Enter, Modifiers::default())]);
    assert!(actions.activated.borrow().is_empty());
    // Several folders and no item: no one folder to open.
    click_row(
        &mut app,
        "Projects Row Item Collection",
        Modifiers::default(),
    );
    click_row(&mut app, "Notes Row Item Collection", CTRL);
    left.borrow_mut().clear();
    press_enter(&mut app);
    assert_eq!(left.borrow().len(), 1, "Enter on only folders is the app's");
    assert!(!BrowserState::activate_selection(&state));
    assert_eq!(state.borrow().path_names(), ["Home"]);
    assert!(actions.activated.borrow().is_empty());
}

#[test]
fn enter_with_control_command_or_alt_is_left_to_the_app() {
    let (mut app, _, actions) = recording_app();
    let left = keys_left_to_the_app(&mut app);
    click_row(&mut app, "Row Item a.txt", Modifiers::default());
    let alt = Modifiers {
        alt: true,
        ..Modifiers::default()
    };
    let meta = Modifiers {
        meta: true,
        ..Modifiers::default()
    };
    for mods in [CTRL, meta, alt] {
        app.on_key_down(Key::Enter, mods);
    }
    assert_eq!(
        *left.borrow(),
        [(Key::Enter, CTRL), (Key::Enter, meta), (Key::Enter, alt)]
    );
    assert!(actions.activated.borrow().is_empty());
    // A plain Enter is the list's.
    press_enter(&mut app);
    assert_eq!(left.borrow().len(), 3);
    assert_eq!(
        *actions.activated.borrow(),
        [("a.txt".to_string(), Activation::Enter)]
    );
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

/// A folder of `count` files, f01.txt onwards.
fn many(count: usize) -> MemoryFolder {
    let folder = MemoryFolder::new("Many");
    for i in 1..=count {
        folder.add_file(&format!("f{i:02}.txt"), b"f".to_vec());
    }
    folder
}

/// How a dialog answers a question: whether the user confirmed it.
type Answer = Box<dyn FnOnce(bool)>;

/// Dialogs that keep each question asked and its answer, for the test to give.
#[derive(Default)]
struct Asking {
    asked: RefCell<Vec<Confirmation>>,
    answer: RefCell<Option<Answer>>,
}

impl BrowserDialogs for Asking {
    fn offers(&self, kind: DialogKind) -> bool {
        kind == DialogKind::Confirm
    }
    fn confirm(&self, question: Confirmation, answer: Box<dyn FnOnce(bool)>) {
        self.asked.borrow_mut().push(question);
        *self.answer.borrow_mut() = Some(answer);
    }
}

/// A list of `count` files, every one selected, whose Enter asks before opening more than
/// `above` (no limit for `None`), with its recorded activations and dialogs.
fn many_selected(
    count: usize,
    above: Option<usize>,
) -> (App, Rc<RefCell<BrowserState>>, Rc<Recording>, Rc<Asking>) {
    let actions = Rc::new(Recording::default());
    let dialogs = Rc::new(Asking::default());
    let options = BrowserOptions {
        open_many: above.map(OpenMany::new),
        ..Default::default()
    };
    let config = BrowserConfig::builder()
        .actions(actions.clone())
        .dialogs(dialogs.clone())
        .options(options)
        .build();
    let folder = many(count);
    let (mut app, state) = list_app(Box::new(folder.clone()), config);
    // The test's own hold on the folder, to change it behind the list.
    state.borrow_mut().set_app_slot(folder);
    click_row(&mut app, "Row Item f01.txt", Modifiers::default());
    app.on_key_down(Key::Char('a'), CTRL);
    assert_eq!(state.borrow().selected_entries().len(), count);
    (app, state, actions, dialogs)
}

fn names(count: usize) -> Vec<(String, Activation)> {
    (1..=count)
        .map(|i| (format!("f{i:02}.txt"), Activation::Enter))
        .collect()
}

#[test]
fn enter_opens_up_to_the_limit_without_asking() {
    let (mut app, _, actions, dialogs) = many_selected(10, Some(10));
    press_enter(&mut app);
    assert!(dialogs.asked.borrow().is_empty());
    assert_eq!(*actions.activated.borrow(), names(10));
}

#[test]
fn enter_above_the_limit_asks_and_open_opens_them_all_in_the_lists_order() {
    let (mut app, _, actions, dialogs) = many_selected(11, Some(10));
    press_enter(&mut app);
    assert_eq!(dialogs.asked.borrow().len(), 1);
    let question = dialogs.asked.borrow()[0].clone();
    assert_eq!(question.message, "Open 11 items?");
    assert_eq!(question.confirm_label, "Open");
    assert!(
        actions.activated.borrow().is_empty(),
        "nothing opens before the answer"
    );
    let answer = dialogs
        .answer
        .borrow_mut()
        .take()
        .expect("an answer to give");
    answer(true);
    assert_eq!(*actions.activated.borrow(), names(11));
}

#[test]
fn cancel_opens_nothing_and_keeps_the_selection() {
    let (mut app, state, actions, dialogs) = many_selected(11, Some(10));
    press_enter(&mut app);
    let answer = dialogs
        .answer
        .borrow_mut()
        .take()
        .expect("an answer to give");
    answer(false);
    assert!(actions.activated.borrow().is_empty());
    assert_eq!(state.borrow().selected_entries().len(), 11);
}

#[test]
fn open_opens_only_the_items_the_list_still_shows() {
    let (mut app, state, actions, dialogs) = many_selected(11, Some(10));
    press_enter(&mut app);
    // While the question is open, f03.txt is removed and the folder listed again.
    let gone = state
        .borrow()
        .entries()
        .into_iter()
        .find_map(|e| match e {
            BrowserEntry::Item(item) if item.name() == "f03.txt" => Some(item),
            _ => None,
        })
        .expect("f03.txt is listed");
    let mut folder = state
        .borrow()
        .app_slot::<MemoryFolder>()
        .cloned()
        .expect("the folder");
    folder.remove(&[gone]).expect("f03.txt removed");
    state.borrow_mut().relist();
    app.layout(Size::new(WIDTH, HEIGHT));
    let answer = dialogs
        .answer
        .borrow_mut()
        .take()
        .expect("an answer to give");
    answer(true);
    let mut expected = names(11);
    expected.remove(2);
    assert_eq!(*actions.activated.borrow(), expected);
}

#[test]
fn the_hosts_own_question_names_the_count() {
    let actions = Rc::new(Recording::default());
    let dialogs = Rc::new(Asking::default());
    let question =
        |count: usize| Confirmation::new("Open Designs?", format!("Open {count} designs?"), "Open");
    let options = BrowserOptions {
        open_many: Some(OpenMany::new(10).with_question(Rc::new(question))),
        ..Default::default()
    };
    let config = BrowserConfig::builder()
        .actions(actions.clone())
        .dialogs(dialogs.clone())
        .options(options)
        .build();
    let (mut app, _) = list_app(Box::new(many(37)), config);
    click_row(&mut app, "Row Item f01.txt", Modifiers::default());
    app.on_key_down(Key::Char('a'), CTRL);
    press_enter(&mut app);
    assert_eq!(dialogs.asked.borrow()[0].message, "Open 37 designs?");
}

#[test]
fn without_a_limit_enter_opens_every_selected_item_without_asking() {
    let (mut app, _, actions, dialogs) = many_selected(11, None);
    press_enter(&mut app);
    assert!(dialogs.asked.borrow().is_empty());
    assert_eq!(*actions.activated.borrow(), names(11));
}
