//! Promises the crate starts and doesn't wait for (wasm, the web host in
//! `web/` and the worker in `worker/`): each still gets a rejection handler,
//! because a promise that rejects with none is reported by the page as an
//! unhandled rejection, an error in the app's crash reports.
//!
//! The microphone (`web/mic.rs`) starts its `AudioContext` inside the tap
//! and closes it whenever its session ends, so a close can land while that
//! resume is pending (the browser then rejects the resume: "Closed before
//! resume completed") or on a context already closed (the close rejects).
//! Both are `InvalidStateError`s and mean only that the context is gone,
//! which is what the caller wanted: [`settle_quietly`] lets those pass and
//! warns in the console of any other failure, so a real one still shows.
//! [`mark_handled`] is for a promise whose failure is reported where it is
//! awaited, when nothing may be left to await it.
//!
//! Each handler is a `JsFuture` awaited on a spawned task: its callbacks
//! are freed once the promise settles, so nothing leaks per call.

use js_sys::Promise;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::DomException;

/// The error name of an `AudioContext` call on a closed (or closing)
/// context.
const INVALID_STATE: &str = "InvalidStateError";

/// Let `started` (a promise, or the error its call threw) run to its end
/// unawaited: an [`expected`] failure passes, any other is a console
/// warning naming `what` ("closing the microphone's audio").
pub(crate) fn settle_quietly(what: &'static str, started: Result<Promise, JsValue>) {
    match started {
        Ok(promise) => {
            // Made here, not in the task: its handler is attached now,
            // before the promise can reject.
            let settled = JsFuture::from(promise);
            wasm_bindgen_futures::spawn_local(async move {
                if let Err(err) = settled.await {
                    warn_unexpected(what, &err);
                }
            });
        }
        Err(err) => warn_unexpected(what, &err),
    }
}

/// Handle `promise`'s rejection without a word: for a promise whose failure
/// is reported where it is awaited, which may never happen (its session
/// ended first, and with it any need to know). Only the microphone has one.
#[cfg(feature = "provider")]
pub(crate) fn mark_handled(promise: &Promise) {
    let settled = JsFuture::from(promise.clone());
    wasm_bindgen_futures::spawn_local(async move {
        let _ = settled.await;
    });
}

/// Whether `err` only says the context was already gone: an
/// `InvalidStateError`.
pub(crate) fn expected(err: &JsValue) -> bool {
    err.dyn_ref::<DomException>()
        .is_some_and(|e| e.name() == INVALID_STATE)
}

fn warn_unexpected(what: &'static str, err: &JsValue) {
    if !expected(err) {
        web_sys::console::warn_2(&format!("agg-gui-whistle: {what} failed:").into(), err);
    }
}
