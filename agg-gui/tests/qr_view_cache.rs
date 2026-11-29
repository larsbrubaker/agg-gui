//! A cached `QrView` shows what it is about to paint: a text source written
//! with no wake and no other invalidation, or a sub-pixel resize, shows on the
//! next frame that paints the view, and a wake that changed nothing it shows
//! leaves its cache alone.
//!
//! `QrView` (`widgets/qr_view.rs`) paints into a CPU backbuffer
//! (`widget/backbuffer.rs`) and compares the text and size its bitmap was
//! painted for with the current ones when the framework asks for its cache
//! before the raster decision (`widget/paint/offscreen.rs`). That covers every
//! input to its pixels, so it answers `Widget::depends_on_async_state` with
//! `false` while it has no children, and a worker's wake costs it no raster.
//! Its user is demo-ui's screen share, whose shell writes the phone URL into
//! the shared cell once it knows it. Here the view is the App's root, so every
//! frame paints it; under a clean retained layer a writer outside event
//! dispatch also signals the change, which `src/tests/async_state_retained_layer.rs`
//! covers.
//!
//! Each test's thread is a UI thread on a queue of its own
//! (`ui_thread::mark_current_thread_as_ui_thread_with_own_queue`), and its
//! workers wake it through that queue's handle, so parallel tests never see
//! each other's wakes; `agg_gui::paint_work` counts rasters per thread too.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use agg_gui::animation::clear_draw_request;
use agg_gui::ui_thread;
use agg_gui::{
    paint_work, App, Color, DrawCtx, Event, EventResult, Framebuffer, GfxCtx, QrView, Rect, Size,
    Widget,
};

const VIEWPORT: Size = Size {
    width: 240.0,
    height: 160.0,
};

const FIRST_URL: &str = "https://example.com/?host=first";
const LATER_URL: &str = "https://example.com/?host=a-peer-id-known-later";

/// The calling test thread as a UI thread bound to a fresh queue of its own,
/// starting idle, until dropped (also when an assertion fails).
struct OwnUiThread;

impl OwnUiThread {
    fn new() -> Self {
        ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
        clear_draw_request();
        OwnUiThread
    }
}

impl Drop for OwnUiThread {
    fn drop(&mut self) {
        ui_thread::unbind_current_thread();
    }
}

/// One host frame: drain the UI queue as the shells do before painting, lay
/// out, paint into a fresh framebuffer. Returns the framebuffer and the
/// backbuffer rasters the frame did.
fn painted_frame(app: &mut App) -> (Framebuffer, u64) {
    let before = paint_work();
    ui_thread::invoke_pending_actions();
    app.layout(VIEWPORT);
    let mut fb = Framebuffer::new(VIEWPORT.width as u32, VIEWPORT.height as u32);
    {
        let mut ctx = GfxCtx::new(&mut fb);
        ctx.clear(Color::rgb(0.5, 0.5, 0.5));
        app.paint(&mut ctx);
    }
    (fb, paint_work().since(before).backbuffer_rasters)
}

/// Paints `app` twice; the second frame must paint from its cache.
fn warm(app: &mut App, what: &str) -> Framebuffer {
    painted_frame(app);
    let (fb, rasters) = painted_frame(app);
    assert_eq!(
        rasters, 0,
        "setup: {what} paints a frame after nothing happened from its cache, \
         but {rasters} backbuffers rastered"
    );
    fb
}

