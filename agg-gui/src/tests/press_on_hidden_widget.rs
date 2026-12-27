//! A press, a hover and a flick's throw end when their widget is hidden.
//!
//! The button is still down then and its release still to come. The widget
//! hears `MouseCaptureLost` and that the pointer left it, and the release goes
//! to nobody: not to the hidden widget, which would click unseen, nor to what
//! stands in its place now, which was never pressed
//! (`widget/app/hidden.rs`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use super::touch_pan_fixtures::{scroll_at, Board, Finger};
use super::TEST_FONT;
use crate::touch_emulation::fling::any_flinging;
use crate::widgets::markdown_editing::edit_widget::RichMarkdownEditWidget;
use crate::widgets::markdown_editing::layout_style::RichLayoutFonts;
use crate::widgets::rich_text::{single_font_resolver, Block, RichDoc};
use crate::widgets::tree_view::NodeIcon;
use crate::{
    AnchorChoice, AnchorPicker, App, Button, Checkbox, Clickable, Color, ColorPicker,
    ColorWheelPicker, Conditional, DrawCtx, Event, EventResult, Font, Framebuffer, GfxCtx,
    InspectorPanel, Modifiers, MouseButton, Point, RadioButton, Rect, RichTextEdit, Scene,
    ScrollView, SegmentedControl, Size, Slider, Spacer, TabView, ToggleSwitch, TreeView, Widget,
};

const VIEW: Size = Size {
    width: 400.0,
    height: 300.0,
};
const MIDDLE: Point = Point { x: 200.0, y: 150.0 };

type Log = Rc<RefCell<Vec<String>>>;
type Shown = Rc<Cell<bool>>;

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(TEST_FONT).expect("font"))
}

/// `top`, while the cell says so, over `below`; both fill the window.
fn over(below: Box<dyn Widget>, top: Box<dyn Widget>) -> (App, Shown) {
    let shown: Shown = Rc::new(Cell::new(true));
    (over_by(&shown, below, top), shown)
}

fn over_by(shown: &Shown, below: Box<dyn Widget>, top: Box<dyn Widget>) -> App {
    super::touch_pan_fixtures::reset(1.0);
    let all = Rect::new(0.0, 0.0, VIEW.width, VIEW.height);
    let filled = |widget| Box::new(Board::new(VIEW.width, VIEW.height).place(all, widget));
    let root = Board::new(VIEW.width, VIEW.height).place(all, below).place(
        all,
        Box::new(Conditional::new(Rc::clone(shown), filled(top))),
    );
    let mut app = App::new(Box::new(root));
    app.layout(VIEW);
    app
}

fn show(app: &mut App, shown: &Shown, on: bool) {
    shown.set(on);
    app.layout(VIEW);
}

fn press(app: &mut App, button: MouseButton, at: Point) {
    app.on_mouse_down(at.x, at.y, button, Modifiers::default());
}

fn release(app: &mut App, button: MouseButton, at: Point) {
    app.on_mouse_up(at.x, at.y, button, Modifiers::default());
}

fn look(app: &mut App) -> Vec<u8> {
    let mut frame = Framebuffer::new(VIEW.width as u32, VIEW.height as u32);
    let mut ctx = GfxCtx::new(&mut frame);
    ctx.clear(Color::white());
    app.paint(&mut ctx);
    drop(ctx);
    frame.pixels().to_vec()
}

/// Takes every press and notes, by name, the pointer events it is sent.
struct Pad {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    name: &'static str,
    log: Log,
    /// Hidden by a press.
    hides: Option<Shown>,
    /// A release takes the last child out.
    drops_last: bool,
}

fn pad(name: &'static str, log: &Log) -> Pad {
    Pad {
        bounds: Rect::default(),
        children: Vec::new(),
        name,
        log: Rc::clone(log),
        hides: None,
        drops_last: false,
    }
}

