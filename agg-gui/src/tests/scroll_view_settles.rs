//! A [`ScrollView`] whose content is TALLER where it has more width, as a
//! picture scaled to its row is, beside a `Solid` bar that takes its room from
//! the content. At some heights no layout agrees with itself: at the full
//! width the content overflows and brings the bar, and beside the bar it fits
//! and sends the bar away. The view then shows the bar and keeps the content
//! beside it, layout after layout, and works that out anew each time.
//!
//! The room a bar takes from ordinary content is in `scroll_solid_reserve`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::{
    DrawCtx, Event, EventResult, Framebuffer, GfxCtx, Modifiers, MouseButton, Point, Rect,
    ScrollBarKind, ScrollBarProperties, ScrollBarStyle, ScrollBarVisibility, ScrollView, Size,
    Widget,
};

const BAR: f64 = 15.0;
const WIDTH: f64 = 200.0;

/// How tall content is at a width.
type Height = fn(f64) -> f64;

/// A picture twice as wide as it is tall: 100 tall at the full width of the
/// view and 92.5 beside the bar.
const PICTURE: Height = |width| width / 2.0;
/// Words that wrap: 95 tall at the full width and about 102.7 beside the bar.
const WORDS: Height = |width| 19_000.0 / width;

fn solid() -> ScrollBarStyle {
    ScrollBarStyle {
        bar_width: BAR,
        floating_width: BAR,
        outer_margin: 0.0,
        inner_margin: 0.0,
        kind: ScrollBarKind::Solid,
        edge_guard: 0.0,
        ..ScrollBarStyle::default()
    }
}

/// Content whose height follows its width, and which notes each width it is
/// laid out at.
struct Content {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    /// Its own width, or that it is offered.
    width: Option<f64>,
    height: Rc<Cell<Height>>,
    offered: Rc<RefCell<Vec<f64>>>,
}

impl Widget for Content {
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, b: Rect) {
        self.bounds = b;
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }
    fn layout(&mut self, available: Size) -> Size {
        self.offered.borrow_mut().push(available.width);
        let width = self.width.unwrap_or(available.width);
        Size::new(width, (self.height.get())(width))
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _e: &Event) -> EventResult {
        EventResult::Ignored
    }
}

struct Setup {
    view: ScrollView,
    height: Rc<Cell<Height>>,
    offered: Rc<RefCell<Vec<f64>>>,
}

fn setup(height: Height, width: Option<f64>) -> Setup {
    let height = Rc::new(Cell::new(height));
    let offered = Rc::default();
    let content = Content {
        bounds: Rect::default(),
        children: Vec::new(),
        width,
        height: Rc::clone(&height),
        offered: Rc::clone(&offered),
    };
    let view = ScrollView::new(Box::new(content))
        .horizontal(width.is_some())
        .with_style(solid())
        .with_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded);
    Setup {
        view,
        height,
        offered,
    }
}

impl Setup {
    /// The bars and the content's place after one layout in `height`.
    fn lay_out(&mut self, height: f64) -> (ScrollBarProperties, Rect) {
        self.offered.borrow_mut().clear();
        self.view.layout(Size::new(WIDTH, height));
        let content = self.view.children()[0].bounds();
        (self.view.scroll_bar_properties(), content)
    }

    /// The width the content was last laid out at.
    fn last_offered(&self) -> f64 {
        *self.offered.borrow().last().expect("a layout")
    }
}

#[test]
fn a_picture_that_fits_only_beside_the_bar_stays_beside_it() {
    let mut s = setup(PICTURE, None);
    for height in [93.0, 95.0, 99.5] {
        for layout in 0..6 {
            let (bars, content) = s.lay_out(height);
            let at = format!("{height}, layout {layout}: {bars:?}");
            assert!(bars.vertical.showing, "{at}");
            assert_eq!(bars.vertical.reserved, BAR, "{at}");
            assert_eq!(bars.viewport, Rect::new(0.0, 0.0, WIDTH - BAR, height));
            assert_eq!(s.last_offered(), WIDTH - BAR, "{at}");
            assert_eq!((content.width, content.height), (WIDTH - BAR, 92.5), "{at}");
            assert_eq!(bars.vertical.content, 92.5, "{at}");
            // All of it is seen, so there is nothing to scroll to.
            assert_eq!(s.view.max_scroll_value(), 0.0, "{at}");
            assert_eq!(content.y, (height - 92.5).round(), "{at}");
        }
    }
}

