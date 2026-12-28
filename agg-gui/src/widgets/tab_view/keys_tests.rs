//! A [`TabView`]'s bar under the keyboard, through [`App`]'s entry points:
//! what each key does on the tabs and on the action button, that no key and no
//! focus of a widget in a page is taken for the bar's, and when the ring shows.
//! What a screen reader is told is in `widgets/access_tests/tab_view.rs`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::pages_tests::{
    app_of, click, field, font, look, show, take, two_pages, type_text, Log, IN_PAGE, TAB_TWO, VIEW,
};
use super::*;
use crate::event::{Key, Modifiers};
use crate::widget::App;
use crate::widgets::{Button, FlexColumn, Spacer, TextField};

const NONE: Modifiers = Modifiers {
    shift: false,
    ctrl: false,
    alt: false,
    meta: false,
};
const SHIFT: Modifiers = Modifiers {
    shift: true,
    ..NONE
};
const SPACE: Key = Key::Char(' ');

/// Ignores all it hears, noting the keys and the focus. It has the keys as a
/// popup has them while `modal` says so.
struct Deaf {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    /// `None` for a widget without one, which gets no stamp with the focus.
    base: Option<WidgetBase>,
    modal: Rc<Cell<bool>>,
    /// Whether it takes the focus; if not, a press on it leaves the focus where
    /// it is, as one on a menu bar does.
    focusable: bool,
    log: Log,
}

fn deaf(base: Option<WidgetBase>) -> (Deaf, Log) {
    let log = Log::default();
    let widget = Deaf {
        bounds: Rect::default(),
        children: Vec::new(),
        base,
        modal: Rc::default(),
        focusable: true,
        log: Rc::clone(&log),
    };
    (widget, log)
}

impl Widget for Deaf {
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }
    fn widget_base(&self) -> Option<&WidgetBase> {
        self.base.as_ref()
    }
    fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
        self.base.as_mut()
    }
    fn is_focusable(&self) -> bool {
        self.focusable
    }
    fn keeps_focus_on_press(&self) -> bool {
        !self.focusable
    }
    fn has_active_modal(&self) -> bool {
        self.modal.get()
    }
    fn layout(&mut self, available: Size) -> Size {
        available
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, event: &Event) -> EventResult {
        match event {
            Event::FocusGained => self.log.borrow_mut().push("focus".into()),
            Event::KeyDown { key, .. } => self.log.borrow_mut().push(format!("{key:?}")),
            _ => {}
        }
        EventResult::Ignored
    }
}

/// Three empty pages, the cell that chooses, and how often the action button
/// was pressed.
fn bar() -> (App, Rc<Cell<usize>>, Rc<Cell<u32>>) {
    let (cell, pressed) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let count = Rc::clone(&pressed);
    let mut view = TabView::new(font()).with_active_tab_cell(Rc::clone(&cell));
    for name in ["One", "Two", "Three"] {
        view = view.add_tab(name, Box::new(Spacer::new()));
    }
    let view = view.with_action_button("Pin", move || count.set(count.get() + 1));
    (app_of(view), cell, pressed)
}

/// The keys the app hears because no widget took them.
fn unclaimed(app: &mut App) -> Rc<RefCell<Vec<Key>>> {
    let heard = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&heard);
    app.set_global_key_handler(move |key, _| {
        log.borrow_mut().push(key);
        false
    });
    heard
}

fn key(app: &mut App, key: Key) {
    app.on_key_down(key, NONE);
}

fn on_bar(app: &App) -> bool {
    app.focused_path().is_some_and(|path| path.is_empty())
}

/// From which x to which `a` and `b` differ, both in the bar's height.
fn change(a: &[u8], b: &[u8]) -> Option<(f64, f64)> {
    let width = VIEW.width as usize;
    let mut span: Option<(usize, usize)> = None;
    let (mut top, mut bottom) = (usize::MAX, 0);
    for at in (0..a.len() / 4).filter(|at| a[at * 4..][..4] != b[at * 4..][..4]) {
        let (x, y) = (at % width, at / width);
        let (from, to) = span.unwrap_or((x, x));
        span = Some((from.min(x), to.max(x)));
        (top, bottom) = (top.min(y), bottom.max(y));
    }
    let (from, to) = span?;
    assert!(bottom - top < 36, "outside the bar: {top} to {bottom}");
    Some((from as f64, to as f64 + 1.0))
}