/// `shown` must be pixel for pixel what a fresh app in the final state paints
/// (`reference`), and `before` must not be, so the change is visible.
fn assert_shows_change(
    what: &str,
    before: &Framebuffer,
    shown: &Framebuffer,
    reference: &Framebuffer,
) {
    assert!(
        before.pixels() != reference.pixels(),
        "setup: {what}: the change must change what is painted"
    );
    let differing = shown
        .pixels()
        .chunks_exact(4)
        .zip(reference.pixels().chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(
        differing, 0,
        "{what}: the frame must show the change, but {differing} pixels differ \
         from a fresh QrView in its final state"
    );
}

#[test]
fn a_text_source_written_with_no_wake_shows_the_next_frame() {
    let _ui = OwnUiThread::new();
    let (reference, _) = painted_frame(&mut App::new(Box::new(QrView::new(LATER_URL))));

    let source = Rc::new(RefCell::new(FIRST_URL.to_string()));
    let view = QrView::new("").with_text_source(Rc::clone(&source));
    let mut app = App::new(Box::new(view));
    let before = warm(&mut app, "a QrView on a text source");

    // The shell learns its URL: it writes the cell, and nothing else happens.
    *source.borrow_mut() = LATER_URL.to_string();
    let (shown, _) = painted_frame(&mut app);
    assert_shows_change(
        "a QrView whose text source was written",
        &before,
        &shown,
        &reference,
    );
}

/// A parent that lays its one child out at `side` x `side`, a size that need
/// not be whole pixels, placed at a whole-pixel offset.
struct SizedHost {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    side: Rc<Cell<f64>>,
}

impl Widget for SizedHost {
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
        let side = self.side.get();
        for child in &mut self.children {
            child.layout(Size::new(side, side));
            child.set_bounds(Rect::new(10.0, 10.0, side, side));
        }
        available
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
}

fn sized_app(side: f64) -> (App, Rc<Cell<f64>>) {
    let side = Rc::new(Cell::new(side));
    let host = SizedHost {
        bounds: Rect::default(),
        children: vec![Box::new(QrView::new(FIRST_URL))],
        side: Rc::clone(&side),
    };
    (App::new(Box::new(host)), side)
}

#[test]
fn a_qr_view_resized_by_a_sub_pixel_amount_matches_a_fresh_one() {
    let _ui = OwnUiThread::new();
    // 120.2 and 120.6 both round up to a 121-pixel bitmap: only the modules'
    // placement inside it moves.
    let (mut reference_app, _) = sized_app(120.6);
    let (reference, _) = painted_frame(&mut reference_app);

    let (mut app, side) = sized_app(120.2);
    let before = warm(&mut app, "a QrView 120.2 wide");
    side.set(120.6);
    let (shown, _) = painted_frame(&mut app);
    assert_shows_change(
        "a QrView resized from 120.2 to 120.6",
        &before,
        &shown,
        &reference,
    );
}

/// Wakes this UI thread from a worker, through its queue's handle, with a
/// change no widget's setters saw.
fn signal_from_worker() {
    let queue = ui_thread::current_queue();
    std::thread::spawn(move || queue.signal_async_state_change())
        .join()
        .expect("worker signals");
}

#[test]
fn a_qr_view_paints_from_its_cache_after_a_wake() {
    let _ui = OwnUiThread::new();
    let source = Rc::new(RefCell::new(FIRST_URL.to_string()));
    let view = QrView::new("").with_text_source(Rc::clone(&source));
    let mut app = App::new(Box::new(view));
    warm(&mut app, "a QrView on a text source");

    signal_from_worker();
    let (_, rasters) = painted_frame(&mut app);
    assert_eq!(
        rasters, 0,
        "after a worker's wake that changed nothing it shows, a cached QrView \
         re-rastered {rasters} backbuffers; it must paint from its cache"
    );
    assert!(
        !app.root().depends_on_async_state(),
        "a QrView with no children opts out of async-state re-rasters"
    );
}

#[test]
fn a_qr_view_with_a_pushed_child_follows_async_state_changes() {
    let _ui = OwnUiThread::new();
    let mut app = App::new(Box::new(QrView::new(FIRST_URL)));
    warm(&mut app, "a QrView");
    app.root_mut()
        .children_mut()
        .push(Box::new(QrView::new("a child")));
    assert!(
        app.root().depends_on_async_state(),
        "a QrView with a child painting into its cache must follow the epoch"
    );
}

#[test]
fn a_qr_view_whose_source_is_busy_being_written_counts_it_changed() {
    let _ui = OwnUiThread::new();
    let source = Rc::new(RefCell::new(FIRST_URL.to_string()));
    let view = QrView::new("").with_text_source(Rc::clone(&source));
    let mut app = App::new(Box::new(view));
    warm(&mut app, "a QrView on a text source");
    assert!(
        app.root_mut()
            .backbuffer_cache_mut()
            .is_some_and(|cache| !cache.dirty),
        "setup: the warmed view's cache is clean and its record current"
    );

    // A handler holding the cell for writing while the cache is asked for
    // (`mark_dirty` during dispatch, or the raster decision).
    let _writing = source.borrow_mut();
    assert!(
        app.root_mut()
            .backbuffer_cache_mut()
            .is_some_and(|cache| cache.dirty),
        "a source busy being written must count as changed, so the cache is dropped"
    );
}