impl Widget for Pad {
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
        for child in &mut self.children {
            child.layout(available);
            child.set_bounds(Rect::new(0.0, 0.0, available.width, available.height));
        }
        available
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, event: &Event) -> EventResult {
        let what = match event {
            Event::MouseDown { .. } => "down",
            Event::MouseUp { .. } => "up",
            Event::MouseMove { pos } if pos.x < 0.0 => "clear",
            Event::MouseMove { .. } => "move",
            Event::MouseCaptureLost => "lost",
            Event::MouseEnter => "enter",
            Event::MouseLeave => "leave",
            _ => return EventResult::Ignored,
        };
        self.log.borrow_mut().push(format!("{} {what}", self.name));
        match event {
            Event::MouseDown { .. } => {
                if let Some(shown) = &self.hides {
                    shown.set(false);
                }
                EventResult::Consumed
            }
            Event::MouseUp { .. } if self.drops_last => {
                self.children.pop();
                EventResult::Consumed
            }
            _ => EventResult::Ignored,
        }
    }
}

fn take(log: &Log) -> Vec<String> {
    std::mem::take(&mut *log.borrow_mut())
}

/// A checkbox that counts its changes: it goes by the release alone.
fn counting_checkbox() -> (Checkbox, Rc<Cell<u32>>) {
    let changes = Rc::new(Cell::new(0));
    let count = Rc::clone(&changes);
    let checkbox =
        Checkbox::new("Below", font(), false).on_change(move |_| count.set(count.get() + 1));
    (checkbox, changes)
}

#[test]
fn a_button_hidden_while_pressed_does_not_click() {
    let clicks = Rc::new(Cell::new(0));
    let count = Rc::clone(&clicks);
    let button = Button::new("Go", font())
        .with_focus_on_click(false)
        .on_click(move || count.set(count.get() + 1));
    let (below, changes) = counting_checkbox();
    let (mut app, shown) = over(Box::new(below), Box::new(button));
    press(&mut app, MouseButton::Left, MIDDLE);
    assert!(app.captured_path().is_some());
    show(&mut app, &shown, false);
    assert!(app.captured_path().is_none());
    release(&mut app, MouseButton::Left, MIDDLE);
    assert_eq!((clicks.get(), changes.get()), (0, 0), "nobody was clicked");
    // The next press is one like any other, on either.
    press(&mut app, MouseButton::Left, MIDDLE);
    release(&mut app, MouseButton::Left, MIDDLE);
    assert_eq!((clicks.get(), changes.get()), (0, 1));
    show(&mut app, &shown, true);
    release(&mut app, MouseButton::Left, MIDDLE);
    assert_eq!(clicks.get(), 0, "it still thinks it is pressed");
    press(&mut app, MouseButton::Left, MIDDLE);
    release(&mut app, MouseButton::Left, MIDDLE);
    assert_eq!((clicks.get(), changes.get()), (1, 1));
}

#[test]
fn a_hidden_widget_hears_its_press_and_hover_end_once() {
    let (top, below) = (Log::default(), Log::default());
    let (mut app, shown) = over(Box::new(pad("below", &below)), Box::new(pad("top", &top)));
    app.on_mouse_move(MIDDLE.x, MIDDLE.y);
    press(&mut app, MouseButton::Left, MIDDLE);
    take(&top);
    take(&below);
    show(&mut app, &shown, false);
    assert_eq!(take(&top), ["top lost", "top leave", "top clear"]);
    assert_eq!(take(&below), Vec::<String>::new(), "the pointer never left");
    app.layout(VIEW);
    // Held or not, the pointer is over what is on show.
    app.on_mouse_move(MIDDLE.x + 1.0, MIDDLE.y);
    assert_eq!(take(&below), ["below move"]);
    release(&mut app, MouseButton::Left, MIDDLE);
    assert_eq!(
        take(&below),
        ["below move"],
        "a release that is not its own"
    );
    assert_eq!(take(&top), Vec::<String>::new());
}

#[test]
fn another_buttons_press_goes_on() {
    let (top, below) = (Log::default(), Log::default());
    let (mut app, shown) = over(Box::new(pad("below", &below)), Box::new(pad("top", &top)));
    press(&mut app, MouseButton::Left, MIDDLE);
    show(&mut app, &shown, false);
    press(&mut app, MouseButton::Right, MIDDLE);
    take(&below);
    release(&mut app, MouseButton::Left, MIDDLE);
    assert!(app.captured_path().is_some(), "the right button is held");
    assert!(!take(&below).contains(&"below up".to_owned()));
    release(&mut app, MouseButton::Right, MIDDLE);
    assert!(take(&below).contains(&"below up".to_owned()));
}

