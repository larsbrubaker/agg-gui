//! A draw deadline a host asks for in `on_frame` outlives the paint that
//! follows it, so a timer re-armed there keeps a reactive page ticking.
//!
//! Drives the shell's own frame start (`host::start_frame`) and the real
//! `App::paint` into a software framebuffer, on the virtual clock: time moves
//! only where a test says the frame took some, which is when a deadline can
//! come due in the middle of it.

use std::time::Duration;

use agg_gui::animation::{self, request_draw_after};
use agg_gui::{clock, App, Framebuffer, GfxCtx, Size};

use crate::host::{start_frame, Frame, WebShellHost};

const TICK: Duration = Duration::from_millis(200);
const W: u32 = 32;
const H: u32 = 32;

/// Re-arms its repaint timer every frame, as a progress display does.
struct TimerHost {
    rearm: bool,
}

impl WebShellHost for TimerHost {
    fn on_frame(&mut self, _app: &mut App, _frame: &Frame) {
        if self.rearm {
            request_draw_after(TICK);
        }
    }
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn new_app() -> App {
    animation::take_layout_request();
    let mut app = App::new(Box::new(agg_gui::SizedBox::new()));
    app.layout(Size::new(f64::from(W), f64::from(H)));
    animation::take_layout_request();
    animation::reset_draw_signals();
    app
}

/// One painted frame that takes `took` between `on_frame` and `App::paint`
/// (surface work, layout).
fn paint_frame(app: &mut App, host: &mut TimerHost, took: Duration) {
    let frame = Frame {
        width: W,
        height: H,
        device_scale: 1.0,
        duration: Duration::ZERO,
        index: 1,
        needs_layout: false,
        input_since_last_frame: false,
    };
    start_frame(host, app, &frame);
    clock::advance(took);
    let mut fb = Framebuffer::new(W, H);
    app.paint(&mut GfxCtx::new(&mut fb));
}

/// The frame the due timer itself caused: nothing read `wants_draw` since the
/// deadline passed (another pending request answers it before it looks at deadlines),
/// so the old deadline is still pending when `on_frame` asks for the next.
#[test]
fn timer_rearmed_while_the_old_deadline_is_due_stays_armed() {
    let _clock = clock::scoped_virtual(None);
    let mut app = new_app();
    request_draw_after(ms(50));
    clock::advance(ms(60));
    let next = clock::now() + TICK;
    paint_frame(&mut app, &mut TimerHost { rearm: true }, Duration::ZERO);
    assert!(
        !app.wants_draw(),
        "the due deadline was served by the frame"
    );
    assert_eq!(
        app.next_draw_deadline(),
        Some(next),
        "the next tick is armed"
    );
}

/// A frame painted for another reason just before the timer is due: the
/// re-arm folds into the pending deadline, which comes due before the paint.
#[test]
fn timer_folded_into_a_deadline_that_comes_due_mid_frame_still_wakes() {
    let _clock = clock::scoped_virtual(None);
    let mut app = new_app();
    let mut host = TimerHost { rearm: true };
    request_draw_after(ms(50));
    clock::advance(ms(45));
    paint_frame(&mut app, &mut host, ms(10));
    assert!(
        app.wants_draw(),
        "the deadline still gets a frame of its own"
    );
    let next = clock::now() + TICK;
    paint_frame(&mut app, &mut host, Duration::ZERO);
    assert!(!app.wants_draw(), "one more frame, not a repaint loop");
    assert_eq!(app.next_draw_deadline(), Some(next));
}

/// A frame slower than the timer: the deadline asked for in `on_frame` is
/// already past when the paint starts.
#[test]
fn timer_shorter_than_the_frame_still_wakes() {
    let _clock = clock::scoped_virtual(None);
    let mut app = new_app();
    paint_frame(&mut app, &mut TimerHost { rearm: true }, TICK + ms(50));
    assert!(app.wants_draw(), "the overdue tick gets a frame");
}

/// A cancellable draw asked for in `on_frame` is served by a later frame too.
#[test]
fn scheduled_draw_due_mid_frame_is_not_served_by_that_frame() {
    let _clock = clock::scoped_virtual(None);
    let mut app = new_app();
    let watchdog = animation::schedule_draw_after(ms(50));
    paint_frame(&mut app, &mut TimerHost { rearm: false }, ms(60));
    assert!(app.wants_draw(), "due after the frame began");
    assert!(!watchdog.is_pending());
}

/// A due deadline nobody re-arms costs one frame, then the loop sleeps.
#[test]
fn due_deadline_nobody_rearms_is_served_once() {
    let _clock = clock::scoped_virtual(None);
    let mut app = new_app();
    let watchdog = animation::schedule_draw_after(ms(50));
    request_draw_after(ms(50));
    clock::advance(ms(60));
    paint_frame(&mut app, &mut TimerHost { rearm: false }, ms(5));
    assert!(!app.wants_draw());
    assert_eq!(app.next_draw_deadline(), None);
    assert!(!watchdog.is_pending());
}
