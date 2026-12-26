//! Tests that keys work the open right-click menu of a [`MarkdownView`]
//! (`image_context.rs`), through the [`App`]: with the menu open the view is
//! the active modal, so the `App` sends it every key. Up and Down move the
//! highlight, Enter and Space pick the highlighted row, Escape closes the menu,
//! the view's Copy and Select All shortcuts still run and close it, and the
//! click after a key closed the menu is a click like any other. The mouse side of
//! the menu is in `clipboard_selection_tests.rs`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, MutexGuard};

use crate::clipboard::SimulatedClipboard;
use crate::event::{Key, Modifiers, MouseButton};
use crate::geometry::{Point, Size};
use crate::text::Font;
use crate::widget::{App, Widget};

use super::MarkdownView;

const TEST_FONT: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");
const VIEW: Size = Size {
    width: 600.0,
    height: 400.0,
};
/// In the last line of the view (it is as tall as its content), right of the
/// short texts used here, so the menu opens clear of them.
const BESIDE_THE_TEXT: Point = Point { x: 400.0, y: 10.0 };
const LINK_URL: &str = "https://example.com/docs";
const IMAGE_URL: &str = "https://example.com/picture.png";
const SENTINEL: &str = "SENTINEL";

/// The menu's rows are sized by the process-wide input profile, so a test
/// holds its lock with the desktop one set. The clipboard starts with
/// [`SENTINEL`] on it, to show whether a row wrote.
fn desktop() -> (MutexGuard<'static, ()>, SimulatedClipboard) {
    let profile = crate::input_profile::profile_test_lock();
    crate::input_profile::set_input_profile(crate::input_profile::InputProfile::Desktop);
    crate::touch_state::clear_last_touch_event_for_testing();
    let clipboard = crate::clipboard::simulate();
    crate::clipboard::set_text(SENTINEL);
    (profile, clipboard)
}

fn clipboard_text() -> String {
    crate::clipboard::get_text().unwrap_or_default()
}

fn view(markdown: &str) -> MarkdownView {
    crate::widget::set_current_viewport(VIEW);
    let font = Arc::new(Font::from_slice(TEST_FONT).expect("test font"));
    let mut view = MarkdownView::new(markdown, font);
    view.layout(VIEW);
    view
}

fn select(view: &mut MarkdownView, text: &str) {
    let start = view.plain_text().find(text).expect("text in the view");
    view.set_selection(start, start + text.len());
}

/// The first point of the view, on a coarse grid, that `hit` accepts.
fn find_point(view: &MarkdownView, hit: impl Fn(&MarkdownView, Point) -> bool) -> Point {
    (0..VIEW.height as usize / 4)
        .flat_map(|row| (0..VIEW.width as usize / 4).map(move |col| (col, row)))
        .map(|(col, row)| Point::new(col as f64 * 4.0 + 2.0, row as f64 * 4.0 + 2.0))
        .find(|pos| hit(view, *pos))
        .expect("a point that hits")
}

fn app_of(view: MarkdownView) -> App {
    let mut app = App::new(Box::new(view));
    app.layout(VIEW);
    app
}

fn view_in(app: &App) -> &MarkdownView {
    app.root()
        .as_any()
        .and_then(|any| any.downcast_ref())
        .expect("the markdown view")
}

/// Press and release `button` at a point of the view (Y-up), as a shell does.
fn click(app: &mut App, pos: Point, button: MouseButton) {
    let y = VIEW.height - pos.y;
    app.on_mouse_down(pos.x, y, button, Modifiers::default());
    app.on_mouse_up(pos.x, y, button, Modifiers::default());
}

fn open_menu(app: &mut App, pos: Point) {
    click(app, pos, MouseButton::Right);
    assert!(
        app.root().has_active_modal(),
        "the right click opens a menu"
    );
}

fn press_keys(app: &mut App, keys: &[Key]) {
    for key in keys {
        app.on_key_down(key.clone(), Modifiers::default());
    }
}

/// A view with "Body copy" selected and its text menu open.
fn app_with_text_menu() -> App {
    let mut view = view("# Heading\n\nBody copy target.\n");
    select(&mut view, "Body copy");
    let mut app = app_of(view);
    open_menu(&mut app, BESIDE_THE_TEXT);
    app
}

#[test]
fn down_then_enter_picks_the_first_enabled_row_and_closes_the_menu() {
    let _env = desktop();
    let mut app = app_with_text_menu();

    // Cut is disabled in a read-only view, so the first step lands on Copy.
    press_keys(&mut app, &[Key::ArrowDown, Key::Enter]);

    assert_eq!(clipboard_text(), "Body copy");
    assert!(!app.root().has_active_modal(), "Enter closes the menu");
}

#[test]
fn escape_closes_the_menu_and_does_nothing_else() {
    let _env = desktop();
    let mut app = app_with_text_menu();

    press_keys(&mut app, &[Key::ArrowDown, Key::Escape]);

    assert!(!app.root().has_active_modal(), "Escape closes the menu");
    assert_eq!(clipboard_text(), SENTINEL);
    assert_eq!(view_in(&app).selected_text(), "Body copy");
}

#[test]
fn up_and_down_move_the_highlight() {
    let _env = desktop();

    // Copy, then past the disabled Paste to Select All.
    let mut app = app_with_text_menu();
    press_keys(&mut app, &[Key::ArrowDown, Key::ArrowDown, Key::Enter]);
    assert_eq!(clipboard_text(), SENTINEL, "Select All copies nothing");
    let view = view_in(&app);
    assert_eq!(view.selected_text(), view.plain_text());

    // And back up to Copy.
    let mut app = app_with_text_menu();
    press_keys(
        &mut app,
        &[Key::ArrowDown, Key::ArrowDown, Key::ArrowUp, Key::Enter],
    );
    assert_eq!(clipboard_text(), "Body copy");
}

