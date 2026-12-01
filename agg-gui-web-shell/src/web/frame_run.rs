//! The bracket around every tick and work run of the frame loop
//! ([`super::frame`]): the page's [`FrameGuard`] (its rules are in
//! [`crate::frame_guard`]), the microtask that checks each run finished, the
//! one report of a run that did not, and [`running`], which every DOM
//! listener of the shell ([`super::input`], [`super::lifecycle`],
//! [`super::wake_sources`], [`super::sensors`], the keyboard) and every GPU
//! completion asks before it does anything.
//!
//! After a run fails, the cells it held (the GPU state, the app and host, the
//! canvas cursor, the frames-in-flight gate, the scheduler's "in a tick"
//! flag) may stay borrowed for good, so nothing reaches them again: a
//! listener returns at once, and the loop asks for no further frame. The one
//! exception is the page-hide flush ([`super::lifecycle::install_page_hide`]):
//! it reaches the app and host only through `try_borrow_mut`, and it is the
//! host's last chance to save settings before the reload the failure asks
//! for.

use std::cell::RefCell;

use wasm_bindgen::closure::Closure;
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::JsCast;

use super::report_fatal;
use crate::error::WebShellError;
use crate::frame_guard::{Entry, FrameGuard};
use crate::frame_schedule::NextTick;

#[wasm_bindgen]
extern "C" {
    /// The global `queueMicrotask`: a window, a worker and Node.js all have
    /// it, so the check needs no `window`.
    #[wasm_bindgen(js_name = queueMicrotask)]
    fn queue_microtask(callback: &js_sys::Function);
}

thread_local! {
    /// Notices a tick or work run that never finished ([`crate::frame_guard`]).
    static FRAME_GUARD: FrameGuard = const { FrameGuard::new() };
    /// The microtask queued as each run begins to check that it finished,
    /// made once and reused.
    static SETTLE: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) };
}

/// Runs one tick or work run inside [`FRAME_GUARD`]: nothing runs once a run
/// has failed, and the loop sleeps for good.
pub(super) fn guarded(run: impl FnOnce() -> NextTick) -> NextTick {
    match FRAME_GUARD.with(|g| g.begin()) {
        Entry::Run => {}
        Entry::PreviousFailed => {
            report_failed_frame();
            return NextTick::Sleep;
        }
        Entry::Stopped => return NextTick::Sleep,
    }
    queue_settle_check();
    let next = run();
    FRAME_GUARD.with(|g| g.end());
    next
}

/// Queues the microtask that checks the run now starting finished
/// ([`crate::frame_guard`]).
fn queue_settle_check() {
    SETTLE.with(|s| {
        let Ok(mut settle) = s.try_borrow_mut() else {
            return;
        };
        let callback = settle.get_or_insert_with(|| {
            Closure::new(|| {
                if FRAME_GUARD.with(|g| g.settle()) {
                    report_failed_frame();
                }
            })
        });
        queue_microtask(callback.as_ref().unchecked_ref());
    });
}

/// A run was cut short: report it once. Touches neither the GPU nor
/// anything the run may still hold borrowed.
fn report_failed_frame() {
    report_fatal(&WebShellError::FrameFailed);
}

/// Whether completions and a rebuilt device may still touch the GPU.
pub(super) fn gpu_usable() -> bool {
    FRAME_GUARD.with(|g| g.gpu_usable())
}

/// Whether the page still runs: `false` once a run has failed, when every
/// listener of the shell does nothing.
pub(super) fn running() -> bool {
    FRAME_GUARD.with(|g| !g.is_stopped())
}

/// Whether a run has failed, for the browser tests of the frame loop.
#[cfg(test)]
pub(super) fn stopped() -> bool {
    FRAME_GUARD.with(|g| g.is_stopped())
}
