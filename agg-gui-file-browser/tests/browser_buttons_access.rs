//! What a screen reader finds in the bar of a whole `FileBrowser` and does with it, through
//! agg-gui's `App` and `AccessTree`: every button and folder link once, called by its words and
//! not by its automation id; the up button and the breadcrumb links move the browser, which
//! rebuilds its bar as they act; Undo, Redo and the search box's clear button run as a click runs
//! them; and a greyed button declines.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use agg_gui::text::Font;
use agg_gui::{
    AccessAction, AccessExt, AccessRole, AccessSnapshotNode, AccessTree, App, Color, Key,
    Modifiers, MouseButton, Size,
};
use agg_gui_file_browser::{
    BrowserConfig, BrowserIcon, BrowserIconButton, BrowserState, DefaultLook, FileBrowser,
    LinkLabel,
};
use agg_gui_files::{HistoryStep, MemoryFolder, StepDone, StepOutcome};

const SIZE: Size = Size {
    width: 900.0,
    height: 400.0,
};

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(agg_gui::fonts::NOTO_SANS_REGULAR).expect("bundled font loads"))
}

/// A browser and the shell's tree of it.
struct Screen {
    app: App,
    tree: AccessTree,
}

impl Screen {
    fn new(root: Box<dyn agg_gui::Widget>) -> Self {
        agg_gui::set_device_scale(1.0);
        let mut screen = Self {
            app: App::new(root),
            tree: AccessTree::new(),
        };
        screen.frame();
        screen
    }

    fn frame(&mut self) {
        self.app.layout(SIZE);
        self.tree.update(&self.app, "Files");
    }

    /// The nodes with `role`, in reading order.
    fn all(&self, role: AccessRole) -> Vec<AccessSnapshotNode> {
        let nodes = self.tree.full().expect("updated").nodes;
        nodes.into_iter().filter(|n| n.node.role == role).collect()
    }

    fn names(&self, role: AccessRole) -> Vec<String> {
        let name = |n: AccessSnapshotNode| n.node.name.unwrap_or_else(|| "-".to_string());
        self.all(role).into_iter().map(name).collect()
    }

    /// The one node with `role` whose name starts with `name`.
    fn one(&self, role: AccessRole, name: &str) -> AccessSnapshotNode {
        let starts = |n: &AccessSnapshotNode| {
            let called = n.node.name.as_deref();
            called.is_some_and(|called| called.starts_with(name))
        };
        let mut found: Vec<_> = self.all(role).into_iter().filter(starts).collect();
        assert_eq!(found.len(), 1, "one {role:?} {name}: {found:?}");
        found.remove(0)
    }

    /// Clicks the one node with `role` called `name`; answers whether it was done.
    fn click(&mut self, role: AccessRole, name: &str) -> bool {
        let id = self.one(role, name).id;
        let done = self.tree.perform(&mut self.app, id, &AccessAction::Click);
        self.frame();
        done
    }
}

/// A browser of Home, showing Brackets in Projects.
fn browser() -> (Screen, Rc<RefCell<BrowserState>>) {
    let home = MemoryFolder::new("Home");
    let projects = home.add_folder("Projects").expect("free");
    projects.add_folder("Brackets").expect("free");
    let state = BrowserState::new(Box::new(home), BrowserConfig::default());
    for name in ["Projects", "Brackets"] {
        let folders = state
            .borrow()
            .active_container()
            .expect("shown")
            .child_containers();
        let link = folders.iter().find(|l| l.name() == name);
        let link = link.expect("listed");
        state.borrow_mut().open(link.as_ref());
    }
    let screen = Screen::new(Box::new(FileBrowser::new(&state, font())));
    (screen, state)
}

#[test]
fn every_button_and_folder_link_is_there_once() {
    let (screen, _state) = browser();
    assert_eq!(
        screen.names(AccessRole::Link),
        ["Home", "Projects", "Brackets"]
    );
    let buttons = screen.names(AccessRole::Button);
    let starts = [
        "Click to go back",
        "Clear",
        "Undo",
        "Redo",
        "View Settings",
        "Sorting",
        "More",
    ];
    assert_eq!(buttons.len(), starts.len(), "{buttons:?}");
    for (button, start) in buttons.iter().zip(starts) {
        assert!(button.starts_with(start), "{button} is {start}");
    }
}

