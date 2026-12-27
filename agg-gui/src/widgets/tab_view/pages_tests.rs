//! A [`TabView`]'s page when another one takes its place, through [`App`]'s
//! entry points: what is in it hears how its focus, the hover and a press
//! ended, whoever switched, and while it is away it takes part in nothing.
//! What a screen reader is told is in `widgets/access_tests/tab_view.rs`, and
//! what the keys do on the bar in `keys_tests.rs`, which uses the helpers here.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use super::*;
use crate::access::{AccessAction, AccessTree};
use crate::event::{Key, Modifiers};
use crate::widget::{
    find_widget_by_id, find_widget_by_id_mut, find_widget_by_type, App, WidgetAnchor,
};
use crate::widgets::{Button, FlexColumn, SizedBox, Slider, Spacer, TextField, Window};
use crate::{Framebuffer, GfxCtx};

const FONT_BYTES: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");
pub(super) const VIEW: Size = Size {
    width: 800.0,
    height: 400.0,
};
/// Inside a page, and inside a sidebar beside it (screen, y down).
pub(super) const IN_PAGE: Point = Point { x: 200.0, y: 200.0 };
const IN_SIDEBAR: Point = Point { x: 640.0, y: 200.0 };
/// The second of two tabs.
pub(super) const TAB_TWO: Point = Point { x: 600.0, y: 10.0 };

pub(super) type Log = Rc<RefCell<Vec<String>>>;

pub(super) fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(FONT_BYTES).expect("font"))
}

/// Pages "One" and "Two" and the cell that chooses.
pub(super) fn two_pages(
    one: impl Widget + 'static,
    two: impl Widget + 'static,
) -> (TabView, Rc<Cell<usize>>) {
    let cell = Rc::new(Cell::new(0));
    let view = TabView::new(font())
        .add_tab("One", Box::new(one))
        .add_tab("Two", Box::new(two))
        .with_active_tab_cell(Rc::clone(&cell));
    (view, cell)
}

pub(super) fn app_of(root: impl Widget + 'static) -> App {
    let mut app = App::new(Box::new(root));
    app.layout(VIEW);
    app
}

pub(super) fn show(app: &mut App, cell: &Cell<usize>, page: usize) {
    cell.set(page);
    app.layout(VIEW);
}

fn press(app: &mut App, at: Point) {
    app.on_mouse_down(at.x, at.y, MouseButton::Left, Modifiers::default());
}

fn release(app: &mut App, at: Point) {
    app.on_mouse_up(at.x, at.y, MouseButton::Left, Modifiers::default());
}

pub(super) fn click(app: &mut App, at: Point) {
    press(app, at);
    release(app, at);
}

pub(super) fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        app.on_key_down(Key::Char(c), Modifiers::default());
    }
}

/// The frame as painted.
pub(super) fn look(app: &mut App) -> Vec<u8> {
    let mut frame = Framebuffer::new(VIEW.width as u32, VIEW.height as u32);
    let mut ctx = GfxCtx::new(&mut frame);
    ctx.clear(Color::white());
    app.paint(&mut ctx);
    drop(ctx);
    frame.pixels().to_vec()
}

/// A field that logs its edits as "done …" and its changes as "text …".
pub(super) fn field(log: &Log) -> TextField {
    let (done, changed) = (Rc::clone(log), Rc::clone(log));
    TextField::new(font())
        .on_edit_complete(move |text: &str| done.borrow_mut().push(format!("done {text}")))
        .on_change(move |text: &str| changed.borrow_mut().push(format!("text {text}")))
}

/// Fills its page and notes what it hears.
struct Listener {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    id: &'static str,
    log: Log,
}

fn listener(id: &'static str) -> (Listener, Log) {
    let log = Log::default();
    let listener = Listener {
        bounds: Rect::default(),
        children: Vec::new(),
        id,
        log: Rc::clone(&log),
    };
    (listener, log)
}