#[test]
fn the_arrows_home_and_end_show_the_page_and_write_the_cell() {
    let (mut app, cell, _) = bar();
    let heard = unclaimed(&mut app);
    key(&mut app, Key::Tab);
    assert!(on_bar(&app));
    let steps = [
        (Key::ArrowLeft, 0),
        (Key::ArrowRight, 1),
        (Key::ArrowRight, 2),
        (Key::ArrowRight, 2),
        (Key::ArrowLeft, 1),
        (Key::Home, 0),
        (Key::Home, 0),
        (Key::End, 2),
        (Key::End, 2),
    ];
    for (step, (pressed, tab)) in steps.into_iter().enumerate() {
        key(&mut app, pressed);
        assert_eq!(cell.get(), tab, "step {step}");
        app.layout(VIEW);
        assert_eq!(cell.get(), tab, "step {step}");
        assert!(on_bar(&app));
    }
    assert!(heard.borrow().is_empty(), "taken at the ends too");
}

#[test]
fn a_key_puts_the_page_in_place_before_the_next_layout() {
    let (one, two) = (Button::new("a", font()), Button::new("b", font()));
    let (view, _) = two_pages(one.with_name("a"), two.with_name("b"));
    let mut app = app_of(view);
    key(&mut app, Key::Tab);
    key(&mut app, Key::ArrowRight);
    assert_eq!(app.root().children()[0].id(), Some("b"));
}

#[test]
fn tab_goes_from_the_tabs_to_the_button_and_on_to_the_page_and_back() {
    let (count, log) = (Rc::new(Cell::new(0)), Log::default());
    let add = Rc::clone(&count);
    let (view, cell) = two_pages(field(&log), Spacer::new());
    let mut app = app_of(view.with_action_button("Pin", move || add.set(add.get() + 1)));
    key(&mut app, Key::Tab);
    key(&mut app, SPACE);
    assert_eq!(count.get(), 0, "on the tabs");
    key(&mut app, Key::Tab);
    assert!(on_bar(&app));
    key(&mut app, SPACE);
    assert_eq!(count.get(), 1, "on the button");
    key(&mut app, Key::Tab);
    assert_eq!(app.focused_path(), Some([0].as_slice()));
    type_text(&mut app, "a");
    assert_eq!(take(&log), ["text a"]);

    // Back: the tabs, whichever way it came, and the edit in the page ends.
    app.on_key_down(Key::Tab, SHIFT);
    assert!(on_bar(&app));
    assert_eq!(take(&log), ["done a"]);
    key(&mut app, SPACE);
    assert_eq!(count.get(), 1);
    key(&mut app, Key::Tab);
    app.on_key_down(Key::Tab, SHIFT);
    assert!(on_bar(&app));
    key(&mut app, Key::Enter);
    assert_eq!(count.get(), 1, "back on the tabs");
    key(&mut app, Key::ArrowRight);
    assert_eq!(cell.get(), 1);
}

#[test]
fn shift_tab_on_the_tabs_leaves_the_view() {
    let (view, _) = two_pages(Spacer::new(), Spacer::new());
    let column = FlexColumn::new()
        .add(Box::new(Button::new("Before", font())))
        .add_flex(Box::new(view.with_action_button("Pin", || {})), 1.0);
    let mut app = app_of(column);
    key(&mut app, Key::Tab);
    key(&mut app, Key::Tab);
    assert_eq!(app.focused_path(), Some([1].as_slice()));
    app.on_key_down(Key::Tab, SHIFT);
    assert_eq!(app.focused_path(), Some([0].as_slice()));
}

#[test]
fn enter_and_space_press_the_button_and_the_other_keys_pass_it() {
    let (mut app, cell, pressed) = bar();
    let heard = unclaimed(&mut app);
    key(&mut app, Key::Tab);
    key(&mut app, Key::Tab);
    key(&mut app, Key::Enter);
    key(&mut app, SPACE);
    assert_eq!(pressed.get(), 2);
    assert!(heard.borrow().is_empty());
    let passed = [Key::ArrowLeft, Key::ArrowRight, Key::Home, Key::End];
    for pass in passed.clone() {
        key(&mut app, pass);
    }
    assert_eq!(*heard.borrow(), passed);
    assert_eq!((cell.get(), pressed.get()), (0, 2));
}

