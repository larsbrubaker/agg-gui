//! A cached `Label` that a parent measures at trial sizes keeps its cache, and
//! still re-rasters for every change the frame actually paints.
//!
//! A parent that measures its label before sizing it (MatterCAD's `ChromeTab`
//! lays its tab pill out at width 0, then at a huge width, then at the room it
//! gets) calls `Label::layout` and `Label::set_bounds` once per pass, so the
//! label passes through sizes it is never painted at. Its cached bitmap
//! (`widget/backbuffer.rs`) is judged by what the frame paints: the label
//! compares the size and wrapped lines it was painted with against its current
//! ones when the framework asks for its cache before the raster decision
//! (`widgets/label/raster_state.rs`). These tests pin both halves: trial passes
//! that end where they started cost no raster, and a real change (a new wrap
//! width, a sub-pixel wider box for centred text, a narrower ellipsized line,
//! a text set during a measuring pass, a re-wrap inside the same box) paints
//! what a fresh label in that final state paints, pixel for pixel. A paint
//! that did not fill the bitmap (while unbuffered, or by a parent's hand)
//! never stands in for the bitmap's own raster.
//!
//! Each test's thread is a UI thread on a queue of its own
//! (`ui_thread::mark_current_thread_as_ui_thread_with_own_queue`) and
//! `agg_gui::paint_work` counts rasters per thread, so parallel tests never
//! see each other's work. [`painted_frame`] does what a host frame does: drain
//! the queue, lay out (which runs the parent's passes), paint.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use agg_gui::animation::clear_draw_request;
use agg_gui::ui_thread;
use agg_gui::{
    paint_work, App, Color, DrawCtx, Event, EventResult, Font, Framebuffer, GfxCtx, Label,
    LabelAlign, Rect, Size, Widget,
};

const FONT_BYTES: &[u8] = include_bytes!("../../demo/assets/CascadiaCode.ttf");

const VIEWPORT: Size = Size {
    width: 240.0,
    height: 160.0,
};

/// The width of a measuring pass that leaves the label all the room it wants.
const HUGE: f64 = 1.0e6;

/// The measuring passes `ChromeTab` makes before the one it sizes by.
const CHROME_TAB_TRIALS: [f64; 2] = [0.0, HUGE];

/// Where the tab puts its label.
const LABEL_X: f64 = 8.0;
const LABEL_Y: f64 = 40.0;

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(FONT_BYTES).expect("test font"))
}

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
        ctx.clear(Color::white());
        app.paint(&mut ctx);
    }
    (fb, paint_work().since(before).backbuffer_rasters)
}

/// How the tab sizes its label after a pass.
#[derive(Clone, Copy)]
enum Fit {
    /// The size the label measured, as `ChromeTab`'s pill does.
    Measured,
    /// The width the pass offered, at the measured height: a stretched label.
    Offered,
    /// This box after the final pass, whatever the label measured.
    Fixed(f64, f64),
}

/// The tab's controls a test changes between frames.
#[derive(Clone)]
struct TabControls {
    /// The width the final pass offers the label.
    room: Rc<Cell<f64>>,
    /// A text the huge measuring pass sets on the label, when `Some`.
    mid_pass_text: Rc<RefCell<Option<String>>>,
}

/// A parent that lays its one cached label out once per entry of `trials`,
/// calling `set_bounds` with what each pass measured, then once more at its
/// room, sizing the label by `fit`.
struct TrialLayoutTab {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    trials: Vec<f64>,
    fit: Fit,
    controls: TabControls,
}

impl TrialLayoutTab {
    fn label_mut(&mut self) -> &mut Label {
        self.children[0]
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<Label>())
            .expect("the tab's child is a Label")
    }
}