#[test]
fn a_release_that_never_came_does_not_cost_the_next_one() {
    let (below, changes) = counting_checkbox();
    let (mut app, shown) = over(Box::new(below), Box::new(pad("top", &Log::default())));
    press(&mut app, MouseButton::Left, MIDDLE);
    show(&mut app, &shown, false);
    // The window lost activation, or the shell lost the release.
    for deactivated in [true, false] {
        if deactivated {
            app.on_window_deactivated();
            app.on_window_activated();
        }
        press(&mut app, MouseButton::Left, MIDDLE);
        release(&mut app, MouseButton::Left, MIDDLE);
    }
    assert_eq!(changes.get(), 2);
}

#[test]
fn a_widget_may_hide_itself_by_its_own_click_or_press() {
    // By its click, as a button in a popup or a sidebar does.
    let shown: Shown = Rc::new(Cell::new(true));
    let (hide, clicks) = (Rc::clone(&shown), Rc::new(Cell::new(0)));
    let count = Rc::clone(&clicks);
    let button = Button::new("Close", font()).on_click(move || {
        hide.set(false);
        count.set(count.get() + 1);
    });
    let (below, changes) = counting_checkbox();
    let mut app = over_by(&shown, Box::new(below), Box::new(button));
    press(&mut app, MouseButton::Left, MIDDLE);
    app.layout(VIEW);
    release(&mut app, MouseButton::Left, MIDDLE);
    app.layout(VIEW);
    assert_eq!((clicks.get(), changes.get(), shown.get()), (1, 0, false));
    press(&mut app, MouseButton::Left, MIDDLE);
    release(&mut app, MouseButton::Left, MIDDLE);
    assert_eq!((clicks.get(), changes.get()), (1, 1));

    // By its press, as a menu does: the release clicks nothing under it.
    let log = Log::default();
    let shown: Shown = Rc::new(Cell::new(true));
    let mut menu = pad("menu", &log);
    menu.hides = Some(Rc::clone(&shown));
    let (below, changes) = counting_checkbox();
    let mut app = over_by(&shown, Box::new(below), Box::new(menu));
    press(&mut app, MouseButton::Left, MIDDLE);
    app.layout(VIEW);
    release(&mut app, MouseButton::Left, MIDDLE);
    assert_eq!(changes.get(), 0);
    assert!(!take(&log).contains(&"menu up".to_owned()));
}

#[test]
fn a_row_removed_by_its_click_is_not_said_to_its_list_to_be_left() {
    let log = Log::default();
    let mut list = pad("list", &log);
    list.drops_last = true;
    // Takes its press and leaves the release to the list.
    list.children = vec![Box::new(pad("row", &Log::default()))];
    let mut app = App::new(Box::new(list));
    app.layout(VIEW);
    app.on_mouse_move(MIDDLE.x, MIDDLE.y);
    press(&mut app, MouseButton::Left, MIDDLE);
    release(&mut app, MouseButton::Left, MIDDLE);
    let heard = take(&log);
    assert!(heard.contains(&"list up".to_owned()));
    assert!(!heard.contains(&"list clear".to_owned()), "{heard:?}");
}