impl Widget for Listener {
    crate::widgets::widget_as_any!();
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
    fn layout(&mut self, available: Size) -> Size {
        self.log.borrow_mut().push("layout".into());
        available
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {
        self.log.borrow_mut().push("paint".into());
    }
    fn on_event(&mut self, event: &Event) -> EventResult {
        let name = format!("{event:?}");
        let name = name.split([' ', '(']).next().unwrap_or_default();
        self.log.borrow_mut().push(name.into());
        match event {
            Event::MouseDown { .. } => EventResult::Consumed,
            _ => EventResult::Ignored,
        }
    }
    fn on_unconsumed_key(&mut self, _key: &Key, _modifiers: Modifiers) -> EventResult {
        self.log.borrow_mut().push("key".into());
        EventResult::Ignored
    }
    fn has_active_modal(&self) -> bool {
        self.id == "modal"
    }
    fn needs_draw(&self) -> bool {
        true
    }
    fn next_draw_deadline(&self) -> Option<web_time::Instant> {
        Some(crate::clock::now())
    }
    fn id(&self) -> Option<&str> {
        Some(self.id)
    }
}

pub(super) fn take(log: &Log) -> Vec<String> {
    std::mem::take(&mut *log.borrow_mut())
}

#[test]
fn a_field_on_a_page_that_goes_ends_its_edit_once() {
    let (one, two) = (Log::default(), Log::default());
    let (view, cell) = two_pages(field(&one), field(&two));
    let mut app = app_of(view);
    click(&mut app, IN_PAGE);
    type_text(&mut app, "ab");
    assert_eq!(take(&one), ["text a", "text ab"]);
    show(&mut app, &cell, 1);
    assert_eq!(take(&one), ["done ab"]);
    assert!(!app.has_focus(), "nobody asked for the other page's field");
    type_text(&mut app, "cd");
    assert!(two.borrow().is_empty() && one.borrow().is_empty());
    show(&mut app, &cell, 0);
    assert!(!app.has_focus());
    assert!(
        app.root().next_draw_deadline().is_none(),
        "a caret is left in the field"
    );
    type_text(&mut app, "ef");
    assert!(two.borrow().is_empty() && one.borrow().is_empty());
}

#[test]
fn whoever_switches_the_page_leaves_the_same_state() {
    for by in ["cell", "mouse", "screen reader"] {
        let (one, two) = (Log::default(), Log::default());
        let (view, cell) = two_pages(field(&one), field(&two));
        let mut app = app_of(view);
        click(&mut app, IN_PAGE);
        type_text(&mut app, "ab");
        take(&one);
        match by {
            "cell" => cell.set(1),
            "mouse" => click(&mut app, TAB_TWO),
            _ => {
                let mut tree = AccessTree::new();
                let update = tree.update(&app, "Test");
                let tab = update
                    .nodes
                    .iter()
                    .find(|n| n.node.name.as_deref() == Some("Two"));
                let id = tab.expect("the tab is told").id;
                assert!(tree.perform(&mut app, id, &AccessAction::Click));
            }
        }
        app.layout(VIEW);
        assert_eq!(take(&one), ["done ab"], "{by}");
        assert_eq!((cell.get(), app.has_focus()), (1, false), "{by}");
        type_text(&mut app, "cd");
        assert!(two.borrow().is_empty() && one.borrow().is_empty(), "{by}");
        assert!(find_widget_by_type(app.root().children()[0].as_ref(), "TextField").is_some());
    }
}

#[test]
fn a_button_on_a_page_that_goes_is_not_hovered_when_it_comes_back() {
    let (view, cell) = two_pages(Button::new("Go", font()), Button::new("Other", font()));
    let mut app = app_of(view);
    let outside = Point::new(-1.0, -1.0);
    let idle = look(&mut app);
    app.on_mouse_move(IN_PAGE.x, IN_PAGE.y);
    assert!(look(&mut app) != idle, "hovering shows");
    show(&mut app, &cell, 1);
    app.on_mouse_move(IN_PAGE.x + 1.0, IN_PAGE.y);
    app.on_mouse_move(outside.x, outside.y);
    show(&mut app, &cell, 0);
    assert!(look(&mut app) == idle, "still hovered");
}

#[test]
fn a_slider_dragged_on_a_page_that_goes_is_released_once() {
    let (value, released) = (Rc::new(Cell::new(0.0)), Rc::new(Cell::new(0)));
    let (set, count) = (Rc::clone(&value), Rc::clone(&released));
    let slider = Slider::new(0.0, 0.0, 100.0, font())
        .on_change(move |v| set.set(v))
        .on_release(move |_| count.set(count.get() + 1));
    let (view, cell) = two_pages(slider, Spacer::new());
    let mut app = app_of(view);
    let at = Point::new(300.0, IN_PAGE.y);
    // As it looks at this value with the pointer elsewhere.
    click(&mut app, at);
    app.on_mouse_move(200.0, 10.0);
    click(&mut app, Point::new(200.0, 10.0));
    app.on_mouse_move(-1.0, -1.0);
    app.layout(VIEW);
    let idle = look(&mut app);
    released.set(0);
    app.on_mouse_move(at.x, at.y);
    press(&mut app, at);
    assert!(value.get() > 0.0 && released.get() == 0);
    show(&mut app, &cell, 1);
    assert_eq!(released.get(), 1, "the drag ends as the page goes");
    assert!(app.captured_path().is_none());
    release(&mut app, at);
    assert_eq!(released.get(), 1);
    show(&mut app, &cell, 0);
    let left_at = value.get();
    assert!(look(&mut app) == idle, "it looks held or hovered");
    app.on_mouse_move(at.x + 60.0, at.y);
    assert_eq!(value.get(), left_at, "it follows a pointer that is up");
    assert_eq!(released.get(), 1);
}

#[test]
fn a_press_ends_as_its_page_goes() {
    // Two switches at once: the page holds tabs whose page goes as well.
    for (inner_goes, outer_goes) in [(true, false), (false, true), (true, true)] {
        let (inside, log) = listener("pressed");
        let (inner, inner_cell) = two_pages(inside, Spacer::new());
        let (next, next_log) = listener("next");
        let (outer, outer_cell) = two_pages(inner, next);
        let mut app = app_of(outer);
        let anchor = WidgetAnchor::new(app.root(), &[0, 0]).expect("the listener");
        press(&mut app, IN_PAGE);
        take(&log);
        inner_cell.set(usize::from(inner_goes));
        show(&mut app, &outer_cell, usize::from(outer_goes));
        let heard = take(&log);
        let lost = heard.iter().filter(|e| *e == "MouseCaptureLost").count();
        assert_eq!(lost, 1, "{heard:?}");
        assert!(app.captured_path().is_none());
        assert!(anchor.resolve(app.root()).is_some(), "it is still there");
        app.on_mouse_move(IN_PAGE.x, IN_PAGE.y + 1.0);
        release(&mut app, IN_PAGE);
        assert_eq!(take(&log), Vec::<String>::new());
        assert!(!take(&next_log).contains(&"MouseUp".to_owned()));
        // Back, it is a widget like any other.
        inner_cell.set(0);
        show(&mut app, &outer_cell, 0);
        take(&log);
        app.on_mouse_move(IN_PAGE.x, IN_PAGE.y);
        assert!(app.captured_path().is_none());
        click(&mut app, IN_PAGE);
        let heard = take(&log);
        assert!(heard.contains(&"MouseDown".to_owned()) && heard.contains(&"MouseUp".to_owned()));
    }
}

#[test]
fn a_page_away_at_the_old_pages_address_does_not_get_the_focus() {
    let (one, two, away) = (Log::default(), Log::default(), Log::default());
    let (view, _cell) = two_pages(field(&one), field(&two));
    let mut app = app_of(view);
    click(&mut app, IN_PAGE);
    type_text(&mut app, "a");
    // Rebuilt: another field has the old one's place, and the old one's
    // address went to a page that is not on show.
    let children = app.root_mut().children_mut();
    let kept = attic::position(children).expect("the pages away");
    let (now, before) = children.split_at_mut(kept);
    let hidden = &mut before[0].children_mut()[0];
    std::mem::swap(&mut now[0], hidden);
    let reused = hidden.as_any_mut().and_then(|w| w.downcast_mut());
    *reused.expect("a field") = field(&away);
    app.layout(VIEW);
    take(&one);
    type_text(&mut app, "b");
    assert_eq!(take(&two), ["text b"]);
    assert!(one.borrow().is_empty() && away.borrow().is_empty());
}

/// Pages without a `WidgetBase`, which only what is in them tells apart.
#[test]
fn a_page_built_where_another_was_in_memory_is_not_followed_as_that_one() {
    let page = |id| Listener {
        children: vec![Box::new(Spacer::new())],
        ..listener(id).0
    };
    let (view, cell) = two_pages(page("one"), page("two"));
    let mut app = app_of(view);
    let mut anchor = WidgetAnchor::new(app.root(), &[0]).expect("page one");
    for (on_show, path) in [(1, &[1, 0][..]), (0, &[0]), (1, &[1, 0])] {
        show(&mut app, &cell, on_show);
        assert_eq!(anchor.resolve(app.root()).as_deref(), Some(path));
        assert_eq!(anchor.refresh(app.root()), Some(path));
    }
    // Once the page on show goes away as a new one, then the one away comes back
    // as one.
    for (from, to) in [(&[0][..], 1), (&[1, 0], 0)] {
        let anchor = WidgetAnchor::new(app.root(), from).expect("a page");
        let children = app.root_mut().children_mut();
        let kept = attic::position(children).expect("the pages away");
        let (now, before) = children.split_at_mut(kept);
        let away = &mut before[0].children_mut()[0];
        std::mem::swap(&mut now[0], away);
        let reused = if to == 1 { away } else { &mut now[0] };
        let reused = reused.as_any_mut().and_then(|w| w.downcast_mut());
        *reused.expect("a page") = page("new");
        assert_eq!(anchor.resolve(app.root()), None, "from {from:?}");
    }
}

/// `widget` built anew in the same place in memory.
fn rebuild<W: Widget + 'static>(widget: &mut dyn Widget, new: W) {
    let old = widget.as_any_mut().and_then(|w| w.downcast_mut());
    *old.expect("a widget of this type") = new;
}

