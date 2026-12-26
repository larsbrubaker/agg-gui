//! The browser's right-click menus shown by an app's own menu host (`BrowserMenus`) and the
//! Delete key running an app's own Remove row, driven through agg-gui's `App` with real events on
//! `MemoryFolder`s: the list hands its selection's and its own menu, the tree its folder's menu,
//! to the host at the press (window coordinates, Y up) and opens nothing of its own; the rows the
//! host runs act as the browser's own menu's do (the tree's on the folder clicked); a host that
//! declines leaves the browser opening its own menu; and Delete or Backspace, in the list and in
//! the tree, run the app's command marked `as_remove` when it can run, and nothing when it can't.
//! A screen reader reads the browser's own open menus and runs their rows, and opens the
//! navigation bar's menus from their buttons.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use agg_gui::text::Font;
use agg_gui::{
    AccessAction, AccessExt, AccessPopup, AccessRole, AccessSnapshotNode, AccessTree, App, Key,
    Modifiers, MouseButton, Point, Rect, Size, Widget,
};
use agg_gui_file_browser::{
    ActionScope, BrowserAction, BrowserActions, BrowserCommand, BrowserConfig, BrowserIcon,
    BrowserIconButton, BrowserList, BrowserMenus, BrowserOptions, BrowserRef, BrowserState,
    BrowserTree, Builtins, DefaultLook, MenuScope, MenuSource, NavMenuButton, NavMenuRow,
    NavMenuRows, OverflowButton,
};
use agg_gui_files::MemoryFolder;

const WIDTH: f64 = 400.0;
const HEIGHT: f64 = 300.0;

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(agg_gui::fonts::NOTO_SANS_REGULAR).expect("bundled font loads"))
}

/// What ran: each run's command title and the selection it ran with.
type Ran = Rc<RefCell<Vec<String>>>;

/// An app whose menu is one selection row, "Erase", marked as the menus' Remove (enabled as
/// `erasable` says), then one folder row, "Tidy"; each records what it ran on.
struct EraseMenu {
    ran: Ran,
    erasable: bool,
}

/// `title` recording the selection of the browser `state` it runs in.
fn recording(title: &str, state: &BrowserRef, ran: &Ran) -> BrowserCommand {
    let (live, ran, name) = (state.live(), Rc::clone(ran), title.to_string());
    BrowserCommand::new(title, move || {
        let selected: Vec<String> = live.as_ref().map_or_else(Vec::new, |s| {
            s.borrow()
                .selected_entries()
                .iter()
                .map(|e| e.name().to_string())
                .collect()
        });
        ran.borrow_mut()
            .push(format!("{name} {}", selected.join(",")));
    })
}

impl BrowserActions for EraseMenu {
    fn menu(&self, state: &BrowserRef, _builtins: &Builtins) -> Vec<BrowserAction> {
        vec![
            BrowserAction::Command(
                recording("Erase", state, &self.ran)
                    .with_scope(ActionScope::Selection)
                    .enabled(self.erasable)
                    .as_remove(),
            ),
            BrowserAction::Command(
                recording("Tidy", state, &self.ran).with_scope(ActionScope::Folder),
            ),
        ]
    }
}

/// A menu host recording each menu it is offered; shows them when `shows`.
struct Host {
    offered: RefCell<Vec<(Vec<BrowserAction>, Point, MenuSource)>>,
    shows: bool,
}

impl BrowserMenus for Host {
    fn open(&self, rows: Vec<BrowserAction>, window_at: Point, source: MenuSource) -> bool {
        self.offered.borrow_mut().push((rows, window_at, source));
        self.shows
    }
}

impl Host {
    fn new(shows: bool) -> Rc<Self> {
        Rc::new(Self {
            offered: RefCell::new(Vec::new()),
            shows,
        })
    }

    /// The last menu offered: its row titles, where, and which.
    fn last(&self) -> (Vec<String>, Point, MenuSource) {
        let offered = self.offered.borrow();
        let (rows, at, source) = offered.last().expect("a menu was offered");
        (titles(rows), *at, *source)
    }

