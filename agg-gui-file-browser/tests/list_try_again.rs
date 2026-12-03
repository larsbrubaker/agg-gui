//! A folder that could not be listed (`ListingFailure::Other`) offers Try Again under its message
//! (`BrowserList` driven through agg-gui's `App` with real pointer events): pressing it lists the
//! folder again and the list shows what came of it. Try Again shows only where listing again can
//! help: never while loading (even with the last listing's failure still standing), never for a
//! refusal of the sign-in (that has Sign In), never for a folder the server says is not
//! available, never for a message that is not a failure. A look can make the button its own, as
//! it can Sign In; and a list too short for the text over the button puts the button beside the
//! text.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use agg_gui::text::Font;
use agg_gui::{App, Modifiers, MouseButton, Point, Rect, Size, Widget};
use agg_gui_file_browser::{BrowserConfig, BrowserState, ViewMode};
use agg_gui_files::{Folder, FolderLink, Item, ListingFailure, MemoryFolder, MessageItem};

const WIDTH: f64 = 400.0;
const HEIGHT: f64 = 300.0;
const MESSAGE: &str = "Library Folder Message";
const TRY_AGAIN: &str = "Library Folder Try Again Button";

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(agg_gui::fonts::NOTO_SANS_REGULAR).expect("bundled font loads"))
}

/// A folder listing only `message` (refused for `failure`) until it has been loaded `fails`
/// times, then listing `files` (one file, a.txt) with no failure; it counts its loads.
struct FlakyFolder {
    message: Rc<dyn Item>,
    files: MemoryFolder,
    failure: Option<ListingFailure>,
    fails: u32,
    loads: Rc<Cell<u32>>,
}

impl FlakyFolder {
    fn failing(&self) -> bool {
        self.loads.get() <= self.fails
    }
}

impl Folder for FlakyFolder {
    fn id(&self) -> &str {
        "cloud"
    }
    fn name(&self) -> &str {
        "Cloud"
    }
    fn is_protected(&self) -> bool {
        true
    }
    fn child_containers(&self) -> Vec<Rc<dyn FolderLink>> {
        Vec::new()
    }
    fn items(&self) -> Vec<Rc<dyn Item>> {
        match self.failing() {
            true => vec![Rc::clone(&self.message)],
            false => self.files.items(),
        }
    }
    fn load(&mut self) {
        self.loads.set(self.loads.get() + 1);
    }
    fn listing_failure(&self) -> Option<ListingFailure> {
        self.failure.filter(|_| self.failing())
    }
}

/// An app showing, `width` by `height`, the list of a browser at a folder listing `text` refused
/// for `failure` on its first load, and its load count.
fn flaky_app(
    text: &str,
    failure: Option<ListingFailure>,
    config: BrowserConfig,
    (width, height): (f64, f64),
) -> (App, Rc<RefCell<BrowserState>>, Rc<Cell<u32>>) {
    agg_gui::set_device_scale(1.0);
    let loads = Rc::new(Cell::new(0));
    let mut files = MemoryFolder::new("Cloud");
    files.add_file("a.txt", b"a".to_vec());
    files.load();
    let folder = FlakyFolder {
        message: Rc::new(MessageItem::new(text)),
        files,
        failure,
        fails: 1,
        loads: Rc::clone(&loads),
    };
    let state = BrowserState::new(Box::new(folder), config);
    state.borrow_mut().set_view_mode(ViewMode::Rows);
    let mut app = App::new(Box::new(agg_gui_file_browser::BrowserList::new(
        &state,
        font(),
    )));
    app.layout(Size::new(width, height));
    (app, state, loads)
}

/// The widget named `id` and its rectangle in the root's coordinates (Y up).
fn find<'a>(widget: &'a dyn Widget, id: &str, origin: Point) -> Option<(&'a dyn Widget, Rect)> {
    let b = widget.bounds();
    let here = Point::new(origin.x + b.x, origin.y + b.y);
    if widget.id() == Some(id) {
        return Some((widget, Rect::new(here.x, here.y, b.width, b.height)));
    }
    widget
        .children()
        .iter()
        .find_map(|child| find(child.as_ref(), id, here))
}

fn rect_of(app: &App, id: &str) -> Rect {
    find(app.root(), id, Point::new(0.0, 0.0))
        .unwrap_or_else(|| panic!("no widget named {id}"))
        .1
}

fn has(app: &App, id: &str) -> bool {
    find(app.root(), id, Point::new(0.0, 0.0)).is_some()
}

fn property(app: &App, id: &str, key: &str) -> String {
    let (widget, _) =
        find(app.root(), id, Point::new(0.0, 0.0)).unwrap_or_else(|| panic!("no {id}"));
    widget
        .properties()
        .into_iter()
        .find(|(k, _)| *k == key)
        .unwrap_or_else(|| panic!("{id} has no {key}"))
        .1
}

/// A click on the centre of `r` (root coordinates, Y up) in an app `height` tall, then a layout.
fn click(app: &mut App, r: Rect, (width, height): (f64, f64)) {
    let (x, y) = (r.x + r.width / 2.0, height - (r.y + r.height / 2.0));
    app.on_mouse_move(x, y);
    app.on_mouse_down_clicks(x, y, MouseButton::Left, Modifiers::default(), 1);
    app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
    app.layout(Size::new(width, height));
}