#[test]
fn a_field_deep_in_a_page_away_does_not_get_the_focus_by_its_address() {
    let (one, two, away) = (Log::default(), Log::default(), Log::default());
    let page = |log: &Log| FlexColumn::new().add_flex(Box::new(field(log)), 1.0);
    let (view, _cell) = two_pages(page(&one), page(&two));
    let mut app = app_of(view);
    click(&mut app, IN_PAGE);
    type_text(&mut app, "a");
    let children = app.root_mut().children_mut();
    let kept = attic::position(children).expect("the pages away");
    let (now, before) = children.split_at_mut(kept);
    let hidden = &mut before[0].children_mut()[0];
    std::mem::swap(&mut now[0], hidden);
    // The page too: the old one's field ends in the new one's place in memory.
    let mut new = page(&away);
    let fields = hidden.children_mut();
    rebuild(fields[0].as_mut(), field(&away));
    std::mem::swap(fields, new.children_mut());
    rebuild(hidden.as_mut(), new);
    app.layout(VIEW);
    take(&one);
    type_text(&mut app, "b");
    assert_eq!(take(&two), ["text b"]);
    assert!(one.borrow().is_empty() && away.borrow().is_empty());
}

#[test]
fn a_field_rebuilt_as_its_page_goes_leaves_the_focus_to_nobody() {
    // Whether the new one gets the old one's address or not.
    for at_its_address in [false, true] {
        let (one, two, new) = (Log::default(), Log::default(), Log::default());
        let page = |log: &Log| FlexColumn::new().add_flex(Box::new(field(log)), 1.0);
        let (view, cell) = two_pages(page(&one), page(&two));
        let mut app = app_of(view);
        click(&mut app, IN_PAGE);
        let fields = app.root_mut().children_mut()[0].children_mut();
        // Kept until the end, so that its address is not free.
        let mut _old = None;
        if at_its_address {
            rebuild(fields[0].as_mut(), field(&new));
        } else {
            _old = Some(std::mem::replace(&mut fields[0], Box::new(field(&new))));
        }
        show(&mut app, &cell, 1);
        assert!(!app.has_focus(), "{at_its_address}");
        type_text(&mut app, "b");
        assert!(two.borrow().is_empty() && new.borrow().is_empty());
    }
}