    /// Runs the last menu's row `title`.
    fn run(&self, title: &str) {
        let command = self
            .offered
            .borrow()
            .last()
            .and_then(|(rows, _, _)| {
                rows.iter().find_map(|row| match row {
                    BrowserAction::Command(c) if c.title() == title => Some(c.clone()),
                    _ => None,
                })
            })
            .unwrap_or_else(|| panic!("{title} was offered"));
        command.run();
    }
}

fn titles(rows: &[BrowserAction]) -> Vec<String> {
    rows.iter()
        .map(|row| match row {
            BrowserAction::Command(c) => c.title().to_string(),
            _ => String::new(),
        })
        .collect()
}

/// Home holding the folder Projects and the file a.txt.
fn home() -> MemoryFolder {
    let home = MemoryFolder::new("Home");
    home.add_folder("Projects").expect("Projects is free");
    home.add_file("a.txt", b"a".to_vec());
    home
}

/// A browser over [`home`] with the app's menu and `host`, showing `view` made from it.
fn browser_app(
    host: Option<Rc<Host>>,
    erasable: bool,
    view: impl FnOnce(&Rc<RefCell<BrowserState>>) -> Box<dyn Widget>,
) -> (App, Rc<RefCell<BrowserState>>, Ran) {
    agg_gui::set_device_scale(1.0);
    let ran: Ran = Rc::default();
    let mut builder = BrowserConfig::builder().actions(Rc::new(EraseMenu {
        ran: Rc::clone(&ran),
        erasable,
    }));
    if let Some(host) = host {
        builder = builder.menus(host);
    }
    let state = BrowserState::new(Box::new(home()), builder.build());
    let mut app = App::new(view(&state));
    app.layout(Size::new(WIDTH, HEIGHT));
    (app, state, ran)
}

fn list_view(state: &Rc<RefCell<BrowserState>>) -> Box<dyn Widget> {
    Box::new(BrowserList::new(state, font()))
}

fn tree_view(state: &Rc<RefCell<BrowserState>>) -> Box<dyn Widget> {
    Box::new(BrowserTree::for_state(state, font()))
}

fn find_path<'a>(
    widget: &'a dyn Widget,
    pred: &dyn Fn(&dyn Widget) -> bool,
    origin: Point,
) -> Option<(&'a dyn Widget, Rect)> {
    let b = widget.bounds();
    let here = Point::new(origin.x + b.x, origin.y + b.y);
    if pred(widget) {
        return Some((widget, Rect::new(here.x, here.y, b.width, b.height)));
    }
    widget
        .children()
        .iter()
        .find_map(|child| find_path(child.as_ref(), pred, here))
}

/// The centre of the widget named `id`, in root coordinates (Y up).
fn centre_of(app: &App, id: &str) -> Point {
    let (_, r) = find_path(app.root(), &|w| w.id() == Some(id), Point::new(0.0, 0.0))
        .unwrap_or_else(|| panic!("{id} shows"));
    Point::new(r.x + r.width / 2.0, r.y + r.height / 2.0)
}

