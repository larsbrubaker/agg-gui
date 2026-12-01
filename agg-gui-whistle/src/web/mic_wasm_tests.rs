//! Browser tests of the microphone's (`mic.rs`) `AudioContext` promises:
//! releasing a session's microphone never leaves the page an unhandled
//! promise rejection, whether its context's resume from the tap is still
//! pending (the browser rejects it: "Closed before resume completed") or
//! its context is already closed (the close rejects). Each test listens for
//! the window's `unhandledrejection` while it drops a real [`Mic`].
//!
//! No microphone is needed: a context made without `getUserMedia`, outside
//! a user gesture, stays suspended, so the resume [`tap_context`] starts is
//! still pending when the context closes, as when a user cancels during the
//! permission prompt.
//!
//! wasm32 only (`#[wasm_bindgen_test]`, in a browser): `cargo test --target
//! wasm32-unknown-unknown -p agg-gui-whistle --lib` with
//! `CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER` set to
//! `wasm-bindgen-test-runner` (the version of the `wasm-bindgen` in
//! `Cargo.lock`) and `CHROMEDRIVER` to a chromedriver matching the Chrome it
//! drives, or `wasm-pack test --headless --chrome agg-gui-whistle --lib`.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use js_sys::{Promise, Reflect};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};
use web_sys::{AudioContext, AudioContextState, DomException, Event};

use super::{js_text, model_rate_context, tap_context, Chunker, Mic};
use crate::settle;

wasm_bindgen_test_configure!(run_in_browser);

/// The window's unhandled rejections while it lives, by reason.
struct Rejections {
    reasons: Rc<RefCell<Vec<String>>>,
    listener: Closure<dyn FnMut(Event)>,
}

impl Rejections {
    fn listen() -> Self {
        let reasons = Rc::new(RefCell::new(Vec::new()));
        let seen = reasons.clone();
        let listener = Closure::<dyn FnMut(Event)>::new(move |e: Event| {
            let reason = Reflect::get(&e, &"reason".into()).unwrap_or(JsValue::UNDEFINED);
            seen.borrow_mut().push(js_text(&reason));
        });
        window()
            .add_event_listener_with_callback(
                "unhandledrejection",
                listener.as_ref().unchecked_ref(),
            )
            .expect("listen for unhandled rejections");
        Self { reasons, listener }
    }

    fn reasons(&self) -> Vec<String> {
        self.reasons.borrow().clone()
    }
}

impl Drop for Rejections {
    fn drop(&mut self) {
        let _ = window().remove_event_listener_with_callback(
            "unhandledrejection",
            self.listener.as_ref().unchecked_ref(),
        );
    }
}

fn window() -> web_sys::Window {
    web_sys::window().expect("a window")
}

async fn sleep(ms: i32) {
    let timer = Promise::new(&mut |resolve, _| {
        window()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms)
            .expect("a timer");
    });
    JsFuture::from(timer).await.expect("the timer fires");
}

/// Wait until `ctx` has closed (at most 3 s), then long enough for the
/// browser to report a rejection nothing handled.
async fn settle_after_close(ctx: &AudioContext) {
    for _ in 0..150 {
        if ctx.state() == AudioContextState::Closed {
            break;
        }
        sleep(20).await;
    }
    assert_eq!(ctx.state(), AudioContextState::Closed, "the context closes");
    sleep(250).await;
}

/// A session's microphone on `ctx`, before its stream arrives.
fn mic_on(ctx: AudioContext) -> Mic {
    let rate = ctx.sample_rate() as u32;
    Mic {
        session: 1,
        ctx,
        live: None,
        chunker: Rc::new(RefCell::new(Chunker {
            shared: Weak::new(),
            session: 1,
            rate,
            buffer: Vec::new(),
            chunk: 4_000,
            level: 0.0,
            drain_at: None,
        })),
    }
}

#[wasm_bindgen_test]
async fn closing_the_microphone_while_its_resume_is_pending_leaves_no_unhandled_rejection() {
    let rejections = Rejections::listen();
    let ctx = tap_context().expect("an AudioContext");
    // Outside a user gesture the resume waits: still pending at the close.
    assert_ne!(ctx.state(), AudioContextState::Running);
    drop(mic_on(ctx.clone()));
    settle_after_close(&ctx).await;
    assert_eq!(rejections.reasons(), Vec::<String>::new());
}

#[wasm_bindgen_test]
async fn releasing_a_microphone_whose_context_is_already_closed_leaves_no_unhandled_rejection() {
    let rejections = Rejections::listen();
    let ctx = model_rate_context().expect("an AudioContext");
    JsFuture::from(ctx.close().expect("close"))
        .await
        .expect("the first close succeeds");
    // Closing it again rejects: the release must handle that too.
    drop(mic_on(ctx.clone()));
    settle_after_close(&ctx).await;
    assert_eq!(rejections.reasons(), Vec::<String>::new());
}

/// A closed context's `InvalidStateError` is what releasing a microphone
/// expects; anything else is a real failure, which goes to the console.
#[wasm_bindgen_test]
fn only_an_invalid_state_is_an_expected_failure() {
    let closed = DomException::new_with_message_and_name(
        "Closed before resume completed",
        "InvalidStateError",
    )
    .expect("a DOMException");
    let other = DomException::new_with_message_and_name("no audio device", "NotSupportedError")
        .expect("a DOMException");
    assert!(settle::expected(&closed.into()));
    assert!(!settle::expected(&other.into()));
    assert!(!settle::expected(&JsValue::from_str("InvalidStateError")));
}