#[test]
fn try_again_lists_a_folder_that_could_not_be_listed_again() {
    let size = (WIDTH, HEIGHT);
    let text = "Couldn't load this folder. Check your internet connection and try again.";
    let failure = Some(ListingFailure::Other);
    let (mut app, state, loads) = flaky_app(text, failure, BrowserConfig::default(), size);
    assert_eq!(property(&app, MESSAGE, "text"), text);
    assert_eq!(property(&app, MESSAGE, "icon"), "true");
    assert_eq!(property(&app, MESSAGE, "try_again"), "Try Again");
    assert_eq!(
        state.borrow().listing_message().map(|m| m.retry),
        Some(true)
    );
    let (button, at) = find(app.root(), TRY_AGAIN, Point::new(0.0, 0.0)).expect("Try Again");
    assert!(button.is_enabled());
    let text_box = rect_of(&app, "Library Folder Message Text");
    assert!(
        at.y + at.height <= text_box.y,
        "the button sits under the text"
    );
    let before = loads.get();
    click(&mut app, at, size);
    assert_eq!(loads.get(), before + 1, "Try Again loads the folder again");
    assert_eq!(state.borrow().listing_message(), None);
    assert!(!has(&app, MESSAGE), "the list shows the new listing");
    assert!(has(&app, "Row Item a.txt"));
}

#[test]
fn try_again_shows_only_where_listing_again_can_help() {
    let size = (WIDTH, HEIGHT);
    let cases = [
        (MessageItem::loading().name().to_string(), None),
        // A folder listed again keeps its last failure while the new listing is on its way.
        (
            MessageItem::loading().name().to_string(),
            Some(ListingFailure::Other),
        ),
        (
            "This folder isn't available. Choose another folder.".to_string(),
            Some(ListingFailure::Unavailable),
        ),
        (
            "Sign in to see this folder".to_string(),
            Some(ListingFailure::SignIn),
        ),
        ("This folder is empty".to_string(), None),
    ];
    for (text, failure) in cases {
        let (app, state, _) = flaky_app(&text, failure, BrowserConfig::default(), size);
        assert_eq!(property(&app, MESSAGE, "text"), text);
        assert_eq!(property(&app, MESSAGE, "try_again"), "", "{text}");
        assert!(!has(&app, TRY_AGAIN), "no Try Again for {text}");
        assert_eq!(
            state.borrow().listing_message().map(|m| m.retry),
            Some(false),
            "{text}"
        );
    }
}

/// The default look, but the folder message's button is the app's own (a `Label` named as asked,
/// titled with the title and whether it is enabled, pressed through `press`).
struct OwnButtonLook(
    agg_gui_file_browser::DefaultLook,
    RefCell<Option<Rc<dyn Fn()>>>,
);

impl agg_gui_file_browser::BrowserLook for OwnButtonLook {
    fn style(&self) -> agg_gui_file_browser::BrowserStyle {
        self.0.style()
    }
    fn names(&self) -> &agg_gui_file_browser::BrowserNames {
        self.0.names()
    }
    fn message_button(
        &self,
        title: &str,
        name: &str,
        enabled: Rc<dyn Fn() -> bool>,
        press: Rc<dyn Fn()>,
    ) -> Option<Box<dyn Widget>> {
        *self.1.borrow_mut() = Some(press);
        let label = agg_gui::Label::new(format!("{title} {}", enabled()), font());
        Some(Box::new(agg_gui::widgets::named::Named::new(
            name.to_string(),
            Box::new(label),
        )))
    }
}

#[test]
fn a_look_makes_try_again_its_own() {
    let look = Rc::new(OwnButtonLook(
        agg_gui_file_browser::DefaultLook::default(),
        RefCell::new(None),
    ));
    let config = BrowserConfig::builder().look(look.clone()).build();
    let failure = Some(ListingFailure::Other);
    let (mut app, state, loads) =
        flaky_app("Error Loading Contents", failure, config, (WIDTH, HEIGHT));
    let (button, _) = find(app.root(), TRY_AGAIN, Point::new(0.0, 0.0))
        .expect("the look's button under Try Again's name");
    assert_eq!(button.type_name(), "Named");
    assert_eq!(
        button.children()[0]
            .properties()
            .into_iter()
            .find(|(k, _)| *k == "text")
            .map(|(_, v)| v)
            .as_deref(),
        Some("Try Again true")
    );
    let before = loads.get();
    (look.1.borrow().clone().expect("handed the press"))();
    app.layout(Size::new(WIDTH, HEIGHT));
    assert_eq!(loads.get(), before + 1);
    assert_eq!(state.borrow().listing_message(), None);
}

#[test]
fn a_short_wide_list_puts_try_again_beside_the_text() {
    // A phone on its side: too short for the text over the button, wide enough beside it.
    let size = (600.0, 60.0);
    let text = "Couldn't load this folder. Check your internet connection and try again.";
    let failure = Some(ListingFailure::Other);
    let (app, _, _) = flaky_app(text, failure, BrowserConfig::default(), size);
    let button = rect_of(&app, TRY_AGAIN);
    let text_box = rect_of(&app, "Library Folder Message Text");
    assert!(
        button.x >= text_box.x + text_box.width,
        "beside the text: {button:?} {text_box:?}"
    );
    assert!(
        button.y >= 0.0 && button.y + button.height <= size.1,
        "inside the list"
    );
    assert!(button.x + button.width <= size.0, "inside the list");
}