fn of_type<'a, T: 'static>(app: &'a App, type_name: &str) -> &'a T {
    find_path(
        app.root(),
        &|w| w.type_name() == type_name,
        Point::new(0.0, 0.0),
    )
    .and_then(|(w, _)| w.as_any())
    .and_then(|any| any.downcast_ref::<T>())
    .unwrap_or_else(|| panic!("no {type_name}"))
}

/// A press and release at `at` (root coordinates, Y up), then a layout.
fn click_at(app: &mut App, at: Point, button: MouseButton) {
    let y = HEIGHT - at.y;
    app.on_mouse_move(at.x, y);
    app.on_mouse_down_clicks(at.x, y, button, Modifiers::default(), 1);
    app.on_mouse_up(at.x, y, button, Modifiers::default());
    app.layout(Size::new(WIDTH, HEIGHT));
}

fn key(app: &mut App, key: Key) {
    app.on_key_down(key, Modifiers::default());
    app.layout(Size::new(WIDTH, HEIGHT));
}

fn near(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() < 0.5 && (a.y - b.y).abs() < 0.5
}

#[test]
fn the_lists_menus_go_to_the_apps_host_at_the_press_and_run_as_the_lists_own() {
    let host = Host::new(true);
    let (mut app, _state, ran) = browser_app(Some(Rc::clone(&host)), true, list_view);

    let at = centre_of(&app, "Row Item a.txt");
    click_at(&mut app, at, MouseButton::Right);
    let (rows, window_at, source) = host.last();
    assert_eq!(rows, ["Erase"], "the selection's menu");
    assert_eq!(source, MenuSource::List(MenuScope::Selection));
    assert!(near(window_at, at), "{window_at:?} is the press {at:?}");
    let list: &BrowserList = of_type(&app, "BrowserList");
    assert!(!list.menu_is_open(), "the list opens nothing of its own");
    host.run("Erase");
    assert_eq!(*ran.borrow(), ["Erase a.txt"]);

    key(&mut app, Key::Escape);
    let empty = Point::new(200.0, 5.0);
    click_at(&mut app, empty, MouseButton::Right);
    let (rows, window_at, source) = host.last();
    assert_eq!(rows, ["Tidy"], "the list's own menu");
    assert_eq!(source, MenuSource::List(MenuScope::Folder));
    assert!(
        near(window_at, empty),
        "{window_at:?} is the press {empty:?}"
    );
}

#[test]
fn the_trees_menu_goes_to_the_apps_host_and_its_rows_act_on_the_folder_clicked() {
    let host = Host::new(true);
    let (mut app, state, ran) = browser_app(Some(Rc::clone(&host)), true, tree_view);
    let at = centre_of(&app, "Projects Tree Node");
    click_at(&mut app, at, MouseButton::Right);
    let (rows, window_at, source) = host.last();
    assert_eq!(rows, ["Erase"]);
    assert_eq!(source, MenuSource::Tree);
    assert!(near(window_at, at), "{window_at:?} is the press {at:?}");
    let tree: &BrowserTree = of_type(&app, "TreeView");
    assert!(!tree.menu_is_open(), "the tree opens nothing of its own");

    // The list's selection is something else when the host runs the row.
    let a = state
        .borrow()
        .entries()
        .iter()
        .position(|e| e.name() == "a.txt");
    state.borrow_mut().go_to(0);
    if let Some(a) = a {
        BrowserState::click(&state, a, Modifiers::default());
    }
    host.run("Erase");
    assert_eq!(*ran.borrow(), ["Erase Projects"]);
    assert!(state.borrow().temporary_selection().is_none());
}

#[test]
fn a_host_that_declines_leaves_the_browser_opening_its_own_menu() {
    let host = Host::new(false);
    let (mut app, _state, _ran) = browser_app(Some(Rc::clone(&host)), true, list_view);
    let at = centre_of(&app, "Row Item a.txt");
    click_at(&mut app, at, MouseButton::Right);
    assert_eq!(host.last().0, ["Erase"], "offered first");
    let list: &BrowserList = of_type(&app, "BrowserList");
    assert!(list.menu_is_open());
    assert_eq!(list.menu_rows(), [("Erase".to_string(), true)]);
}

#[test]
fn the_delete_key_runs_the_apps_own_remove_row_in_the_list_and_the_tree() {
    let (mut app, _state, ran) = browser_app(None, true, list_view);
    let at = centre_of(&app, "Row Item a.txt");
    click_at(&mut app, at, MouseButton::Left);
    key(&mut app, Key::Delete);
    assert_eq!(*ran.borrow(), ["Erase a.txt"]);

    let (mut app, _state, ran) = browser_app(None, true, tree_view);
    let at = centre_of(&app, "Projects Tree Node");
    click_at(&mut app, at, MouseButton::Left);
    key(&mut app, Key::Backspace);
    assert_eq!(*ran.borrow(), ["Erase Projects"]);
}

#[test]
fn the_delete_key_runs_nothing_when_the_remove_row_cannot_run() {
    let (mut app, state, ran) = browser_app(None, false, list_view);
    let at = centre_of(&app, "Row Item a.txt");
    click_at(&mut app, at, MouseButton::Left);
    key(&mut app, Key::Delete);
    assert!(ran.borrow().is_empty());
    assert_eq!(state.borrow().entries().len(), 2, "nothing removed");
}

/// The names of the rows in the open menu a screen reader is told of; clicks the first.
fn read_menu_and_click(app: &mut App) -> Vec<String> {
    let mut tree = AccessTree::new();
    let nodes = tree.update(app, "Files").nodes;
    let is_row = |role| role == AccessRole::MenuItem;
    let rows: Vec<_> = nodes.iter().filter(|n| is_row(n.node.role)).collect();
    let names = rows.iter().filter_map(|n| n.node.name.clone()).collect();
    if let Some(first) = rows.first() {
        assert!(tree.perform(app, first.id, &AccessAction::Click));
        app.layout(Size::new(WIDTH, HEIGHT));
    }
    names
}

#[test]
fn a_screen_reader_reads_the_open_menu_and_runs_its_row() {
    let (mut app, _state, ran) = browser_app(None, true, list_view);
    assert!(read_menu_and_click(&mut app).is_empty(), "none is open");
    let at = centre_of(&app, "Row Item a.txt");
    click_at(&mut app, at, MouseButton::Right);
    assert_eq!(read_menu_and_click(&mut app), ["Erase"]);
    assert_eq!(*ran.borrow(), ["Erase a.txt"]);
    let list: &BrowserList = of_type(&app, "BrowserList");
    assert!(!list.menu_is_open());

    let (mut app, _state, ran) = browser_app(None, true, tree_view);
    let at = centre_of(&app, "Projects Tree Node");
    click_at(&mut app, at, MouseButton::Right);
    assert_eq!(read_menu_and_click(&mut app), ["Erase"]);
    assert_eq!(*ran.borrow(), ["Erase Projects"]);
}

/// The one node called `name` a screen reader is told of.
fn node_named(tree: &AccessTree, name: &str) -> AccessSnapshotNode {
    let nodes = tree.full().expect("updated").nodes;
    let mut found = nodes
        .into_iter()
        .filter(|n| n.node.name.as_deref() == Some(name));
    let node = found.next().unwrap_or_else(|| panic!("no {name}"));
    assert!(found.next().is_none(), "one {name}");
    node
}

/// Opens and closes the menu of the button called `name` by each action that does, ending with
/// it open, then clicks its row `row`. In between, real clicks open and close it as ever.
fn work_menu_button(app: &mut App, name: &str, row: &str) {
    let mut tree = AccessTree::new();
    let mut ask = |app: &mut App, name: &str, action: AccessAction| {
        tree.update(app, "Files");
        let button = node_named(&tree, name);
        let done = tree.perform(app, button.id, &action);
        app.layout(Size::new(WIDTH, HEIGHT));
        tree.update(app, "Files");
        let rows = tree.full().expect("updated").nodes;
        let open = rows.iter().any(|n| n.node.role == AccessRole::Menu);
        (button, done, open)
    };
    use AccessAction::{Click, Collapse, Expand};
    for (action, was_open, done) in [
        (Collapse, false, false),
        (Click, false, true),
        (Click, true, true),
        (Expand, false, true),
        (Expand, true, false),
        (Collapse, true, true),
        (Click, false, true),
    ] {
        let (button, did, open) = ask(app, name, action.clone());
        assert_eq!(button.node.role, AccessRole::Button);
        assert_eq!(button.node.popup, Some(AccessPopup::Menu));
        assert_eq!(button.node.expanded, Some(was_open), "before {action:?}");
        assert_eq!((did, open), (done, was_open != done), "{action:?}");
    }
    // The menu is open. The button is the whole window; this is beside the menu.
    let beside = Point::new(350.0, 250.0);
    let is_open = |app: &App| app.root().has_active_modal();
    for (from, to) in [(true, false), (false, true)] {
        assert_eq!(is_open(app), from);
        click_at(app, beside, MouseButton::Left);
        assert_eq!(is_open(app), to, "a real click");
    }
    let (_, done, open) = ask(app, name, Collapse);
    assert!(done && !open);
    click_at(app, beside, MouseButton::Left);
    assert!(is_open(app), "a real click right after the menu was closed");
    let (_, done, open) = ask(app, row, Click);
    assert!(done && !open, "{row} ran and the menu closed");
    click_at(app, beside, MouseButton::Left);
    assert!(is_open(app), "a real click right after a row was picked");
}

#[test]
fn a_screen_reader_opens_a_navigation_buttons_menu_and_picks_a_row() {
    let picked = Rc::new(Cell::new(0));
    let button = |enabled: bool| {
        let run = Rc::clone(&picked);
        let rows: NavMenuRows = Rc::new(move || {
            let run = Rc::clone(&run);
            vec![NavMenuRow::Check {
                title: "Name".into(),
                checked: false,
                run: Rc::new(move || run.set(run.get() + 1)),
            }]
        });
        let look = Rc::new(DefaultLook::default());
        let face = BrowserIconButton::new(look, BrowserIcon::Sort, 32.0).with_enabled(enabled);
        NavMenuButton::new(face, "Sort Button", "Sorting", rows, (font(), 13.0))
    };
    let mut app = App::new(Box::new(button(true)));
    app.layout(Size::new(WIDTH, HEIGHT));
    work_menu_button(&mut app, "Sorting", "Name");
    assert_eq!(picked.get(), 1);

    let mut app = App::new(Box::new(button(false)));
    app.layout(Size::new(WIDTH, HEIGHT));
    let mut tree = AccessTree::new();
    tree.update(&app, "Files");
    let greyed = node_named(&tree, "Sorting");
    assert!(greyed.node.disabled);
    assert!(!tree.perform(&mut app, greyed.id, &AccessAction::Click));
}

#[test]
fn a_screen_reader_opens_the_overflow_menu_and_picks_a_row() {
    let (mut app, state, ran) = browser_app(None, true, |state| {
        Box::new(OverflowButton::new(state, font()))
    });
    work_menu_button(&mut app, "More", "Tidy");
    let id = state.borrow().config().look.names().overflow_menu.clone();
    assert_eq!(app.root().id(), Some(id.as_str()), "found by its id still");
    assert_eq!(*ran.borrow(), ["Tidy "]);

    let named = |state: &Rc<RefCell<BrowserState>>| -> Box<dyn Widget> {
        Box::new(OverflowButton::new(state, font()).with_access_name("File"))
    };
    let (app, _state, _ran) = browser_app(None, true, named);
    let mut tree = AccessTree::new();
    tree.update(&app, "Files");
    node_named(&tree, "File");
}

#[test]
fn a_list_that_takes_no_keys_is_the_same_group_while_its_menu_is_open() {
    let options = BrowserOptions {
        list_takes_keys: false,
        ..BrowserOptions::default()
    };
    let config = BrowserConfig::builder()
        .options(options)
        .actions(Rc::new(EraseMenu {
            ran: Rc::default(),
            erasable: true,
        }))
        .build();
    let state = BrowserState::new(Box::new(home()), config);
    let mut app = App::new(Box::new(BrowserList::new(&state, font())));
    app.layout(Size::new(WIDTH, HEIGHT));
    let mut tree = AccessTree::new();
    let group = |tree: &mut AccessTree, app: &App| {
        tree.update(app, "Files");
        let nodes = tree.full().expect("updated").nodes;
        let menu = nodes.iter().any(|n| n.node.role == AccessRole::Menu);
        assert_eq!(nodes[1].node.role, AccessRole::Group);
        (nodes[1].id, menu)
    };
    let (id, open) = group(&mut tree, &app);
    assert!(!open);
    let at = centre_of(&app, "Row Item a.txt");
    click_at(&mut app, at, MouseButton::Right);
    assert_eq!(group(&mut tree, &app), (id, true));
}
