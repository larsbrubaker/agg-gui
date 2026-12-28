//! Browser test of how the shell gets tilt where the platform asks the user
//! first (iOS), through the public `start`: one tap that is allowed starts the
//! readings, whoever asked for it, and after a refusal the shell asks
//! again only when the app does, and says that it was refused. (Safari keeps a refusal and answers it without
//! asking; here the page forgets it, to see that the shell called.)
//!
//! The browser running this has no such permission, so the page is given one
//! that answers as Safari's does: outside a finished tap it only says what was
//! already decided, and refuses to ask (`NotAllowedError`); a finger coming
//! down is not a finished tap.
//!
//! wasm32 only, and in its own test binary: `start` claims the page once. Run as
//! `device_destroyed.rs` is; it needs WebGL2 only.

#![cfg(target_arch = "wasm32")]

use agg_gui_web_shell::agg_gui::{tilt, App, Container};
use agg_gui_web_shell::{start, Backend, WebShellConfig, WebShellHost};
use wasm_bindgen::JsValue;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

struct Host;

impl WebShellHost for Host {}

/// Runs `code` in the page and returns what it returns.
fn js(code: &str) -> JsValue {
    js_sys::Function::new_no_args(code)
        .call0(&JsValue::NULL)
        .expect("the page's script runs")
}

/// Resolves after `ms` milliseconds.
async fn sleep(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window()
            .expect("window")
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms)
            .expect("setTimeout");
    });
    wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .expect("timer");
}

/// Waits up to two seconds for `done`.
async fn wait_for(done: impl Fn() -> bool) -> bool {
    for _ in 0..100 {
        if done() {
            return true;
        }
        sleep(20).await;
    }
    done()
}

/// Forgets every earlier answer; the user will give `answer` when asked.
fn user_will_say(answer: &str) {
    tilt::set_enabled(false);
    js(&format!(
        "tiltTest.decided = null; tiltTest.answer = '{answer}'; tiltTest.prompts = 0;"
    ));
}

/// How often the user was shown the question.
fn prompts() -> f64 {
    js("return tiltTest.prompts").as_f64().expect("a count")
}

/// A finger taps the canvas: only its lifting is a finished tap.
fn tap() {
    js("const canvas = document.getElementById('tilt-canvas');
        const pointer = type => canvas.dispatchEvent(new PointerEvent(type,
            { bubbles: true, pointerId: 7, pointerType: 'touch', clientX: 9, clientY: 9 }));
        pointer('pointerdown');
        pointer('pointerup');
        tiltTest.tapped = true;
        canvas.dispatchEvent(new Event('touchend', { bubbles: true, cancelable: true }));
        tiltTest.tapped = false;");
}

fn lean() {
    js("dispatchEvent(new DeviceOrientationEvent('deviceorientation', { beta: 30, gamma: 10 }))");
}

#[wasm_bindgen_test]
async fn one_allowed_tap_starts_tilt_and_a_refusal_can_be_asked_again() {
    js("const canvas = document.createElement('canvas');
        canvas.id = 'tilt-canvas';
        canvas.style = 'width:64px;height:64px';
        document.body.append(canvas);
        window.tiltTest = { decided: null, answer: 'granted', prompts: 0, tapped: false };
        DeviceOrientationEvent.requestPermission = async () => {
            if (tiltTest.decided) return tiltTest.decided;
            if (!tiltTest.tapped) throw new DOMException('needs a tap', 'NotAllowedError');
            tiltTest.prompts += 1;
            return tiltTest.decided = tiltTest.answer;
        };");
    let config = WebShellConfig::new("tilt-canvas")
        .with_backend(Backend::WebGl2)
        .with_fatal_panel(false);
    start(config, |_| Ok((App::new(Box::new(Container::new())), Host))).expect("the shell starts");
    sleep(300).await;

    // The app asked inside a tap of its own, was allowed, and says so by
    // requesting tilt: nothing more is needed of the user.
    user_will_say("granted");
    js("tiltTest.decided = 'granted'");
    tilt::request_enable();
    assert!(
        wait_for(tilt::is_enabled).await,
        "tilt already allowed starts without another tap"
    );
    lean();
    assert!(tilt::reading().is_some(), "and its readings arrive");

    // The shell asks for the app: one tap, one question.
    user_will_say("granted");
    tilt::request_enable();
    sleep(200).await;
    assert!(!tilt::is_enabled() && prompts() == 0.0, "nobody has tapped");
    tap();
    assert!(wait_for(tilt::is_enabled).await, "one tap is enough");
    assert_eq!(prompts(), 1.0);

    // Refused: later taps leave the user alone until the app wants tilt again.
    user_will_say("denied");
    tilt::request_enable();
    sleep(200).await;
    tap();
    sleep(200).await;
    assert!(!tilt::is_enabled() && prompts() == 1.0);
    assert!(tilt::is_refused(), "the app can say so");
    // Safari has kept that answer: asking again finds it without a tap.
    tilt::request_enable();
    assert!(wait_for(tilt::is_refused).await, "still refused");
    assert_eq!(prompts(), 1.0);
    // Used up here, so the taps below find nobody waiting.
    tap();
    sleep(200).await;
    js("tiltTest.decided = null; tiltTest.answer = 'granted'");
    tap();
    sleep(200).await;
    assert_eq!(prompts(), 1.0, "a refusal is not nagged");
    tilt::request_enable();
    sleep(200).await;
    assert!(!tilt::is_refused(), "undecided is not refused");
    tap();
    assert!(wait_for(tilt::is_enabled).await, "a later tap asks again");
    assert!(!tilt::is_refused());
}
