//! The browser runtime (wasm32 only): shell state, [`start`], and the small
//! public API app exports call ([`mark_dirty`], [`with_app`], …).
//!
//! Submodules:
//! - [`gpu`] — async WebGPU/WebGL2 init on the canvas, surface acquire,
//!   device-loss rebuild;
//! - [`frame`] — one tick of the frame loop: sizing, the paint decision,
//!   one painted frame, and the end-of-tick decision to run on or sleep;
//! - [`frame_run`] — the bracket around each tick and work run that stops
//!   the page cleanly once one fails, and that every listener asks first;
//! - [`schedule`] — the `requestAnimationFrame` callback, the deadline timer,
//!   the work runs between frames and [`request_tick`]: the loop sleeps while
//!   nothing needs a frame;
//! - [`wake_sources`] — browser events that only wake the loop (canvas
//!   resize, DPR change, fullscreen change, gamepad connected);
//! - [`haptics`] — a vibrate tick when a finger's long press fires and
//!   for each step of a keyboard caret slide;
//! - [`ime`] — the hidden input that carries browser input-method
//!   composition and committed text to the focused text widget;
//! - [`input`] — canvas pointer / wheel / context-menu listeners;
//! - [`file_drop`] — canvas file drag-hover and drop listeners;
//! - [`lifecycle`] — window-level pointer-release resync, page-hide flush;
//! - [`platform`] — client-platform detection, fullscreen, fatal panel;
//! - [`sensors`] — tilt + gamepad (moved from `demo-wgpu`);
//! - [`viewport_fit`] — caps a full-window canvas at the visible viewport's
//!   bottom (a `100vh` page on Android Chrome with the address bar showing).
//!
//! State lives in separate thread-locals (the browser main thread owns the
//! whole shell) so a host callback that receives `&mut App` can still call
//! [`mark_dirty`] / [`set_redraw_policy`] without a re-entrant borrow. Host
//! callbacks must not call [`with_app`] — the app is already borrowed and the
//! call is skipped (see "Borrow rules" on [`crate::WebShellHost`]).

use std::cell::{Cell, RefCell};

use agg_gui::shell_input::{ForwarderEvent, InputForwarder};
use agg_gui::App;
use wasm_bindgen::JsValue;

use crate::config::{RedrawPolicy, WebShellConfig};
use crate::error::{GpuInfo, WebShellError};
use crate::fatal::{fatal_message, shows_panel};
use crate::held_input::HeldInput;
use crate::host::WebShellHost;
use crate::pointer::PointerTracker;
use crate::policy::FirstPaintGate;

mod file_drop;
mod frame;
mod frame_run;
mod gpu;
mod haptics;
mod ime;
mod input;
mod lifecycle;
mod platform;
mod schedule;
mod sensors;
mod viewport_fit;
mod wake_sources;

pub use schedule::request_tick;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static HOST: RefCell<Option<Box<dyn WebShellHost>>> = const { RefCell::new(None) };
    static CANVAS: RefCell<Option<web_sys::HtmlCanvasElement>> = const { RefCell::new(None) };
    static CONFIG: RefCell<Option<WebShellConfig>> = const { RefCell::new(None) };
    static POLICY: Cell<RedrawPolicy> = const { Cell::new(RedrawPolicy::Reactive) };
    /// Shell-level repaint request: input arrived or an app export changed
    /// state. Cleared when a frame is painted.
    static DIRTY: Cell<bool> = const { Cell::new(true) };
    /// Any input since the last painted frame (for [`crate::Frame`]).
    static INPUT_SINCE_FRAME: Cell<bool> = const { Cell::new(false) };
    /// Mouse buttons and touch contacts held — see [`lifecycle`] for the
    /// paths that keep it honest.
    static POINTERS: RefCell<PointerTracker> = const { RefCell::new(PointerTracker::new()) };
    /// Cursor, modifiers, click counting and the real-input gate between DOM
    /// events and the app (`agg_gui::shell_input`). The idle guard stays on
    /// [`POINTERS`], which resyncs from the DOM `buttons` bitmask.
    /// Browsers expose no double-click time or distance (the DOM's `detail`
    /// click count is the browser's own and arrives only on `click`), so the
    /// forwarder keeps agg-gui's default `ClickPolicy`; the native shell is
    /// the one that reads the OS setting (`agg-gui-shell`'s `click_policy`).
    static INPUT: RefCell<InputForwarder> = RefCell::new(InputForwarder::new());
    /// Input that arrived while the app was borrowed, waiting for it
    /// ([`forward`]).
    /// Each event keeps the time it happened, when the DOM gave one.
    static HELD_INPUT: HeldInput<(ForwarderEvent, Option<web_time::Instant>)> =
        const { HeldInput::new() };
    static FIRST_PAINT: FirstPaintGate = const { FirstPaintGate::new() };
    /// Latched once any frame has been presented since boot (unlike the
    /// gate, a GPU rebuild does not reopen it).
    static PRESENTED: Cell<bool> = const { Cell::new(false) };
    /// `start` has run on this page.
    static STARTED: Cell<bool> = const { Cell::new(false) };
    /// The cursor last written to the canvas (see [`crate::cursor`]).
    static CURSOR: RefCell<crate::cursor::CanvasCursor> =
        RefCell::new(crate::cursor::CanvasCursor::default());
}