impl Widget for TrialLayoutTab {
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
        let room = self.controls.room.get();
        let passes: Vec<f64> = self.trials.iter().copied().chain([room]).collect();
        let last = passes.len() - 1;
        let fit = self.fit;
        let mid_pass_text = self.controls.mid_pass_text.borrow().clone();
        for (pass, width) in passes.into_iter().enumerate() {
            let label = self.label_mut();
            if width == HUGE {
                if let Some(text) = &mid_pass_text {
                    label.set_text(text.as_str());
                }
            }
            let used = label.layout(Size::new(width, available.height));
            let (w, h) = match fit {
                Fit::Fixed(w, h) if pass == last => (w, h),
                Fit::Offered => (width, used.height),
                _ => (used.width, used.height),
            };
            label.set_bounds(Rect::new(LABEL_X, LABEL_Y, w, h));
        }
        available
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
}

/// An app whose root is a [`TrialLayoutTab`] over `label`, given `room`.
fn tab_app(label: Label, trials: &[f64], fit: Fit, room: f64) -> (App, TabControls) {
    let controls = TabControls {
        room: Rc::new(Cell::new(room)),
        mid_pass_text: Rc::new(RefCell::new(None)),
    };
    let tab = TrialLayoutTab {
        bounds: Rect::default(),
        children: vec![Box::new(label.with_has_backbuffer(true))],
        trials: trials.to_vec(),
        fit,
        controls: controls.clone(),
    };
    (App::new(Box::new(tab)), controls)
}

fn label(text: &str) -> Label {
    Label::new(text, font())
        .with_font_size(14.0)
        .with_color(Color::black())
}

const WRAPPED_TEXT: &str = "the part drag moves every tab across the chrome";

fn wrapped_label() -> Label {
    label(WRAPPED_TEXT).with_wrap(true)
}

fn ellipsis_label() -> Label {
    label("a tab title far too long for its pill").with_ellipsis_if_clipped(true)
}

fn centred_label() -> Label {
    label("centred").with_align(LabelAlign::Center)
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
         from a fresh label in its final state"
    );
}

// ── Trial passes that end where they started cost no raster ──────────────────

#[test]
fn a_label_measured_at_trial_sizes_paints_from_its_cache() {
    let _ui = OwnUiThread::new();
    let cases: Vec<(&str, Label, Fit, f64)> = vec![
        (
            "a single-line label",
            label("Part drag"),
            Fit::Measured,
            200.0,
        ),
        ("a wrapped label", wrapped_label(), Fit::Offered, 150.0),
        ("an ellipsized label", ellipsis_label(), Fit::Measured, 90.0),
        ("a centred label", centred_label(), Fit::Offered, 150.5),
    ];
    for (what, label, fit, room) in cases {
        let (mut app, _controls) = tab_app(label, &CHROME_TAB_TRIALS, fit, room);
        let (_, first) = painted_frame(&mut app);
        assert_eq!(first, 1, "setup: the first frame rasters {what} once");
        for frame in 1..=3 {
            let (_, rasters) = painted_frame(&mut app);
            assert_eq!(
                rasters, 0,
                "frame {frame} after warm-up: {what} measured at widths 0 and \
                 {HUGE} before its room re-rastered {rasters} backbuffers; its \
                 text and final size never changed, so it must paint from its cache"
            );
        }
    }
}

// ── A real change still re-rasters ───────────────────────────────────────────

/// Warms `make()`'s label in a tab at `before_room`, applies `change` to the
/// tab's controls, and checks the next frame re-rasters and paints what a
/// fresh tab built by `make()` with `change` applied before its first frame
/// paints.
fn assert_change_shows(
    what: &str,
    make: impl Fn() -> Label,
    trials: &[f64],
    fit: Fit,
    before_room: f64,
    change: impl Fn(&TabControls),
) {
    let _ui = OwnUiThread::new();
    let (mut reference_app, reference_controls) = tab_app(make(), trials, fit, before_room);
    change(&reference_controls);
    let (reference, _) = painted_frame(&mut reference_app);

    let (mut app, controls) = tab_app(make(), trials, fit, before_room);
    painted_frame(&mut app);
    let (before, _) = painted_frame(&mut app);
    change(&controls);
    let (shown, rasters) = painted_frame(&mut app);
    assert!(
        rasters >= 1,
        "{what}: the frame after the change must re-raster"
    );
    assert_shows_change(what, &before, &shown, &reference);
}