#[test]
fn the_image_menu_works_by_key() {
    let _env = desktop();
    let view = view(&format!("![Picture]({IMAGE_URL})\n"));
    let image = find_point(&view, |view, pos| view.image_at_point(pos).is_some());
    let mut app = app_of(view);
    open_menu(&mut app, image);

    // Copy Image, then Copy Image URL.
    press_keys(&mut app, &[Key::ArrowDown, Key::ArrowDown, Key::Enter]);

    assert_eq!(clipboard_text(), IMAGE_URL);
    assert!(!app.root().has_active_modal(), "Enter closes the menu");
}

/// A key has no release to swallow, so the next click is not taken for one.
#[test]
fn a_link_still_activates_after_a_key_closed_the_menu() {
    let _env = desktop();
    for closing_keys in [&[Key::Escape][..], &[Key::ArrowDown, Key::Enter][..]] {
        let clicked = Rc::new(RefCell::new(Vec::new()));
        let clicked_in = Rc::clone(&clicked);
        let view = view(&format!("[Guide]({LINK_URL})\n"))
            .on_link_click(move |url| clicked_in.borrow_mut().push(url.to_string()));
        let link = find_point(&view, |view, pos| view.link_at_point(pos).is_some());
        let mut app = app_of(view);
        open_menu(&mut app, BESIDE_THE_TEXT);

        press_keys(&mut app, closing_keys);
        assert!(!app.root().has_active_modal(), "{closing_keys:?} closes it");
        click(&mut app, link, MouseButton::Left);

        assert_eq!(clicked.borrow().as_slice(), [LINK_URL], "{closing_keys:?}");
    }
}

/// The other side of the rule above: a press that closed the menu does have a
/// release to come, and that one must not follow the link under it.
#[test]
fn the_release_of_a_press_that_closed_the_menu_follows_no_link() {
    let _env = desktop();
    let clicked = Rc::new(RefCell::new(Vec::new()));
    let clicked_in = Rc::clone(&clicked);
    let view = view(&format!("[Guide]({LINK_URL})\n"))
        .on_link_click(move |url| clicked_in.borrow_mut().push(url.to_string()));
    let link = find_point(&view, |view, pos| view.link_at_point(pos).is_some());
    let mut app = app_of(view);
    open_menu(&mut app, BESIDE_THE_TEXT);

    click(&mut app, link, MouseButton::Left);
    assert!(!app.root().has_active_modal(), "the press closes the menu");
    assert!(clicked.borrow().is_empty());

    click(&mut app, link, MouseButton::Left);
    assert_eq!(clicked.borrow().as_slice(), [LINK_URL]);
}

/// The view's own commands work with the menu open and close it, as they do in
/// the text widgets: its rows were enabled for the selection before them.
#[test]
fn a_command_of_the_view_runs_and_closes_the_menu() {
    let _env = desktop();
    let command = crate::platform::command_modifiers();
    let ctrl = Modifiers {
        ctrl: true,
        ..Modifiers::default()
    };
    for (key, modifiers, copied, selects_all) in [
        (Key::Char('c'), command, "Body copy", false),
        (Key::Insert, ctrl, "Body copy", false),
        (Key::Char('a'), command, SENTINEL, true),
    ] {
        crate::clipboard::set_text(SENTINEL);
        let mut app = app_with_text_menu();
        app.on_key_down(key.clone(), modifiers);

        assert_eq!(clipboard_text(), copied, "{key:?}");
        let view = view_in(&app);
        let selected = match selects_all {
            true => view.plain_text(),
            false => "Body copy",
        };
        assert_eq!(view.selected_text(), selected, "{key:?}");
        assert!(!app.root().has_active_modal(), "{key:?} closes the menu");
    }
}

/// The commands close the menu without a press, so the next click is whole.
#[test]
fn a_link_still_activates_after_a_command_closed_the_menu() {
    let _env = desktop();
    let clicked = Rc::new(RefCell::new(Vec::new()));
    let clicked_in = Rc::clone(&clicked);
    let view = view(&format!("[Guide]({LINK_URL})\n"))
        .on_link_click(move |url| clicked_in.borrow_mut().push(url.to_string()));
    let link = find_point(&view, |view, pos| view.link_at_point(pos).is_some());
    let mut app = app_of(view);
    open_menu(&mut app, BESIDE_THE_TEXT);

    app.on_key_down(Key::Char('a'), crate::platform::command_modifiers());
    assert!(!app.root().has_active_modal(), "Select All closes the menu");
    click(&mut app, link, MouseButton::Left);

    assert_eq!(clicked.borrow().as_slice(), [LINK_URL]);
}

#[test]
fn a_key_nothing_uses_leaves_the_menu_open() {
    let _env = desktop();
    let mut app = app_with_text_menu();

    press_keys(&mut app, &[Key::Char('x')]);

    assert!(app.root().has_active_modal());
    assert_eq!(clipboard_text(), SENTINEL);
    assert_eq!(view_in(&app).selected_text(), "Body copy");
}

#[test]
fn space_picks_the_highlighted_row() {
    let _env = desktop();
    let mut app = app_with_text_menu();

    press_keys(&mut app, &[Key::ArrowDown, Key::Char(' ')]);

    assert_eq!(clipboard_text(), "Body copy");
    assert!(!app.root().has_active_modal(), "Space closes the menu");
}