/// Write `icon` (when there is one) to the canvas' CSS `cursor`.
fn write_cursor(canvas: &web_sys::HtmlCanvasElement, icon: Option<agg_gui::CursorIcon>) {
    if let Some(icon) = icon {
        let _ = canvas.style().set_property("cursor", icon.to_css());
    }
}

/// After an input event or a paint: show the current cursor on the canvas
/// if it changed. Skipped while the cursor is borrowed: a tick holds it
/// across the app's cursor refresh, and a tick cut short leaves it held.
fn sync_cursor(canvas: &web_sys::HtmlCanvasElement) {
    let icon = CURSOR.with(|c| c.try_borrow_mut().ok().and_then(|mut c| c.after_input()));
    write_cursor(canvas, icon);
}

/// Request a repaint on the next animation frame (waking the loop if it is
/// asleep). App exports call this after mutating state the widget tree reads.
pub fn mark_dirty() {
    DIRTY.with(|c| c.set(true));
    schedule::wake();
}

pub(crate) fn note_input() {
    note_input_without_repaint();
    mark_dirty();
}

/// Record input for [`crate::Frame::input_since_last_frame`] without forcing
/// a paint — for events (mouse moves) whose visible effect, if any, arrives
/// through `App::wants_draw()`.
pub(crate) fn note_input_without_repaint() {
    INPUT_SINCE_FRAME.with(|c| c.set(true));
    // The tick it wakes paints only if the event changed something.
    schedule::wake();
}

/// Whether a frame has been presented to the canvas since [`start`] — the
/// shell's own first-paint signal, for a page-level ready flag or an
/// end-to-end test. Stays true across a GPU rebuild.
pub fn has_presented() -> bool {
    PRESENTED.with(|p| p.get())
}

/// Run `f` with the shell-owned [`App`], if it is built and not already
/// borrowed. Returns `None` when skipped: the app is not built yet (GPU init
/// is async), or it is already borrowed — which is always the case inside a
/// [`WebShellHost`] callback, where the `&mut App` argument is the way in.
/// Safe to call from `#[wasm_bindgen]` exports and DOM listeners.
pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| {
        let mut borrow = cell.try_borrow_mut().ok()?;
        borrow.as_mut().map(f)
    })
}

/// Hand one DOM input event to the shell's [`InputForwarder`], which calls
/// the matching `App` entry point. While the app is borrowed (a DOM event the
/// browser fires synchronously from inside the app) the event is held and
/// delivered, in arrival order, by the next forward or the next frame tick
/// ([`deliver_held_input`]); see [`crate::held_input`]. Dropped only while
/// the app is not built yet.
pub(crate) fn forward(event: ForwarderEvent) {
    forward_or_hold(Some((event, None)));
}