#[test]
fn the_bar_kept_for_a_picture_is_painted_with_a_thumb_as_long_as_its_track() {
    let mut s = setup(PICTURE, None);
    let (bars, _) = s.lay_out(95.0);
    let (track, thumb) = (bars.vertical.track, bars.vertical.thumb);
    assert_eq!(track, Rect::new(WIDTH - BAR, 0.0, BAR, 95.0));
    assert!((thumb.height - track.height).abs() < 0.01, "{thumb:?}");
    assert_eq!(bars.vertical.fade_target, 1.0);

    let mut frame = Framebuffer::new(WIDTH as u32, 95);
    s.view.paint_overlay(&mut GfxCtx::new(&mut frame));
    let inked = |x: usize| frame.pixels()[(47 * WIDTH as usize + x) * 4 + 3] > 0;
    assert!(inked(192), "the bar is painted");
    assert!(!inked(100), "and nothing over the picture");
    assert_eq!(s.view.scroll_bar_properties().vertical.opacity, 1.0);
}

#[test]
fn a_wheel_and_a_press_on_the_bar_kept_for_a_picture_move_nothing() {
    let mut s = setup(PICTURE, None);
    let (_, before) = s.lay_out(95.0);
    let pos = Point::new(192.0, 20.0);
    for event in [
        Event::MouseMove { pos },
        Event::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        },
        Event::MouseMove {
            pos: Point::new(192.0, 70.0),
        },
        Event::MouseUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        },
        Event::MouseWheel {
            pos,
            delta_y: -3.0,
            delta_x: 0.0,
            modifiers: Modifiers::default(),
        },
    ] {
        s.view.on_event(&event);
        assert_eq!(s.view.children()[0].bounds(), before, "{event:?}");
    }
    assert_eq!(s.lay_out(95.0).1, before);
}

#[test]
fn the_bar_goes_as_soon_as_a_layout_agrees_without_it() {
    // The view grows until the picture fits at the full width.
    let mut s = setup(PICTURE, None);
    assert!(s.lay_out(95.0).0.vertical.showing);
    let (bars, content) = s.lay_out(100.0);
    assert!(!bars.vertical.showing, "{bars:?}");
    assert_eq!((content.width, content.height), (WIDTH, 100.0));

    // The view shrinks until the picture overflows beside the bar as well.
    assert!(s.lay_out(95.0).0.vertical.showing);
    let (bars, _) = s.lay_out(90.0);
    assert!(bars.vertical.showing);
    assert_eq!(s.view.max_scroll_value(), 2.5);
}

#[test]
fn a_bar_kept_for_a_picture_is_not_remembered() {
    // Words that fit at the full width but not beside a bar: a view that has
    // shown no bar shows none, and so does one that kept a bar just before.
    let mut fresh = setup(WORDS, None);
    let expected = fresh.lay_out(97.0);
    assert!(!expected.0.vertical.showing);

    let mut s = setup(PICTURE, None);
    assert!(s.lay_out(97.0).0.vertical.showing);
    s.height.set(WORDS);
    let (bars, content) = s.lay_out(97.0);
    assert_eq!(bars.viewport, expected.0.viewport);
    assert_eq!(bars.vertical.showing, expected.0.vertical.showing);
    assert_eq!(content, expected.1);
}

#[test]
fn content_that_agrees_is_laid_out_no_more_often_than_it_takes() {
    let widths = |s: &Setup| s.offered.borrow().clone();
    // It fits at the full width.
    let mut s = setup(PICTURE, None);
    s.lay_out(120.0);
    assert_eq!(widths(&s), [WIDTH]);
    // It overflows at either width: once to see that, and beside the bar.
    let mut s = setup(PICTURE, None);
    s.lay_out(50.0);
    assert_eq!(widths(&s), [WIDTH, WIDTH - BAR]);
    s.lay_out(50.0);
    assert_eq!(widths(&s), [WIDTH - BAR]);
}

#[test]
fn a_view_that_scrolls_sideways_never_depends_on_its_own_bars() {
    // The content is offered no width there, so a bar can't change its height,
    // whichever of the two it brings.
    for width in [150.0, 190.0, 210.0] {
        for height in 60..130 {
            let mut s = setup(PICTURE, Some(width));
            let first = s.lay_out(f64::from(height));
            assert_eq!(s.offered.borrow().len(), 1, "{width} in {height}");
            for _ in 0..4 {
                assert_eq!(s.lay_out(f64::from(height)), first, "{width} in {height}");
            }
        }
    }
}