#[test]
fn the_tabs_leave_enter_space_up_and_down_to_others() {
    let (mut app, cell, pressed) = bar();
    let heard = unclaimed(&mut app);
    key(&mut app, Key::Tab);
    let passed = [Key::Enter, SPACE, Key::ArrowUp, Key::ArrowDown];
    for pass in passed.clone() {
        key(&mut app, pass);
    }
    assert_eq!(*heard.borrow(), passed);
    assert_eq!((cell.get(), pressed.get()), (0, 0));
}

#[test]
fn a_dialogs_default_action_keeps_enter_on_the_tabs() {
    let done = Rc::new(Cell::new(0));
    let count = Rc::clone(&done);
    let ok = Button::new("OK", font())
        .with_default_action()
        .on_click(move || count.set(count.get() + 1));
    let (view, _) = two_pages(Spacer::new(), Spacer::new());
    let column = FlexColumn::new()
        .add_flex(Box::new(view), 1.0)
        .add(Box::new(ok));
    let mut app = app_of(column);
    key(&mut app, Key::Tab);
    assert_eq!(app.focused_path(), Some([0].as_slice()));
    key(&mut app, Key::Enter);
    assert_eq!(done.get(), 1);
}

#[test]
fn a_key_with_a_modifier_is_the_apps() {
    let held = [
        SHIFT,
        Modifiers { ctrl: true, ..NONE },
        Modifiers { alt: true, ..NONE },
        Modifiers { meta: true, ..NONE },
    ];
    let (mut app, cell, pressed) = bar();
    let heard = unclaimed(&mut app);
    key(&mut app, Key::Tab);
    for mods in held {
        app.on_key_down(Key::ArrowRight, mods);
        app.on_key_down(Key::End, mods);
        assert_eq!(take_keys(&heard), [Key::ArrowRight, Key::End]);
    }
    key(&mut app, Key::Tab);
    for mods in held {
        app.on_key_down(Key::Enter, mods);
        app.on_key_down(SPACE, mods);
        assert_eq!(take_keys(&heard), [Key::Enter, SPACE]);
    }
    assert_eq!((cell.get(), pressed.get()), (0, 0));
}

fn take_keys(heard: &RefCell<Vec<Key>>) -> Vec<Key> {
    std::mem::take(&mut *heard.borrow_mut())
}

#[test]
fn ctrl_tab_travels_past_the_button() {
    let (view, _) = two_pages(Button::new("In one", font()), Spacer::new());
    let mut app = app_of(view.with_action_button("Pin", || {}));
    key(&mut app, Key::Tab);
    app.on_key_down(Key::Tab, Modifiers { ctrl: true, ..NONE });
    assert_eq!(app.focused_path(), Some([0].as_slice()));
}

#[test]
fn a_bar_of_one_button_has_its_keys_on_it() {
    let pressed = Rc::new(Cell::new(0));
    let count = Rc::clone(&pressed);
    let view = TabView::new(font())
        .with_action_button("Pin", move || count.set(count.get() + 1))
        .with_sidebar(
            Box::new(Button::new("Side", font())),
            Rc::new(Cell::new(true)),
        );
    let mut app = app_of(view);
    let heard = unclaimed(&mut app);
    key(&mut app, Key::Tab);
    assert!(on_bar(&app));
    key(&mut app, Key::Enter);
    key(&mut app, Key::ArrowRight);
    assert_eq!(pressed.get(), 1);
    assert_eq!(*heard.borrow(), [Key::ArrowRight]);
    app.on_key_down(Key::Tab, SHIFT);
    assert!(
        app.has_focus() && !on_bar(&app),
        "nothing before the button"
    );
}

#[test]
fn a_view_with_an_empty_bar_is_no_stop() {
    let mut app = app_of(TabView::new(font()));
    key(&mut app, Key::Tab);
    assert!(!app.has_focus());
    key(&mut app, Key::ArrowRight);
}

#[test]
fn a_press_gives_the_bar_no_focus_and_takes_it_away() {
    let (mut app, cell, _) = bar();
    let empty_page = Point::new(200.0, 200.0);
    let tab_two = Point::new(300.0, 10.0);
    for at in [tab_two, empty_page, Point::new(780.0, 10.0)] {
        click(&mut app, at);
        assert!(!app.has_focus(), "{at:?}");
        key(&mut app, Key::Tab);
        assert!(on_bar(&app));
        click(&mut app, at);
        assert!(!app.has_focus(), "{at:?}");
    }
    assert_eq!(cell.get(), 1);
    key(&mut app, Key::ArrowRight);
    assert_eq!(cell.get(), 1, "no focus, no keys");
}