/// [`forward`] for an event that happened at `event_time` on the UI clock
/// (the DOM event's `timeStamp`, [`crate::event_time`]); a held event keeps
/// it.
pub(crate) fn forward_at(event: ForwarderEvent, event_time: Option<web_time::Instant>) {
    forward_or_hold(Some((event, event_time)));
}

/// Deliver any input held while the app was borrowed. The frame tick calls
/// this before anything else touches the app.
pub(crate) fn deliver_held_input() {
    forward_or_hold(None);
}

/// Whether input waits for the next tick ([`deliver_held_input`]).
pub(crate) fn input_held() -> bool {
    HELD_INPUT.with(|held| !held.is_empty())
}

/// [`crate::held_input::forward_or_hold`] on the shell's app and held input.
fn forward_or_hold(event: Option<(ForwarderEvent, Option<web_time::Instant>)>) {
    APP.with(|app| {
        HELD_INPUT.with(|held| {
            crate::held_input::forward_or_hold(app, held, event, |app, (event, event_time)| {
                INPUT.with(|f| f.borrow_mut().platform_at(app, event, event_time));
            })
        })
    });
}

/// Run `f` with the shell's canvas element. `None` before [`start`]. Safe
/// from anywhere, host callbacks included (the canvas cell is only borrowed
/// for the duration of `f`; don't call `start` from inside it).
pub fn with_canvas<R>(f: impl FnOnce(&web_sys::HtmlCanvasElement) -> R) -> Option<R> {
    CANVAS.with(|c| c.borrow().as_ref().map(f))
}

/// Current redraw policy.
pub fn redraw_policy() -> RedrawPolicy {
    POLICY.with(|p| p.get())
}

/// Switch between reactive and continuous redraw — e.g. from an app's
/// Performance-window run-mode selector.
pub fn set_redraw_policy(policy: RedrawPolicy) {
    POLICY.with(|p| p.set(policy));
    mark_dirty();
}

/// What the app builder closure gets: the canvas and the live GPU.
pub struct WebShellInit<'a> {
    canvas: &'a web_sys::HtmlCanvasElement,
    gpu: &'a GpuInfo,
    size: (u32, u32),
}

impl WebShellInit<'_> {
    pub fn canvas(&self) -> &web_sys::HtmlCanvasElement {
        self.canvas
    }

    /// The device + queue an app with its own wgpu renderer builds from.
    pub fn gpu(&self) -> &GpuInfo {
        self.gpu
    }

    /// Canvas backing-store size in physical pixels.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// `agg_gui::device_scale()` at build time.
    pub fn device_scale(&self) -> f64 {
        agg_gui::device_scale()
    }
}

