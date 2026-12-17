//! The bracket around every tick and work run of the frame loop
//! ([`super::frame`]): the page's [`FrameGuard`] (its rules are in
//! [`crate::frame_guard`]), the exception boundary around a run, the
//! single report of a failed run, and [`running`], which every DOM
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

use std::cell::Cell;

use wasm_bindgen::closure::{Closure, ScopedClosure};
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
}

/// Runs one tick or work run inside [`FRAME_GUARD`]: nothing runs once a run
/// has failed, and the loop sleeps for good.
pub(super) fn guarded(run: fn() -> NextTick) -> NextTick {
    match FRAME_GUARD.with(|g| g.begin()) {
        Entry::Run => {}
        Entry::PreviousFailed => {
            report_failed_frame();
            return NextTick::Sleep;
        }
        Entry::Stopped => return NextTick::Sleep,
    }
    // Firefox may process microtasks during a WebGL call on reload. Only
    // a thrown exception or trap at this JS boundary proves the callback
    // was interrupted. A normal return needs no deferred check.
    let next = Cell::new(NextTick::Sleep);
    let invoke = || next.set(run());
    let result = {
        let callback = ScopedClosure::<dyn Fn()>::borrow(&invoke);
        let function: &js_sys::Function = callback.as_ref().unchecked_ref();
        function.call0(&wasm_bindgen::JsValue::UNDEFINED)
    };
    if let Err(error) = result {
        // Report after the callback unwinds, and preserve the original
        // exception and stack for the browser. The guard stays armed.
        let settle = Closure::once_into_js(|| {
            if FRAME_GUARD.with(|g| g.settle()) {
                report_failed_frame();
            }
        });
        queue_microtask(settle.unchecked_ref());
        wasm_bindgen::throw_val(error);
    }
    FRAME_GUARD.with(|g| g.end());
    next.get()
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