/// Every widget that keeps a press or a drag of its own, where to press it,
/// and whether it does something by a click (or else by a drag).
fn pressable() -> Vec<(&'static str, Box<dyn Widget>, Point, bool)> {
    let at = Point::new;
    let number = || Rc::new(Cell::new(0));
    let color = || Rc::new(Cell::new(Color::rgb(0.2, 0.4, 0.8)));
    let button = Button::new("Go", font()).with_focus_on_click(false);
    let clickable = Clickable::new(Box::new(Spacer::new()));
    let segments = SegmentedControl::new(vec!["a", "b"], number(), font());
    let anchors = AnchorPicker::new(Rc::new(Cell::new(AnchorChoice::CENTER)));
    let tabs = TabView::new(font())
        .add_tab("Page", Box::new(Spacer::new()))
        .with_sidebar(Box::new(Spacer::new()), Rc::new(Cell::new(true)));
    let mut tree = TreeView::new(font()).with_drag_enabled();
    for name in ["a", "b", "c", "d"] {
        tree.add_root(name, NodeIcon::File);
    }
    let inspector = InspectorPanel::new(font(), Rc::default(), Rc::default());
    let fonts = RichLayoutFonts {
        regular: font(),
        bold: None,
        mono: None,
    };
    let mut markdown = RichMarkdownEditWidget::new(fonts, None);
    markdown.set_markdown("one two three four").expect("loads");
    let doc = RichDoc::from_blocks(vec![Block::plain("one two three four")]);
    let rich = RichTextEdit::new(doc, single_font_resolver(font()));
    vec![
        ("button", Box::new(button), MIDDLE, true),
        ("clickable", Box::new(clickable), MIDDLE, true),
        (
            "toggle",
            Box::new(ToggleSwitch::new(false)),
            at(15.0, 290.0),
            true,
        ),
        ("segmented", Box::new(segments), at(20.0, 290.0), true),
        ("anchor", Box::new(anchors), at(20.0, 280.0), true),
        (
            "radio",
            Box::new(RadioButton::new("r", font())),
            at(10.0, 290.0),
            true,
        ),
        (
            "slider",
            Box::new(Slider::new(5.0, 0.0, 10.0, font())),
            MIDDLE,
            false,
        ),
        (
            "wheel",
            Box::new(ColorWheelPicker::new(color().get(), font())),
            at(200.0, 60.0),
            false,
        ),
        (
            "picker",
            Box::new(ColorPicker::new(color(), font())),
            at(100.0, 100.0),
            false,
        ),
        (
            "scene",
            Box::new(Scene::new(Box::new(Checkbox::new("c", font(), false)))),
            at(20.0, 280.0),
            false,
        ),
        ("tabs", Box::new(tabs), at(80.0, 150.0), false),
        ("tree", Box::new(tree), at(100.0, 10.0), false),
        ("inspector", Box::new(inspector), at(200.0, 120.0), false),
        ("markdown", Box::new(markdown), at(40.0, 20.0), false),
        ("rich text", Box::new(rich), at(40.0, 20.0), false),
    ]
}

/// The look of the widget pressed at `at`, before that and with the pointer
/// elsewhere after it; the press ends by a release, or by hiding the widget
/// for a moment.
fn looks(name: &str, widget: Box<dyn Widget>, at: Point, hide: bool) -> [Vec<u8>; 2] {
    let _clock = crate::clock::scoped_virtual(None);
    let (mut app, shown) = over(Box::new(Spacer::new()), widget);
    let settle = |app: &mut App, to: Point| {
        app.on_mouse_move(to.x, to.y);
        app.layout(VIEW);
        look(app);
        crate::clock::advance(Duration::from_secs(2));
        app.layout(VIEW);
        look(app)
    };
    if name == "picker" {
        // Its swatch, which opens the panel.
        press(&mut app, MouseButton::Left, Point::new(10.0, 10.0));
        release(&mut app, MouseButton::Left, Point::new(10.0, 10.0));
    }
    let elsewhere = Point::new(260.0, 170.0);
    let before = settle(&mut app, elsewhere);
    // No move before the press: a finger sends none.
    press(&mut app, MouseButton::Left, at);
    assert!(app.captured_path().is_some(), "{name} takes the press");
    if !hide {
        release(&mut app, MouseButton::Left, at);
    }
    show(&mut app, &shown, false);
    if hide {
        release(&mut app, MouseButton::Left, at);
    }
    show(&mut app, &shown, true);
    [before, settle(&mut app, elsewhere)]
}