#[test]
fn the_focus_in_the_sidebar_outlives_the_page_beside_it() {
    let side = Log::default();
    let (view, cell) = two_pages(Spacer::new(), field(&Log::default()));
    let view = view.with_sidebar(Box::new(field(&side)), Rc::new(Cell::new(true)));
    let mut app = app_of(view);
    click(&mut app, IN_SIDEBAR);
    type_text(&mut app, "a");
    show(&mut app, &cell, 1);
    type_text(&mut app, "b");
    show(&mut app, &cell, 0);
    type_text(&mut app, "c");
    assert_eq!(take(&side), ["text a", "text ab", "text abc"]);
}

#[test]
fn a_focus_asked_for_goes_to_the_page_on_show() {
    use crate::focus::{request_focus, FocusId};
    let id: FocusId = 71;
    let (one, two) = (Log::default(), Log::default());
    let (view, cell) = two_pages(field(&one).with_focus_id(id), field(&two).with_focus_id(id));
    let mut app = app_of(view);
    request_focus(id);
    app.layout(VIEW);
    type_text(&mut app, "a");
    // The same id on the next page, asked for as the page is chosen.
    request_focus(id);
    show(&mut app, &cell, 1);
    type_text(&mut app, "b");
    assert_eq!(take(&one), ["text a", "done a"]);
    assert_eq!(take(&two), ["text b"]);
}

