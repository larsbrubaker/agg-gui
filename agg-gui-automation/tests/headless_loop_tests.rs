//! Rust-only tests of a long-running headless loop's idle wait
//! (`src/driver/headless_loop.rs`): a `HeadlessParker` woken from another
//! thread, by its deadline, and by agg-gui's host waker (a worker's redraw
//! request or `ui_thread` post), and `HeadlessDriver::next_wake_at`, the
//! deadline such a loop parks until.
//!
//! The host waker is process-global and every `ui_thread` post runs it, so
//! the tests that drive an app here hold [`SERIAL`]: while the host-waker
//! test parks, no other test of this binary posts anything. They share the
//! main `ui_thread` queue too, so each leaves it empty when it is done
//! ([`unbind_leaving_nothing_queued`]).

use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use agg_gui::ui_thread;
use agg_gui_automation::driver::FRAME_INTERVAL;
use agg_gui_automation::{
    ClockPolicy, FrameKind, HeadlessDriver, HeadlessParker, IdleWait, ProbeWidget, UiDriver,
};

/// Long enough that a park ending this early must have been woken.
const PATIENCE: Duration = Duration::from_secs(10);

/// Held by the tests that post to a `ui_thread` queue or install the host
/// waker; see the module docs.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|p| p.into_inner())
}

/// End this thread's time as a UI thread with nothing left on its queue.
/// A driver binds the process's main queue when no other thread holds it,
/// and unbinding passes that queue on with whatever is still queued; work a
/// test left there (a delayed post, a post made after its last frame) would
/// show up in the next test's `idle_wait` and `next_wake_at`.
fn unbind_leaving_nothing_queued() {
    ui_thread::reset_for_tests();
    ui_thread::unbind_current_thread();
}

fn real_clock_driver() -> HeadlessDriver {
    HeadlessDriver::with_clock(
        Box::new(ProbeWidget::new("root")),
        40,
        30,
        ClockPolicy::Real,
    )
}

#[test]
fn rust_only_a_wake_from_another_thread_unparks_promptly() {
    let parker = HeadlessParker::new();
    let waker = parker.waker();
    let started = Instant::now();
    let sender = thread::spawn(move || {
        thread::sleep(Duration::from_millis(50));
        waker.wake();
    });
    let woken = parker.park_until(Some(started + PATIENCE));
    sender.join().expect("the waking thread ends");
    assert!(woken, "the wake, not the deadline, ended the park");
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn rust_only_a_wake_before_the_park_is_not_lost() {
    let parker = HeadlessParker::new();
    parker.waker().wake();
    let started = Instant::now();
    assert!(parker.park_until(Some(started + PATIENCE)));
    assert!(started.elapsed() < Duration::from_secs(2));
    // The wake is used up: the next park waits for its deadline.
    assert!(!parker.park_until(Some(Instant::now() + Duration::from_millis(20))));
}

#[test]
fn rust_only_a_deadline_unparks_without_a_wake() {
    let parker = HeadlessParker::new();
    let started = Instant::now();
    let woken = parker.park_until(Some(started + Duration::from_millis(60)));
    assert!(!woken);
    assert!(started.elapsed() >= Duration::from_millis(60));
}

#[test]
fn rust_only_a_redraw_request_from_a_worker_wakes_the_parker_through_the_host_waker() {
    let _serial = serial();
    let mut driver = real_clock_driver();
    driver.pump(FrameKind::Forced);
    assert!(
        driver.is_idle(),
        "nothing is pending before the worker asks"
    );
    let queue = ui_thread::current_queue();
    let parker = HeadlessParker::new();
    let guard = parker.install_host_waker();

    let started = Instant::now();
    let worker_queue = queue.clone();
    let worker = thread::spawn(move || {
        thread::sleep(Duration::from_millis(50));
        // A worker asking the UI thread it serves for a redraw.
        worker_queue.signal_async_state_change();
    });
    let woken = parker.park_until(Some(started + PATIENCE));
    worker.join().expect("the worker ends");
    assert!(woken, "the host waker woke the parker");
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(!driver.is_idle(), "the woken loop sees the redraw request");

    // Without the guard the host waker no longer reaches the parker. (The
    // driver's own frames post nothing, so no wake is left over to consume.)
    drop(guard);
    let worker_queue = queue.clone();
    thread::spawn(move || worker_queue.run_on_idle(|| ()))
        .join()
        .expect("the worker ends");
    assert!(!parker.park_until(Some(Instant::now() + Duration::from_millis(50))));

    drop(driver);
    unbind_leaving_nothing_queued();
}

#[test]
fn rust_only_next_wake_at_is_the_apps_next_scheduled_draw_or_queued_work() {
    let _serial = serial();
    let mut driver = real_clock_driver();
    driver.pump(FrameKind::Forced);

    let asked = Instant::now();
    agg_gui::animation::request_draw_after(Duration::from_millis(400));
    let draw = driver.next_wake_at().expect("a scheduled draw is a wake");
    assert!(draw >= asked + Duration::from_millis(400));
    assert!(draw <= Instant::now() + Duration::from_millis(400));

    // Queued work due sooner than the draw comes first.
    let asked = Instant::now();
    ui_thread::run_on_idle_after(Duration::from_millis(100), || ());
    let work = driver.next_wake_at().expect("queued work is a wake");
    assert!(work >= asked + Duration::from_millis(100));
    assert!(work < draw);

    drop(driver);
    unbind_leaving_nothing_queued();
}

#[test]
fn rust_only_idle_wait_pumps_for_a_draw_and_parks_for_a_frame_while_only_busy() {
    let _serial = serial();
    let mut driver = real_clock_driver();
    driver.pump(FrameKind::Forced);
    assert_eq!(
        driver.idle_wait(),
        IdleWait::ParkUntil(None),
        "nothing pending"
    );

    agg_gui::animation::request_draw();
    assert_eq!(driver.idle_wait(), IdleWait::PumpNow, "a draw is wanted");
    driver.pump(FrameKind::Reactive);

    // Background work alone parks, at most one frame interval, rather than
    // pumping back to back while the worker runs.
    driver.set_background_busy(Box::new(|_| true));
    assert!(!driver.is_idle());
    let asked = Instant::now();
    let IdleWait::ParkUntil(Some(until)) = driver.idle_wait() else {
        panic!("a busy driver that wants no draw parks with a deadline");
    };
    assert!(until >= asked && until <= Instant::now() + FRAME_INTERVAL);

    // A draw scheduled after the cap does not stretch the park past it.
    agg_gui::animation::request_draw_after(Duration::from_secs(5));
    let asked = Instant::now();
    let IdleWait::ParkUntil(Some(capped)) = driver.idle_wait() else {
        panic!("a draw that is not yet due still parks");
    };
    assert!(capped >= asked && capped <= Instant::now() + FRAME_INTERVAL);

    drop(driver);
    unbind_leaving_nothing_queued();
}
