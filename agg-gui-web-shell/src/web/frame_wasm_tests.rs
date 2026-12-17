//! Browser-runtime tests of the frame loop's failed-frame handling, through
//! the production wiring in `frame.rs` and `frame_run.rs`: a run that throws
//! partway, leaving the GPU state and the canvas cursor borrowed as a trap
//! does, is reported once by a microtask queued when it throws; afterwards no
//! run runs, no listener runs, and a GPU completion, the report probe and a
//! cursor sync all return without panicking. The page-hide flush alone still
//! reaches the host (its last chance to save before the reload), and skips
//! it without panicking while the app or host is borrowed.
//!
//! wasm32 only (`#[wasm_bindgen_test]`). The crate's library tests run in a
//! browser (`viewport_fit`'s test configures it): `wasm-pack test --headless
//! --chrome agg-gui-web-shell --lib`, or `cargo test --target
//! wasm32-unknown-unknown -p agg-gui-web-shell --lib` with
//! `CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER` set to `wasm-bindgen-test-runner`
//! and `CHROMEDRIVER` to a chromedriver matching the Chrome it drives. The
//! failure leaves the page stopped for good, so it is one test, in order.

use std::cell::Cell;

use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_test::wasm_bindgen_test;

use super::super::frame_run::{running, stopped};
use super::super::input::add_listener;
use super::super::lifecycle::install_page_hide;
use super::super::{sync_cursor, CONFIG, CURSOR};
use super::*;
use crate::config::WebShellConfig;

thread_local! {
    static FATAL_REPORTS: Cell<u32> = const { Cell::new(0) };
    static FRAME_FAILED_REPORTS: Cell<u32> = const { Cell::new(0) };
    static RUNS: Cell<u32> = const { Cell::new(0) };
    static LISTENER_CALLS: Cell<u32> = const { Cell::new(0) };
    static PAGE_HIDE_FLUSHES: Cell<u32> = const { Cell::new(0) };
}

/// A host that counts its page-hide flushes.
struct FlushCounter;

impl WebShellHost for FlushCounter {
    fn on_page_hide(&mut self, _app: &mut App) {
        PAGE_HIDE_FLUSHES.with(|c| c.set(c.get() + 1));
    }
}

/// An app and a counting host, as `boot` installs them.
fn install_app_and_host() {
    let app = App::new(Box::new(agg_gui::Container::new()));
    APP.with(|a| *a.borrow_mut() = Some(app));
    HOST.with(|h| *h.borrow_mut() = Some(Box::new(FlushCounter)));
}

/// Dispatches `pagehide` on the window, as the browser does on teardown.
fn dispatch_page_hide() {
    let window = web_sys::window().expect("window");
    let event = web_sys::Event::new("pagehide").expect("Event");
    window.dispatch_event(&event).expect("dispatch");
}

/// The fatal path counts its reports; no panel (there is no document).
fn install_counting_config() {
    let config = WebShellConfig::new("c")
        .with_fatal_panel(false)
        .with_on_fatal(|err| {
            FATAL_REPORTS.with(|c| c.set(c.get() + 1));
            if matches!(err, WebShellError::FrameFailed) {
                FRAME_FAILED_REPORTS.with(|c| c.set(c.get() + 1));
            }
        });
    CONFIG.with(|c| *c.borrow_mut() = Some(config));
}

/// Calls `f` from JavaScript, so an exception it throws is caught there, as
/// the browser catches one thrown out of an animation-frame callback.
fn call_from_js(f: impl FnMut() + 'static) -> Result<JsValue, JsValue> {
    let callback = Closure::<dyn FnMut()>::new(f);
    let function: &js_sys::Function = callback.as_ref().unchecked_ref();
    function.call0(&JsValue::NULL)
}

/// Lets the microtasks queued so far run.
async fn drain_microtasks() {
    wasm_bindgen_futures::JsFuture::from(js_sys::Promise::resolve(&JsValue::NULL))
        .await
        .expect("a resolved promise");
}

fn count_run() -> NextTick {
    RUNS.with(|r| r.set(r.get() + 1));
    NextTick::Sleep
}