#[test]
fn a_page_away_takes_part_in_nothing() {
    let (modal, log) = listener("modal");
    let (view, cell) = two_pages(Spacer::new(), modal);
    let mut app = app_of(view);
    let quiet = |app: &mut App| {
        take(&log);
        app.layout(VIEW);
        look(app);
        assert!(!app.root().needs_draw() && app.root().next_draw_deadline().is_none());
        app.on_mouse_move(IN_PAGE.x, IN_PAGE.y);
        click(app, IN_PAGE);
        app.on_mouse_wheel(IN_PAGE.x, IN_PAGE.y, 1.0);
        app.on_key_down(Key::Char('x'), Modifiers::default());
        app.on_key_down(Key::Tab, Modifiers::default());
        app.on_file_dropped(IN_PAGE.x, IN_PAGE.y, vec!["a.txt".into()]);
        assert_eq!(take(&log), Vec::<String>::new());
        // Said to every widget, on show or not.
        app.on_window_deactivated();
        app.on_window_activated();
        assert_eq!(take(&log), ["WindowDeactivated", "WindowActivated"]);
    };
    quiet(&mut app);
    show(&mut app, &cell, 1);
    assert_eq!(take(&log), ["layout"]);
    assert!(crate::widget::active_modal_path(app.root()).is_some());
    show(&mut app, &cell, 0);
    quiet(&mut app);
}

#[test]
fn a_widget_on_show_is_found_before_one_on_a_page_away() {
    let (view, cell) = two_pages(listener("ok").0, listener("ok").0);
    let column = FlexColumn::new()
        .add_flex(Box::new(view), 1.0)
        .add(Box::new(listener("beside").0))
        .add(Box::new(SizedBox::new()));
    let (mut app, on_page) = (app_of(column), |app: &App, page: usize| {
        let found = find_widget_by_id(app.root(), "ok").expect("found");
        let shown = app.root().children()[0].children()[0].as_ref();
        assert!(std::ptr::addr_eq(found, shown), "page {page}");
    });
    on_page(&app, 0);
    show(&mut app, &cell, 1);
    on_page(&app, 1);

    // One that stands after the tabs, too.
    let (view, _) = two_pages(Spacer::new(), listener("beside").0);
    let column = FlexColumn::new()
        .add_flex(Box::new(view), 1.0)
        .add(Box::new(listener("beside").0));
    let mut app = app_of(column);
    let beside = |app: &App| app.root().children()[1].as_ref() as *const dyn Widget;
    let found = find_widget_by_id(app.root(), "beside").expect("found") as *const dyn Widget;
    assert!(std::ptr::addr_eq(found, beside(&app)));
    let there = beside(&app);
    let found = find_widget_by_id_mut(app.root_mut(), "beside").expect("found");
    assert!(std::ptr::addr_eq(&*found, there));
}