#[test]
fn a_built_in_widget_comes_back_at_rest() {
    let mut wrong = Vec::new();
    for ((name, widget, at, clicked), (_, released, ..)) in pressable().into_iter().zip(pressable())
    {
        let [before, back] = looks(name, widget, at, true);
        if clicked && back != before {
            wrong.push(format!("{name} looks pressed"));
        }
        if !clicked && back != looks(name, released, at, false)[1] {
            wrong.push(format!("{name} follows the pointer"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// A lost capture is an editor's own only while it holds a drag; otherwise
/// what stands around it holds the press and has to hear.
#[test]
fn a_widget_with_no_press_of_its_own_passes_the_lost_capture_on() {
    let left = |pos: Point| Event::MouseDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    };
    let mut wrong = Vec::new();
    for (name, mut widget, at, _) in pressable() {
        widget.layout(VIEW);
        widget.set_bounds(Rect::new(0.0, 0.0, VIEW.width, VIEW.height));
        if widget.on_event(&Event::MouseCaptureLost).is_consumed() {
            wrong.push(format!("{name} at rest"));
        }
        if name != "rich text" && name != "markdown" {
            continue;
        }
        widget.on_event(&left(Point::new(at.x, VIEW.height - at.y)));
        for held in [true, false] {
            if widget.on_event(&Event::MouseCaptureLost).is_consumed() != held {
                wrong.push(format!("{name}, held: {held}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

const CONTENT: f64 = 5000.0;

/// A view of tall content, over a pad.
fn scrolling() -> (App, Shown, Log) {
    let log = Log::default();
    let content = Board::new(VIEW.width, CONTENT);
    let view = ScrollView::new(Box::new(content));
    let (app, shown) = over(Box::new(pad("below", &log)), Box::new(view));
    (app, shown, log)
}

const FINGER: Finger = Finger {
    height: VIEW.height,
};

fn frame(app: &mut App) {
    crate::clock::advance(Duration::from_millis(16));
    app.layout(VIEW);
}

/// A finger dragging up, still down.
fn drag(app: &mut App) {
    FINGER.down(app, 100.0, 50.0);
    for i in 1..=6 {
        crate::clock::advance(Duration::from_millis(16));
        FINGER.move_to(app, 100.0, 50.0 + 12.0 * f64::from(i));
    }
    crate::clock::advance(Duration::from_millis(4));
}

fn offset(app: &mut App) -> f64 {
    scroll_at(app, &[1, 0, 0]).scroll_offset()
}

/// A tap where the hidden view was reaches what is there now, and the view
/// comes back still, where it was left.
fn assert_thrown_no_more(app: &mut App, shown: &Shown, log: &Log) {
    assert!(!any_flinging());
    let left_at = offset(app);
    take(log);
    super::touch_pan_fixtures::tap_screen(app, 100.0, 150.0);
    assert!(
        take(log).contains(&"below up".to_owned()),
        "the tap is lost"
    );
    show(app, shown, true);
    frame(app);
    assert_eq!(offset(app), left_at);
    assert!(!scroll_at(app, &[1, 0, 0]).is_flinging());
}

#[test]
fn a_view_hidden_under_a_panning_finger_is_not_thrown_by_its_lift() {
    let _clock = crate::clock::scoped_virtual(None);
    let (mut app, shown, log) = scrolling();
    drag(&mut app);
    assert!(offset(&mut app) > 0.0);
    show(&mut app, &shown, false);
    FINGER.up(&mut app);
    frame(&mut app);
    assert_thrown_no_more(&mut app, &shown, &log);
}

#[test]
fn a_view_hidden_while_it_flings_stops() {
    // Hidden before the next frame after the lift, or later.
    for frames in [0, 3] {
        let _clock = crate::clock::scoped_virtual(None);
        let (mut app, shown, log) = scrolling();
        drag(&mut app);
        FINGER.up(&mut app);
        assert!(any_flinging());
        for _ in 0..frames {
            frame(&mut app);
        }
        show(&mut app, &shown, false);
        assert_thrown_no_more(&mut app, &shown, &log);
    }
}

#[test]
fn another_windows_layout_leaves_a_fling_alone() {
    let _clock = crate::clock::scoped_virtual(None);
    let (mut app, _shown, _log) = scrolling();
    let mut other = App::new(Box::new(Spacer::new()));
    drag(&mut app);
    FINGER.up(&mut app);
    other.layout(VIEW);
    let thrown_at = offset(&mut app);
    frame(&mut app);
    other.layout(VIEW);
    assert!(offset(&mut app) > thrown_at && any_flinging());
}