type Builder =
    Box<dyn FnOnce(&WebShellInit<'_>) -> Result<(App, Box<dyn WebShellHost>), WebShellError>>;

/// Boot the shell. Call once from `#[wasm_bindgen(start)]`.
///
/// Synchronously: installs the panic hook, detects the client platform (so the
/// widget tree is built against the right input profile / UX scale), sizes the
/// canvas, installs input + lifecycle listeners, and starts the
/// `requestAnimationFrame` loop, which sleeps whenever nothing needs a frame
/// (see [`crate::frame_schedule`] for what keeps it running and the
/// crate docs for how an app asks for frames). Asynchronously: brings up the GPU, then runs
/// `build` — like the native shell, the app is built *after* the GPU exists so
/// custom renderers can use the device. Input before that is dropped.
///
/// Every failure goes through the same fatal path — `console.error`, the
/// [`WebShellConfig::on_fatal`] hook, and (with
/// [`WebShellConfig::fatal_panel`]) the panel in place of the canvas.
/// Failures detectable synchronously (no canvas, a second `start` on the
/// page — [`WebShellError::AlreadyStarted`]) are *also* returned; async ones
/// (no WebGPU, device refused, builder error) happen after this returns.
pub fn start<H, F>(config: WebShellConfig, build: F) -> Result<(), WebShellError>
where
    H: WebShellHost + 'static,
    F: FnOnce(&WebShellInit<'_>) -> Result<(App, H), WebShellError> + 'static,
{
    if config.panic_hook {
        console_error_panic_hook::set_once();
    }
    if STARTED.with(|s| s.replace(true)) {
        let err = WebShellError::AlreadyStarted;
        report_fatal_with(&config, &err);
        return Err(err);
    }
    let canvas = match platform::find_canvas(&config.canvas_id) {
        Ok(canvas) => canvas,
        Err(err) => {
            // Nothing was installed; let a corrected retry through.
            STARTED.with(|s| s.set(false));
            report_fatal_with(&config, &err);
            return Err(err);
        }
    };
    if config.detect_platform {
        platform::apply_client_platform();
    }
    // The page's thread runs the frame loop, so its `ui_thread` queue is the
    // one each tick drains.
    agg_gui::ui_thread::mark_current_thread_as_ui_thread();
    viewport_fit::set_enabled(!config.keyboard_needs_focus);
    // No GPU yet, so nothing to wait for: the size applies at once.
    let (_, scale, _) =
        frame::size_backing_store(&canvas, crate::backing_resize::PaintReadiness::NoGpu);
    agg_gui::set_device_scale(scale);
    POLICY.with(|p| p.set(config.redraw_policy));
    CANVAS.with(|c| *c.borrow_mut() = Some(canvas.clone()));
    CONFIG.with(|c| *c.borrow_mut() = Some(config.clone()));

    ime::install();
    config.apply_shortcut_claims();
    input::install_keyboard(&canvas, config.keyboard_needs_focus);
    input::install_pointer_listeners(&canvas, config.keyboard_needs_focus);
    haptics::install();
    file_drop::install_file_drop_listeners(&canvas);
    lifecycle::install_window_pointer_release();
    lifecycle::install_page_hide();
    lifecycle::install_resize();
    lifecycle::install_window_activation();
    lifecycle::install_webgl_context_lost(&canvas);
    wake_sources::install(&canvas);

    let builder: Builder = Box::new(move |init| {
        build(init).map(|(app, host)| (app, Box::new(host) as Box<dyn WebShellHost>))
    });
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(err) = boot(canvas, config, builder).await {
            report_fatal(&err);
        }
    });

    frame::start_frame_loop();
    Ok(())
}

async fn boot(
    canvas: web_sys::HtmlCanvasElement,
    config: WebShellConfig,
    build: Builder,
) -> Result<(), WebShellError> {
    let gpu = gpu::WebGpu::init(&canvas, &config).await?;
    let info = gpu.info();
    let size = (gpu.config.width, gpu.config.height);
    let init = WebShellInit {
        canvas: &canvas,
        gpu: &info,
        size,
    };
    let (app, host) = build(&init)?;
    frame::install_gpu(gpu);
    APP.with(|c| *c.borrow_mut() = Some(app));
    HOST.with(|c| *c.borrow_mut() = Some(host));
    // The next tick delivers the boot geometry to the freshly built host
    // (`GeometryTracker` never recorded a delivery without one).
    // The web equivalent of winit's initial `RedrawRequested`; the
    // FirstPaintGate is the belt to this brace.
    agg_gui::animation::request_draw();
    mark_dirty();
    Ok(())
}

/// Report a fatal error with the live config (async failures).
/// Reads the config without panicking: a frame cut short
/// ([`WebShellError::FrameFailed`]) may have left it borrowed.
pub(crate) fn report_fatal(err: &WebShellError) {
    let config = CONFIG.with(|c| c.try_borrow().ok().and_then(|c| c.clone()));
    match config {
        Some(config) => report_fatal_with(&config, err),
        None => report_fatal_with(&WebShellConfig::new(""), err),
    }
}

/// console.error, the app's `on_fatal` hook, then (unless disabled or a
/// double start) the panel in place of the canvas.
fn report_fatal_with(config: &WebShellConfig, err: &WebShellError) {
    let msg = fatal_message(config, err);
    web_sys::console::error_1(&JsValue::from_str(&format!("agg-gui-web-shell: {msg}")));
    if let Some(hook) = &config.on_fatal {
        (hook.0)(err);
    }
    if shows_panel(config, err) {
        platform::show_fatal_panel(&msg, config.fatal_panel_class.as_deref());
    }
}