#[test]
fn the_page_and_the_sidebar_keep_their_places_among_the_children() {
    let ids = |app: &App| -> Vec<Option<String>> {
        let children = app.root().children().iter();
        children.map(|c| c.id().map(str::to_owned)).collect()
    };
    let some = |id: &str| Some(id.to_owned());
    // Whether the sidebar is attached before or after the tabs.
    for sidebar_first in [false, true] {
        let cell = Rc::new(Cell::new(0));
        let shown = Rc::new(Cell::new(true));
        let mut view = TabView::new(font()).with_active_tab_cell(Rc::clone(&cell));
        if sidebar_first {
            view = view.with_sidebar(Box::new(Spacer::new()), Rc::clone(&shown));
        }
        for id in ["a", "b", "c"] {
            view = view.add_tab(id, Box::new(listener(id).0));
        }
        if !sidebar_first {
            view = view.with_sidebar(Box::new(Spacer::new()), Rc::clone(&shown));
        }
        let mut app = app_of(view);
        for (page, id) in [(0, "a"), (2, "c"), (1, "b"), (0, "a"), (1, "b"), (2, "c")] {
            show(&mut app, &cell, page);
            assert_eq!(ids(&app), [some(id), None, None]);
            let children = app.root().children();
            assert_eq!(children[1].bounds().width, 320.0, "the sidebar");
            assert!(!children[2].is_visible());
            assert_eq!(children[2].children().len(), 2);
        }
    }
    // One page: nothing is away.
    let app = app_of(TabView::new(font()).add_tab("a", Box::new(listener("a").0)));
    assert_eq!(ids(&app), [some("a")]);
}

#[test]
fn a_page_away_shows_no_tip() {
    use crate::widgets::tooltip::{controller, set_content_factory};
    let mut tipped = Button::new("Go", font());
    tipped.set_tooltip_text(Some("Goes".to_owned()));
    let (view, cell) = two_pages(tipped, Spacer::new());
    let mut app = app_of(view);
    let _clock = crate::clock::scoped_virtual(Some(crate::clock::now()));
    // A body that needs no system font.
    set_content_factory(Some(Box::new(|_: &str| Box::new(Spacer::new()))));
    let wait = |app: &App| {
        for _ in 0..4 {
            app.update_tooltips_for_test();
            crate::clock::advance(std::time::Duration::from_secs(1));
        }
        controller::is_visible()
    };
    controller::reset();
    app.on_mouse_move(IN_PAGE.x, IN_PAGE.y);
    let on_show = wait(&app);
    controller::reset();
    show(&mut app, &cell, 1);
    let away = wait(&app);
    controller::reset();
    set_content_factory(None);
    assert_eq!((on_show, away), (true, false));
}

#[test]
fn a_window_as_a_page_is_not_raised_out_of_its_place() {
    let window = |id| Window::new(id, font(), Box::new(Spacer::new()));
    let (view, cell) = two_pages(window("a"), window("b"));
    let mut app = app_of(view);
    click(&mut app, IN_PAGE);
    assert_eq!(app.root().children()[0].type_name(), "Window");
    show(&mut app, &cell, 1);
    assert_eq!(app.root().children()[0].id(), Some("b"));
}

/// A page without a `WidgetBase`, filled by the widget it holds.
struct Plain(Listener);