#[test]
fn a_widget_in_a_page_that_ignores_its_events_keeps_its_keys_and_focus() {
    for base in [Some(WidgetBase::new()), None] {
        let stamped = base.is_some();
        let (one, log) = deaf(base);
        let (view, cell) = two_pages(one, Spacer::new());
        let mut app = app_of(view.with_action_button("Pin", || panic!("pressed")));
        let idle = look(&mut app);
        app.focus_first();
        // From the tabs, and from the button.
        for from_button in [false, true] {
            if from_button {
                key(&mut app, Key::Tab);
            }
            app.on_key_down(Key::Tab, Modifiers { ctrl: true, ..NONE });
            assert_eq!(app.focused_path(), Some([0].as_slice()));
            assert_eq!(take(&log), ["focus"]);
            for pressed in [Key::ArrowRight, Key::End, Key::Enter, SPACE] {
                key(&mut app, pressed);
            }
            assert_eq!(cell.get(), 0, "stamped: {stamped}");
            assert_eq!(take(&log).len(), 4);
            assert!(look(&mut app) == idle, "a ring for the page's focus");
            key(&mut app, Key::Tab);
            assert!(on_bar(&app), "one Tab leaves the page");
            assert_eq!(take(&log), ["Tab"]);
        }
    }
}

#[test]
fn a_widget_in_the_sidebar_keeps_its_keys() {
    let (side, log) = deaf(Some(WidgetBase::new()));
    let (view, cell) = two_pages(Spacer::new(), Spacer::new());
    let mut app = app_of(view.with_sidebar(Box::new(side), Rc::new(Cell::new(true))));
    key(&mut app, Key::Tab);
    key(&mut app, Key::Tab);
    key(&mut app, Key::ArrowRight);
    assert_eq!(take(&log), ["focus", "ArrowRight"]);
    assert_eq!(cell.get(), 0);
}

#[test]
fn a_popup_in_the_page_has_the_keys_while_the_bar_keeps_the_focus() {
    let (popup, log) = deaf(Some(WidgetBase::new()));
    let open = Rc::clone(&popup.modal);
    let (view, cell) = two_pages(popup, Spacer::new());
    let mut app = app_of(view);
    key(&mut app, Key::Tab);
    open.set(true);
    key(&mut app, Key::ArrowRight);
    assert_eq!(take(&log), ["ArrowRight"]);
    assert_eq!(cell.get(), 0, "the popup's key");
    open.set(false);
    key(&mut app, Key::ArrowRight);
    assert_eq!(cell.get(), 1);
}

#[test]
fn tabs_in_a_page_keep_their_keys_from_the_tabs_around_them() {
    let (inner, inner_cell) = two_pages(Spacer::new(), Spacer::new());
    let (outer, outer_cell) = two_pages(inner, Spacer::new());
    let mut app = app_of(outer.with_action_button("Pin", || {}));
    app.focus_first();
    app.on_key_down(Key::Tab, Modifiers { ctrl: true, ..NONE });
    assert_eq!(app.focused_path(), Some([0].as_slice()));
    key(&mut app, Key::ArrowRight);
    key(&mut app, Key::ArrowRight);
    assert_eq!((inner_cell.get(), outer_cell.get()), (1, 0));
    key(&mut app, Key::Tab);
    assert!(on_bar(&app));
    key(&mut app, Key::ArrowRight);
    assert_eq!((inner_cell.get(), outer_cell.get()), (1, 1));
}

#[test]
fn a_field_in_a_page_keeps_its_arrows() {
    let log = Log::default();
    let (view, cell) = two_pages(field(&log), Spacer::new());
    let mut app = app_of(view);
    click(&mut app, IN_PAGE);
    type_text(&mut app, "ac");
    key(&mut app, Key::ArrowLeft);
    type_text(&mut app, "b");
    key(&mut app, Key::Home);
    key(&mut app, Key::ArrowLeft);
    key(&mut app, Key::End);
    key(&mut app, Key::ArrowRight);
    type_text(&mut app, "d");
    assert_eq!(
        take(&log),
        ["text a", "text ac", "text abc", "text abcd"],
        "and nothing was done with"
    );
    assert_eq!(cell.get(), 0);
}