#[test]
fn a_wrapped_label_given_a_new_width_matches_a_fresh_one() {
    assert_change_shows(
        "a wrapped label narrowed from 200 to 130",
        wrapped_label,
        &CHROME_TAB_TRIALS,
        Fit::Offered,
        200.0,
        |c| c.room.set(130.0),
    );
}

#[test]
fn a_centred_label_a_sub_pixel_wider_matches_a_fresh_one() {
    // 150.2 and 150.6 both round up to a 151-pixel bitmap: only the text's
    // centring moves.
    assert_change_shows(
        "a centred label widened from 150.2 to 150.6",
        centred_label,
        &CHROME_TAB_TRIALS,
        Fit::Offered,
        150.2,
        |c| c.room.set(150.6),
    );
}

#[test]
fn a_narrowed_ellipsis_label_matches_a_fresh_one() {
    assert_change_shows(
        "an ellipsized label narrowed from 200 to 90",
        ellipsis_label,
        &CHROME_TAB_TRIALS,
        Fit::Measured,
        200.0,
        |c| c.room.set(90.0),
    );
}

#[test]
fn a_text_set_in_a_measuring_pass_and_left_matches_a_fresh_one() {
    assert_change_shows(
        "a label whose text the huge measuring pass changed",
        || label("Part drag"),
        &CHROME_TAB_TRIALS,
        Fit::Measured,
        200.0,
        |c| *c.mid_pass_text.borrow_mut() = Some("Assembly".to_string()),
    );
}

#[test]
fn a_wrapped_label_re_wrapped_inside_the_same_box_matches_a_fresh_one() {
    // One pass, into a box that does not change: only the line breaks move.
    assert_change_shows(
        "a wrapped label re-wrapped from 200 to 140 inside a 220 x 80 box",
        wrapped_label,
        &[],
        Fit::Fixed(220.0, 80.0),
        200.0,
        |c| c.room.set(140.0),
    );
}

// ── The bitmap's record comes from the paint that filled it ──────────────────

/// The label the tab of `app` lays out.
fn tab_label(app: &mut App) -> &mut Label {
    app.root_mut().children_mut()[0]
        .as_any_mut()
        .and_then(|any| any.downcast_mut::<Label>())
        .expect("the tab's child is a Label")
}

/// Warms a centred label 150.2 wide, lets `between` paint it 150.6 wide some
/// way other than into its bitmap (both sizes are 151-pixel bitmaps), then
/// checks the next frame at 150.6 paints what a fresh label at 150.6 paints.
fn assert_bitmap_follows_its_own_raster(what: &str, between: impl Fn(&mut App, &TabControls)) {
    let _ui = OwnUiThread::new();
    let (mut reference_app, _) = tab_app(centred_label(), &CHROME_TAB_TRIALS, Fit::Offered, 150.6);
    let (reference, _) = painted_frame(&mut reference_app);

    let (mut app, controls) = tab_app(centred_label(), &CHROME_TAB_TRIALS, Fit::Offered, 150.2);
    painted_frame(&mut app);
    let (before, _) = painted_frame(&mut app);
    between(&mut app, &controls);
    controls.room.set(150.6);
    let (shown, _) = painted_frame(&mut app);
    assert_shows_change(what, &before, &shown, &reference);
}

#[test]
fn a_label_painted_unbuffered_at_a_new_width_re_rasters_once_buffered_again() {
    assert_bitmap_follows_its_own_raster(
        "a label painted directly at 150.6 while unbuffered, then buffered again",
        |app, controls| {
            tab_label(app).buffered = false;
            controls.room.set(150.6);
            painted_frame(app);
            tab_label(app).buffered = true;
        },
    );
}

#[test]
fn a_label_painted_by_hand_at_a_new_width_re_rasters_its_bitmap() {
    assert_bitmap_follows_its_own_raster("a label a parent painted by hand at 150.6", |app, _| {
        let label = tab_label(app);
        let b = label.bounds();
        label.set_bounds(Rect::new(b.x, b.y, 150.6, b.height));
        let mut fb = Framebuffer::new(200, 40);
        let mut ctx = GfxCtx::new(&mut fb);
        label.paint(&mut ctx);
    });
}