#[wasm_bindgen_test]
async fn a_frame_cut_short_stops_the_page_once_and_nothing_panics_after() {
    install_counting_config();
    install_app_and_host();
    install_page_hide();
    let target = web_sys::EventTarget::new().expect("EventTarget");
    add_listener(&target, "probe", |_: web_sys::Event| {
        LISTENER_CALLS.with(|c| c.set(c.get() + 1));
    });
    let event = web_sys::Event::new("probe").expect("Event");

    // Firefox can process queued microtasks inside a WebGL call when
    // navigating away. Drain just the tasks queued by this run before
    // returning from its body, while the guard is still active.
    #[wasm_bindgen::prelude::wasm_bindgen(inline_js = "
        const pending = [];
        let original;
        export function holdTasks() {
            original = globalThis.queueMicrotask;
            globalThis.queueMicrotask = cb => pending.push(cb);
        }
        export function flushTasks() {
            globalThis.queueMicrotask = original;
            for (const cb of pending.splice(0)) cb();
        }
    ")]
    extern "C" {
        #[wasm_bindgen::prelude::wasm_bindgen(js_name = holdTasks)]
        fn hold_tasks();
        #[wasm_bindgen::prelude::wasm_bindgen(js_name = flushTasks)]
        fn flush_tasks();
    }
    hold_tasks();
    assert_eq!(
        guarded(|| {
            flush_tasks();
            NextTick::Frame
        }),
        NextTick::Frame
    );
    assert!(running(), "a nested microtask stopped a live frame");
    assert_eq!(FATAL_REPORTS.with(Cell::get), 0);

    // A run that finishes is no failure.
    assert_eq!(guarded(count_run), NextTick::Sleep);
    drain_microtasks().await;
    assert_eq!(RUNS.with(Cell::get), 1);
    assert_eq!(FATAL_REPORTS.with(Cell::get), 0);
    assert!(running());
    target.dispatch_event(&event).expect("dispatch");
    assert_eq!(
        LISTENER_CALLS.with(Cell::get),
        1,
        "listeners run while the page runs"
    );
    dispatch_page_hide();
    assert_eq!(PAGE_HIDE_FLUSHES.with(Cell::get), 1, "the host flushes");

    // A frame submitted before the failure, whose completion comes after it.
    let ticket = IN_FLIGHT.with(|f| {
        let mut f = f.borrow_mut();
        f.reset();
        f.enable_report_probes(true);
        f.submitted(web_time::Instant::now())
    });

    // A run that throws partway, holding the GPU state and the cursor as
    // `paint` and the tick's cursor refresh do: a JavaScript exception (or a
    // trap) skips the destructors, so both stay borrowed for good.
    let thrown = call_from_js(|| {
        guarded(|| {
            GPU.with(|g| std::mem::forget(g.borrow_mut()));
            CURSOR.with(|c| std::mem::forget(c.borrow_mut()));
            wasm_bindgen::throw_str("a frame threw partway")
        });
    });
    let error = thrown.expect_err("the run threw");
    assert_eq!(
        js_sys::Error::from(error).message().as_string().as_deref(),
        Some("a frame threw partway"),
        "the browser sees the original exception"
    );
    assert_eq!(
        FATAL_REPORTS.with(Cell::get),
        0,
        "found after the callback, not in it"
    );

    drain_microtasks().await;
    assert_eq!(FATAL_REPORTS.with(Cell::get), 1, "reported once");
    assert_eq!(FRAME_FAILED_REPORTS.with(Cell::get), 1, "as a failed frame");
    assert!(stopped());

    // Nothing runs again, and nothing reports again.
    assert_eq!(guarded(count_run), NextTick::Sleep);
    drain_microtasks().await;
    assert_eq!(RUNS.with(Cell::get), 1, "no run after a failed one");
    assert_eq!(FATAL_REPORTS.with(Cell::get), 1);

    // Late callbacks do nothing and never panic on the borrowed state.
    frame_finished(ticket);
    assert_eq!(
        IN_FLIGHT.with(|f| f.borrow().in_flight()),
        1,
        "a completion after a failed frame changes nothing"
    );
    send_report_probe();
    target.dispatch_event(&event).expect("dispatch");
    assert_eq!(
        LISTENER_CALLS.with(Cell::get),
        1,
        "listeners do nothing once stopped"
    );

    // The page-hide flush still reaches the host after the failure, and is
    // skipped, without panicking, while the app or the host is borrowed.
    dispatch_page_hide();
    assert_eq!(
        PAGE_HIDE_FLUSHES.with(Cell::get),
        2,
        "the host still flushes after a failed frame"
    );
    APP.with(|a| {
        let _held = a.borrow_mut();
        dispatch_page_hide();
    });
    HOST.with(|h| {
        let _held = h.borrow_mut();
        dispatch_page_hide();
    });
    assert_eq!(
        PAGE_HIDE_FLUSHES.with(Cell::get),
        2,
        "skipped while borrowed"
    );
    let not_a_canvas: web_sys::HtmlCanvasElement = js_sys::Object::new().unchecked_into();
    sync_cursor(&not_a_canvas);
    assert_eq!(FATAL_REPORTS.with(Cell::get), 1);
}