#[test]
fn the_ring_is_on_the_part_that_has_the_keys_and_only_for_the_keyboard() {
    let (mut app, cell, _) = bar();
    let third = (VIEW.width - ACTION_BTN_W) / 3.0;
    let mut bare = Vec::new();
    for tab in 0..3 {
        show(&mut app, &cell, tab);
        bare.push(look(&mut app));
    }
    show(&mut app, &cell, 0);
    let within = |app: &mut App, tab: usize, from: f64, to: f64| {
        let (a, b) = change(&look(app), &bare[tab]).expect("a ring");
        // An edge between two pixels colours the one it is in.
        let inside = a >= from.floor() && b <= to.ceil();
        assert!(inside, "{a}..{b} in {from}..{to}");
        assert!(b - a > (to - from) - 4.0, "{a}..{b} all round {from}..{to}");
    };
    key(&mut app, Key::Tab);
    within(&mut app, 0, 0.0, third);
    key(&mut app, Key::ArrowRight);
    within(&mut app, 1, third, 2.0 * third);
    key(&mut app, Key::Tab);
    within(&mut app, 1, 3.0 * third, VIEW.width);
    app.on_key_down(Key::Tab, SHIFT);
    within(&mut app, 1, third, 2.0 * third);
    click(&mut app, Point::new(200.0, 200.0));
    assert!(look(&mut app) == bare[1], "the focus is gone");
}

#[test]
fn a_press_that_leaves_the_bar_its_focus_takes_the_ring() {
    let (mut menu, _) = deaf(Some(WidgetBase::new()));
    menu.focusable = false;
    let (view, cell) = two_pages(menu, Spacer::new());
    let mut app = app_of(view);
    let bare = look(&mut app);
    key(&mut app, Key::Tab);
    assert!(look(&mut app) != bare);
    click(&mut app, IN_PAGE);
    assert!(on_bar(&app));
    assert!(look(&mut app) == bare, "the mouse is in use");
    key(&mut app, Key::ArrowRight);
    assert_eq!(cell.get(), 1, "it has the keys all the same");
}

#[test]
fn a_tab_within_the_bar_brings_back_the_ring_a_press_took() {
    let (mut menu, _) = deaf(Some(WidgetBase::new()));
    menu.focusable = false;
    let (view, _) = two_pages(menu, Spacer::new());
    let mut app = app_of(view.with_action_button("Pin", || {}));
    let bare = look(&mut app);
    key(&mut app, Key::Tab);
    let on_tabs = look(&mut app);
    click(&mut app, IN_PAGE);
    assert!(look(&mut app) == bare);
    key(&mut app, Key::Tab);
    let on_button = look(&mut app);
    assert!(on_button != bare && on_button != on_tabs);
    click(&mut app, IN_PAGE);
    assert!(look(&mut app) == bare);
    app.on_key_down(Key::Tab, SHIFT);
    assert!(look(&mut app) == on_tabs);
}

#[test]
fn tab_goes_round_a_bar_that_is_the_only_stop() {
    let (mut app, cell, pressed) = bar();
    key(&mut app, Key::Tab);
    let on_tabs = look(&mut app);
    key(&mut app, Key::Tab);
    assert!(look(&mut app) != on_tabs);
    key(&mut app, Key::Tab);
    assert!(on_bar(&app));
    assert!(look(&mut app) == on_tabs);
    key(&mut app, SPACE);
    key(&mut app, Key::ArrowRight);
    assert_eq!((cell.get(), pressed.get()), (1, 0), "on the tabs");
    // With another stop it goes on to that one.
    let (view, _) = two_pages(Spacer::new(), Spacer::new());
    let column = FlexColumn::new()
        .add_flex(Box::new(view.with_action_button("Pin", || {})), 1.0)
        .add(Box::new(Button::new("After", font())));
    let mut app = app_of(column);
    for stop in [0, 0, 1, 0] {
        key(&mut app, Key::Tab);
        assert_eq!(app.focused_path(), Some([stop].as_slice()));
    }
}

#[test]
fn a_page_the_app_chooses_leaves_the_bar_its_focus_and_place() {
    let (mut app, cell, pressed) = bar();
    key(&mut app, Key::Tab);
    show(&mut app, &cell, 2);
    assert!(on_bar(&app));
    key(&mut app, Key::ArrowLeft);
    assert_eq!(cell.get(), 1);
    key(&mut app, Key::Tab);
    show(&mut app, &cell, 0);
    key(&mut app, Key::Enter);
    assert_eq!((cell.get(), pressed.get()), (0, 1), "still on the button");
}