fn plain(inner: impl Widget + 'static) -> (Plain, Log) {
    let (mut page, log) = listener("plain");
    page.children.push(Box::new(inner));
    (Plain(page), log)
}

impl Widget for Plain {
    crate::widgets::widget_as_any!();
    fn bounds(&self) -> Rect {
        self.0.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.0.bounds = bounds;
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.0.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.0.children
    }
    fn layout(&mut self, available: Size) -> Size {
        for child in &mut self.0.children {
            child.layout(available);
            child.set_bounds(Rect::new(0.0, 0.0, available.width, available.height));
        }
        available
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, event: &Event) -> EventResult {
        self.0.on_event(event);
        EventResult::Ignored
    }
}

/// How often the pointer came to and left the widget that wrote `log`.
fn came_and_left(log: &Log) -> (usize, usize) {
    let count = |what: &str| log.borrow().iter().filter(|e| *e == what).count();
    (count("MouseEnter"), count("MouseLeave"))
}

#[test]
fn a_plain_page_refilled_as_it_goes_leaves_the_focus_to_nobody() {
    for a_frame_between in [true, false] {
        let (one, two, new) = (Log::default(), Log::default(), Log::default());
        let (view, cell) = two_pages(plain(field(&one)).0, plain(field(&two)).0);
        let mut app = app_of(view);
        click(&mut app, IN_PAGE);
        type_text(&mut app, "a");
        assert_eq!(take(&one), ["text a"]);
        let page = app.root_mut().children_mut()[0].children_mut();
        let _old = std::mem::replace(&mut page[0], Box::new(field(&new)));
        if a_frame_between {
            app.layout(VIEW);
        }
        show(&mut app, &cell, 1);
        assert!(!app.has_focus(), "{a_frame_between}");
        type_text(&mut app, "b");
        assert_eq!(take(&two), Vec::<String>::new(), "{a_frame_between}");
        assert!(!new.borrow().contains(&"text b".to_owned()));
    }
}

#[test]
fn a_plain_page_refilled_as_it_goes_hears_the_pointer_leave_once() {
    let button = || Button::new("Go", font());
    for a_frame_between in [true, false] {
        let (page, log) = plain(button());
        let (view, cell) = two_pages(page, plain(button()).0);
        let mut app = app_of(view);
        app.on_mouse_move(IN_PAGE.x, IN_PAGE.y);
        let inside = app.root_mut().children_mut()[0].children_mut();
        let _old = std::mem::replace(&mut inside[0], Box::new(button()));
        if a_frame_between {
            app.layout(VIEW);
        }
        show(&mut app, &cell, 1);
        app.on_mouse_move(IN_PAGE.x + 1.0, IN_PAGE.y);
        assert_eq!(came_and_left(&log), (1, 1), "{a_frame_between}");
    }
}

#[test]
fn a_covered_plain_page_refilled_before_it_goes_hears_the_pointer_leave() {
    let button = || Button::new("Go", font());
    for (refilled, a_frame_between) in [(false, true), (true, true), (true, false)] {
        let (page, log) = plain(button());
        let (view, cell) = two_pages(page, plain(button()).0);
        let stack = crate::widgets::Stack::new()
            .add(Box::new(view))
            .add(Box::new(listener("over").0));
        let mut app = app_of(stack);
        app.on_mouse_move(IN_PAGE.x, IN_PAGE.y);
        let mut _old = None;
        if refilled {
            let inside = app.root_mut().children_mut()[0].children_mut()[0].children_mut();
            _old = Some(std::mem::replace(&mut inside[0], Box::new(button())));
        }
        if a_frame_between {
            app.layout(VIEW);
        }
        show(&mut app, &cell, 1);
        let case = (refilled, a_frame_between);
        assert_eq!(came_and_left(&log), (1, 1), "{case:?}");
        app.on_mouse_move(IN_PAGE.x + 1.0, IN_PAGE.y);
        show(&mut app, &cell, 0);
        app.on_mouse_move(IN_PAGE.x + 2.0, IN_PAGE.y);
        assert_eq!(came_and_left(&log), (2, 1), "{case:?}");
    }
}
