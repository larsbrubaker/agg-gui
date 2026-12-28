//! Device-sensor plumbing for the web shell: tilt (`deviceorientation`)
//! and gamepad polling.
//!
//! Moved here from `demo-wgpu/src/web_shell/sensors.rs` when the demo's
//! shell became this crate. Everything here feeds the platform-agnostic
//! `agg_gui::tilt` / `agg_gui::gamepad` state that apps read, and asks for
//! a repaint via [`crate::web::mark_dirty`]. Entry points: the rAF tick
//! ([`super::frame`]) runs [`service_tilt_requests`] + [`poll_gamepads`]
//! (and [`super::platform`] reads [`screen_angle_degrees`] for its
//! fullscreen orientation lock), and the canvas listeners in
//! [`super::input`] run [`service_tilt_permission_gesture`] where a press
//! counts as the user's own act: as a mouse button goes down, and as a finger
//! lifts (one coming down is refused), so iOS will show its permission prompt.

use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;

use super::mark_dirty;

thread_local! {
    /// Set while the app wants tilt but the platform gates the sensor
    /// behind a permission prompt that must run inside a user gesture
    /// (iOS 13+). The next gesture services it.
    static TILT_PERMISSION_WAIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether the page's one sensor listener is installed.
    static TILT_LISTENING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The display's rotation relative to the device's natural
/// orientation, in degrees — folds the sensor's device-frame readings
/// into screen space so apps never care how the phone is held.
pub(super) fn screen_angle_degrees() -> f64 {
    web_sys::window()
        .and_then(|w| w.screen().ok())
        .map(|s| s.orientation().angle().unwrap_or(0) as f64)
        .unwrap_or(0.0)
}

/// Starts the readings; again, it only says they are on.
fn install_tilt_listener() {
    if TILT_LISTENING.with(|c| c.get()) {
        agg_gui::tilt::set_enabled(true);
        return;
    }
    let Some(window) = web_sys::window() else {
        return;
    };
    let cb = Closure::<dyn FnMut(web_sys::DeviceOrientationEvent)>::new(
        |e: web_sys::DeviceOrientationEvent| {
            if !super::frame_run::running() {
                return;
            }
            let (Some(beta), Some(gamma)) = (e.beta(), e.gamma()) else {
                return;
            };
            // Rotate the device-frame (gamma = lean right, beta = lean
            // toward the user) into screen space by the display angle.
            let a = screen_angle_degrees().to_radians();
            let sx = gamma * a.cos() + beta * a.sin();
            let sy = -gamma * a.sin() + beta * a.cos();
            agg_gui::tilt::set_reading(sx, sy);
            mark_dirty();
        },
    );
    let _ =
        window.add_event_listener_with_callback("deviceorientation", cb.as_ref().unchecked_ref());
    cb.forget();
    TILT_LISTENING.with(|c| c.set(true));
    agg_gui::tilt::set_enabled(true);
}

/// Tells the app the answer was no, and draws it.
fn refuse_tilt() {
    agg_gui::tilt::set_refused();
    mark_dirty();
}

/// iOS 13+ puts `DeviceOrientationEvent.requestPermission` on the
/// constructor; its presence means the sensor is permission-gated.
fn device_orientation_needs_permission() -> bool {
    js_sys::Reflect::get(&js_sys::global(), &"DeviceOrientationEvent".into())
        .ok()
        .filter(|c| !c.is_undefined())
        .and_then(|c| js_sys::Reflect::get(&c, &"requestPermission".into()).ok())
        .map(|f| f.is_function())
        .unwrap_or(false)
}

/// rAF-side: consume an app tilt request — install immediately where no
/// permission is needed or it was already given (the page may have asked in a
/// tap of its own), otherwise leave the prompt to the next gesture.
pub(super) fn service_tilt_requests() {
    if !agg_gui::tilt::take_enable_request() {
        return;
    }
    if device_orientation_needs_permission() {
        // Armed before the answer comes, so a tap meanwhile is not wasted.
        TILT_PERMISSION_WAIT.with(|c| c.set(true));
        wasm_bindgen_futures::spawn_local(async {
            // Outside a gesture this tells what was decided and never prompts.
            match ask_tilt_permission().await {
                TiltAnswer::Granted => {
                    TILT_PERMISSION_WAIT.with(|c| c.set(false));
                    install_tilt_listener();
                }
                TiltAnswer::Denied => refuse_tilt(),
                TiltAnswer::NotAsked => {}
            }
        });
    } else {
        install_tilt_listener();
    }
}

/// Gesture-side: run the iOS permission prompt inside the user gesture it
/// demands, then install the listener on "granted". A user who says no is
/// asked again only when the app next requests tilt; a browser that did not
/// take this for a gesture gets the next one.
pub(super) fn service_tilt_permission_gesture() {
    if !TILT_PERMISSION_WAIT.with(|c| c.replace(false)) {
        return;
    }
    // Called here, not in the task: a gesture ends with its event.
    let answer = ask_tilt_permission();
    wasm_bindgen_futures::spawn_local(async move {
        match answer.await {
            TiltAnswer::Granted => install_tilt_listener(),
            TiltAnswer::Denied => refuse_tilt(),
            TiltAnswer::NotAsked => {
                TILT_PERMISSION_WAIT.with(|c| c.set(!agg_gui::tilt::is_enabled()));
            }
        }
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TiltAnswer {
    Granted,
    Denied,
    /// The browser would not show the prompt: it saw no user gesture.
    NotAsked,
}

/// Calls `DeviceOrientationEvent.requestPermission` at once; the future is
/// its answer.
fn ask_tilt_permission() -> impl std::future::Future<Output = TiltAnswer> {
    let promise = js_sys::Reflect::get(&js_sys::global(), &"DeviceOrientationEvent".into())
        .and_then(|class| {
            let ask = js_sys::Reflect::get(&class, &"requestPermission".into())?;
            ask.dyn_into::<js_sys::Function>()?.call0(&class)
        })
        .and_then(|promise| promise.dyn_into::<js_sys::Promise>());
    async move {
        let answer = match promise {
            Ok(promise) => wasm_bindgen_futures::JsFuture::from(promise).await,
            Err(error) => Err(error),
        };
        match answer {
            Ok(said) if said.as_string().as_deref() == Some("granted") => TiltAnswer::Granted,
            Ok(_) => TiltAnswer::Denied,
            Err(_) => TiltAnswer::NotAsked,
        }
    }
}

/// Poll the Web Gamepad API and publish the first live pad
/// (agg_gui::gamepad). Standard mapping: axes[0]/[1] = left stick
/// (y positive down — already screen convention), buttons by
/// position. Browsers expose pads only after a first button press.
pub(super) fn poll_gamepads() {
    use agg_gui::gamepad::{buttons, GamepadState};
    let Some(window) = web_sys::window() else {
        return;
    };
    let Ok(pads) = window.navigator().get_gamepads() else {
        agg_gui::gamepad::set_state(None);
        return;
    };
    let pad = pads
        .iter()
        .find(|p| !p.is_null())
        .and_then(|p| p.dyn_into::<web_sys::Gamepad>().ok());
    let Some(pad) = pad else {
        agg_gui::gamepad::set_state(None);
        return;
    };
    let axes = pad.axes();
    let axis = |i: u32| axes.get(i).as_f64().unwrap_or(0.0);
    let btns = pad.buttons();
    let down = |i: u32| {
        btns.get(i)
            .dyn_into::<web_sys::GamepadButton>()
            .map(|b| b.pressed())
            .unwrap_or(false)
    };
    // Standard-mapping indices → position bits.
    let pairs = [
        (0, buttons::SOUTH),
        (1, buttons::EAST),
        (2, buttons::WEST),
        (3, buttons::NORTH),
        (4, buttons::L1),
        (5, buttons::R1),
        (8, buttons::SELECT),
        (9, buttons::START),
        (12, buttons::DPAD_UP),
        (13, buttons::DPAD_DOWN),
        (14, buttons::DPAD_LEFT),
        (15, buttons::DPAD_RIGHT),
    ];
    let mut mask = 0u32;
    for (idx, bit) in pairs {
        if down(idx) {
            mask |= bit;
        }
    }
    let state = GamepadState {
        left_x: axis(0),
        left_y: axis(1),
        buttons: mask,
    };
    agg_gui::gamepad::set_state(Some(state));
    // Pads have no events — anything held/deflected must keep the
    // frame loop pumping or the app never sees the change.
    if state != GamepadState::default() {
        mark_dirty();
    }
}