#[test]
fn a_bar_rebuilt_without_its_button_or_its_tabs_keeps_a_place_that_is_there() {
    // The app puts another view in the focused one's place.
    let rebuilt = |view: TabView| {
        let (first, _) = two_pages(Spacer::new(), Spacer::new());
        let column = FlexColumn::new().add_flex(
            Box::new(first.with_action_button("Pin", || panic!("the old one"))),
            1.0,
        );
        let mut app = app_of(column);
        key(&mut app, Key::Tab);
        key(&mut app, Key::Tab);
        app.root_mut().children_mut()[0] = Box::new(view);
        app.layout(VIEW);
        app
    };
    let (tabs, cell) = two_pages(Spacer::new(), Spacer::new());
    let mut app = rebuilt(tabs);
    key(&mut app, Key::ArrowRight);
    assert_eq!(cell.get(), 1);

    let pressed = Rc::new(Cell::new(0));
    let count = Rc::clone(&pressed);
    let button = TabView::new(font()).with_action_button("Pin", move || count.set(1));
    let mut app = rebuilt(button);
    key(&mut app, Key::ArrowRight);
    key(&mut app, Key::Enter);
    assert_eq!(pressed.get(), 1);

    let mut app = rebuilt(TabView::new(font()));
    assert!(!app.has_focus());
    key(&mut app, Key::Enter);
}

#[test]
fn a_part_that_goes_from_under_the_keys_leaves_them_on_the_other() {
    let (mut app, cell, _) = bar();
    let view = |app: &mut App, change: &dyn Fn(&mut TabView)| {
        let root = app.root_mut().as_any_mut().and_then(|w| w.downcast_mut());
        change(root.expect("the view"));
    };
    key(&mut app, Key::Tab);
    key(&mut app, Key::Tab);
    view(&mut app, &|v| v.action_label = None);
    look(&mut app);
    key(&mut app, Key::Enter);
    key(&mut app, Key::ArrowRight);
    assert_eq!(cell.get(), 1);
    view(&mut app, &|v| {
        v.tab_labels.clear();
        v.children.clear();
    });
    look(&mut app);
    for pressed in [Key::ArrowRight, Key::Home, Key::End, Key::Enter] {
        key(&mut app, pressed);
    }
    app.layout(VIEW);
}

#[test]
fn an_edit_in_the_page_ends_as_a_key_takes_the_focus_to_the_bar() {
    let done = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&done);
    let edited = TextField::new(font())
        .on_edit_complete(move |text: &str| log.borrow_mut().push(text.to_owned()));
    let (view, cell) = two_pages(edited, Spacer::new());
    let mut app = app_of(view);
    click(&mut app, IN_PAGE);
    type_text(&mut app, "ab");
    key(&mut app, Key::Tab);
    assert!(on_bar(&app));
    assert_eq!(*done.borrow(), ["ab"]);
    key(&mut app, Key::ArrowRight);
    assert_eq!(cell.get(), 1);
    assert!(on_bar(&app), "the bar keeps the focus over another page");
    assert_eq!(done.borrow().len(), 1);
    click(&mut app, TAB_TWO);
    assert!(!app.has_focus());
}

#[test]
fn a_view_taken_out_with_the_focus_and_put_back_leaves_the_pages_keys_alone() {
    let (view, cell) = two_pages(Button::new("In", font()), Spacer::new());
    let mut app = app_of(FlexColumn::new().add_flex(Box::new(view), 1.0));
    key(&mut app, Key::Tab);
    let place = &mut app.root_mut().children_mut()[0];
    let out = std::mem::replace(place, Box::new(Spacer::new()));
    app.layout(VIEW);
    assert!(!app.has_focus());
    app.root_mut().children_mut()[0] = out;
    app.layout(VIEW);
    // The button takes the news of its focus: it does not bubble to the view.
    click(&mut app, IN_PAGE);
    assert_eq!(app.focused_path(), Some([0, 0].as_slice()));
    key(&mut app, Key::ArrowRight);
    assert_eq!(cell.get(), 0, "the button's key");
    // The bar gets its keys back with the focus.
    app.on_key_down(Key::Tab, SHIFT);
    key(&mut app, Key::ArrowRight);
    assert_eq!(cell.get(), 1);
}

#[test]
fn the_first_focus_of_a_view_goes_to_its_bar() {
    let (view, cell) = two_pages(field(&Log::default()), Spacer::new());
    let mut app = app_of(view);
    app.focus_first();
    assert!(on_bar(&app));
    key(&mut app, Key::ArrowRight);
    assert_eq!(cell.get(), 1);
}