#[test]
fn the_up_button_and_a_folder_link_go_there() {
    let (mut screen, state) = browser();
    assert!(screen.click(AccessRole::Button, "Click to go back"));
    assert_eq!(state.borrow().path_names(), ["Home", "Projects"]);
    assert_eq!(screen.names(AccessRole::Link), ["Home", "Projects"]);
    assert!(screen.click(AccessRole::Link, "Home"));
    assert_eq!(state.borrow().path_names(), ["Home"]);
    assert_eq!(screen.names(AccessRole::Link), ["Home"]);
    // Nothing is above the root.
    let up = screen.one(AccessRole::Button, "Click to go back");
    assert!(up.node.disabled);
    assert!(!screen.click(AccessRole::Button, "Click to go back"));
    assert_eq!(state.borrow().path_names(), ["Home"]);
}

/// A step that logs each undo and redo and finishes at once.
struct Logged(Rc<RefCell<Vec<&'static str>>>);

impl Logged {
    fn finish(self: Box<Self>, what: &'static str, done: StepDone) {
        self.0.borrow_mut().push(what);
        done(StepOutcome {
            kept: Some(self),
            failures: Vec::new(),
        });
    }
}

impl HistoryStep for Logged {
    fn description(&self) -> String {
        "Moved gear.stl".to_string()
    }
    fn undo(self: Box<Self>, done: StepDone) {
        self.finish("undo", done);
    }
    fn redo(self: Box<Self>, done: StepDone) {
        self.finish("redo", done);
    }
}

#[test]
fn undo_and_redo_run_and_decline_while_greyed() {
    let (mut screen, state) = browser();
    assert!(screen.one(AccessRole::Button, "Undo").node.disabled);
    assert!(!screen.click(AccessRole::Button, "Undo"));
    let log = Rc::default();
    let step = Box::new(Logged(Rc::clone(&log)));
    state.borrow().history().record(step);
    screen.frame();
    assert!(screen.click(AccessRole::Button, "Undo - Moved gear.stl"));
    assert_eq!(*log.borrow(), ["undo"]);
    assert!(!screen.click(AccessRole::Button, "Undo"));
    assert!(screen.click(AccessRole::Button, "Redo - Moved gear.stl"));
    assert_eq!(*log.borrow(), ["undo", "redo"]);
}

#[test]
fn the_search_box_has_a_name() {
    let (screen, _state) = browser();
    assert_eq!(screen.names(AccessRole::TextInput), ["Search"]);
}

#[test]
fn the_search_boxs_clear_button_blanks_it() {
    let (mut screen, _state) = browser();
    // A press in the field, just left of the clear button; node bounds are the window's, Y down.
    let clear = screen.one(AccessRole::Button, "Clear").bounds;
    let (x, y) = (clear.x - 40.0, clear.y + clear.height / 2.0);
    let (left, mods) = (MouseButton::Left, Modifiers::default());
    screen.app.on_mouse_move(x, y);
    screen.app.on_mouse_down(x, y, left, mods);
    screen.app.on_mouse_up(x, y, left, mods);
    screen.app.on_key_down(Key::Char('g'), mods);
    screen.frame();
    let typed = |screen: &Screen| search_text(screen.app.root()).expect("a search box");
    assert_eq!(typed(&screen), "g");
    assert!(screen.click(AccessRole::Button, "Clear"));
    assert_eq!(typed(&screen), "");
}

/// What the search box under `widget` holds.
fn search_text(widget: &dyn agg_gui::Widget) -> Option<String> {
    let as_box = widget
        .as_any()
        .and_then(|any| any.downcast_ref::<agg_gui_file_browser::SearchBox>());
    match as_box {
        Some(found) => Some(found.text()),
        None => widget
            .children()
            .iter()
            .find_map(|child| search_text(child.as_ref())),
    }
}

/// An app's own name goes before the tooltip and the link's text; without an action a button has
/// no click to do.
#[test]
fn an_apps_name_wins() {
    let look = Rc::new(DefaultLook::default());
    let button = BrowserIconButton::new(look, BrowserIcon::Up, 32.0)
        .with_tooltip_text("Click to go back")
        .with_access_name("Up one folder");
    let mut screen = Screen::new(Box::new(button));
    assert_eq!(screen.names(AccessRole::Button), ["Up one folder"]);
    assert!(!screen.click(AccessRole::Button, "Up"));

    let clicks = Rc::new(RefCell::new(0));
    let clicked = Rc::clone(&clicks);
    let link = LinkLabel::new("id", "Home", font(), 12.0, Color::black(), move || {
        *clicked.borrow_mut() += 1
    });
    let mut screen = Screen::new(Box::new(link.with_access_name("Go to Home")));
    assert_eq!(screen.names(AccessRole::Link), ["Go to Home"]);
    assert!(screen.click(AccessRole::Link, "Go to Home"));
    assert_eq!(*clicks.borrow(), 1);
}
