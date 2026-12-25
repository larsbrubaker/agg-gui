//! Startup: restore the window bounds, open the window, bring up wgpu, build
//! the app, paint the first frame into the still-hidden window, and hand
//! control to [`crate::shell_loop::ShellLoop`], which shows the window.
//!
//! The ordering here is deliberate and load-bearing; see [`run`].

#![allow(deprecated)] // winit 0.30 `EventLoop::run` idiom

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use agg_gui::App;
use agg_gui_wgpu::{CopySrc, Gpu, GpuConfig};
use winit::event_loop::EventLoop;
use winit::window::{Icon, Window, WindowAttributes};

use crate::bounds::{
    sanitize_restored_window_size, BoundsAutoSave, ChangeGate, SavedBounds, WindowedSizeTracker,
};
use crate::config::{ShellConfig, WindowIcon, WindowSize};
use crate::host::{ExitAction, ShellHost};
use crate::paint::{PaintRequest, Painter};
use crate::position::{
    clamp_restored_position, MonitorRect, SavedPosition, WindowedPositionTracker,
};
use crate::shell_init::ShellInit;
use crate::shell_loop::ShellLoop;
use crate::waker::HostWakerGuard;
use crate::ShellError;

/// Open a window, bring up wgpu, build the app, and run the event loop until
/// the window closes.
///
/// `build` is called once the window and the GPU exist — the device scale,
/// input profile and surface size are already in place, which is what a widget
/// tree wants to see while it is being built. It returns the [`App`] and the
/// [`ShellHost`] that carries the app's own per-frame plumbing; a host with
/// nothing to add is [`crate::NoHost`].
///
/// ```no_run
/// # fn demo(app: agg_gui::App) -> Result<(), agg_gui_shell::ShellError> {
/// use agg_gui_shell::{run, NoHost, ShellConfig};
///
/// run(ShellConfig::new("My App"), move |_init| Ok((app, NoHost)))
/// # }
/// ```
///
/// # Ordering
///
/// 1. Restore and sanitise the saved window size, then refine it against the
///    real monitor once the window exists (winit 0.30 only exposes monitors
///    through a live `Window`).
/// 2. Create the window **hidden**, finish wgpu setup, build the app, and
///    paint the first real frame before showing it, which the loop does as it
///    handles its first event (`shell_window.rs`) — otherwise the user sees
///    an unstyled OS-default background and a black border around the
///    not-yet-configured surface.
/// 3. Install the agg-gui host waker only after the window and GPU came up,
///    and clear it on every exit path (`HostWakerGuard`).
///
/// Before anything else, `run` switches agg-gui to the system clipboard
/// (`agg_gui::clipboard::use_system_clipboard`), and releases that connection
/// when it returns, on every exit path (`SystemClipboardGuard`).
pub fn run<H, B>(config: ShellConfig, build: B) -> Result<(), ShellError>
where
    H: ShellHost + 'static,
    B: FnOnce(&ShellInit<'_>) -> Result<(App, H), ShellError>,
{
    // This thread runs the loop, so its `ui_thread` queue is the one the
    // loop drains: bind it before `build`, so work the app queues while it
    // builds lands there.
    agg_gui::ui_thread::mark_current_thread_as_ui_thread();
    // A windowed app copies and pastes through the OS clipboard; agg-gui keeps
    // an in-process one until told otherwise, so test binaries never touch the
    // user's clipboard. (A no-op unless the app enables agg-gui's `clipboard`
    // feature.)
    agg_gui::clipboard::use_system_clipboard();
    let clipboard_guard = SystemClipboardGuard;
    let BroughtUp {
        event_loop,
        mut shell,
        exit,
        error,
    } = bring_up(config, build)?;

    let run_result = event_loop
        .run(move |event, elwt| shell.handle(event, elwt))
        .map_err(ShellError::EventLoop);
    // Released before a relaunch starts the next copy of the app.
    drop(clipboard_guard);
    run_result?;

    if let Some(e) = error.borrow_mut().take() {
        return Err(e);
    }
    if exit.get() == Some(ExitAction::Relaunch) {
        relaunch()?;
    }
    Ok(())
}

/// What [`bring_up`] hands its caller: the event loop and the loop state,
/// with the window created but hidden, the GPU up, the app built and its first
/// frame painted.
pub(crate) struct BroughtUp<H: ShellHost> {
    pub(crate) event_loop: EventLoop<()>,
    pub(crate) shell: ShellLoop<H>,
    pub(crate) exit: Rc<Cell<Option<ExitAction>>>,
    pub(crate) error: Rc<RefCell<Option<ShellError>>>,
}

/// Everything [`run`] does before it hands control to winit, shared with
/// [`crate::ShellSession`], which pumps the same loop itself. The ordering is
/// the one documented on [`run`]; the clipboard switch is the caller's.
pub(crate) fn bring_up<H, B>(config: ShellConfig, build: B) -> Result<BroughtUp<H>, ShellError>
where
    H: ShellHost + 'static,
    B: FnOnce(&ShellInit<'_>) -> Result<(App, H), ShellError>,
{
    let startup = std::env::var_os("AGG_GUI_TRACE_STARTUP").map(|_| Instant::now());
    let mark = |stage: &str| {
        if let Some(start) = startup {
            eprintln!("[startup] {stage}: {:.2?}", start.elapsed());
        }
    };
    let event_loop = EventLoop::new().map_err(ShellError::EventLoop)?;
    // winit's delegate exists now; make it answer Finder's open-file requests
    // (macOS). Paths that arrive before the host is built are queued.
    crate::open_files::install();

    let restored_bounds = config.bounds_store.as_ref().and_then(|s| s.load());
    let restored_position = config.bounds_store.as_ref().and_then(|s| s.load_position());
    let (window, restored_size) =
        create_window(&event_loop, &config, restored_bounds, restored_position)?;
    agg_gui::set_device_scale(crate::display_metrics::usable_display_scale(
        window.scale_factor(),
    ));
    if config.os_tooltip_timings {
        if let Some(timings) = crate::tooltip::os_tooltip_timings() {
            agg_gui::set_tooltip_timings(timings);
        }
    }

    // Configure at the window's REAL inner size rather than the size that was
    // requested: `request_inner_size` may be applied asynchronously, and the
    // `Resized` event that follows drives the surface reconfigure anyway.
    mark("window created");
    let init_size = window.inner_size();
    let gpu_config = GpuConfig::new(config.device_label)
        .with_startup_budget(config.gpu_startup_budget)
        .with_present_mode(config.present_mode)
        .with_optional_features(config.optional_features)
        .with_force_fallback_adapter(config.force_fallback_adapter)
        // A capture run that silently produced nothing would be worse than a
        // hard failure, so a configured screenshot *requires* read-back.
        .with_copy_src(if config.screenshot.is_some() {
            CopySrc::Required
        } else {
            config.copy_src
        });
    let gpu = Gpu::new(
        Arc::clone(&window),
        (init_size.width.max(1), init_size.height.max(1)),
        gpu_config,
    )
    .map_err(ShellError::Gpu)?;

    mark("GPU ready");
    if startup.is_some() {
        eprintln!("[startup] {}", gpu.adapter());
    }
    let (app, host) = build(&ShellInit {
        window: &window,
        gpu: &gpu,
        restored_bounds,
        restored_position,
    })?;

    // Only now: window up, GPU up, app built. Cleared on every exit path by
    // the guard, which the loop owns from here on.
    let waker_guard = HostWakerGuard::install(event_loop.create_proxy());

    mark("app built");
    let painter = Painter::new(&gpu, startup);
    mark("renderer ready");
    let maximized = crate::maximized::is_maximized(&window);
    // Seeded from the restored size, NOT from the live surface: a window
    // created maximized reports the work-area rect, which must never become
    // the persisted windowed size. See `WindowedSizeTracker::new`.
    let windowed_size =
        WindowedSizeTracker::new(restored_size, (gpu.config().width, gpu.config().height));
    let mut bounds_auto = BoundsAutoSave::default();
    bounds_auto.seed(restored_bounds);
    // The position the window really opened at (after the monitor clamp), so
    // a clamped position is saved back and an unmoved one is not rewritten.
    let opened_at = window
        .outer_position()
        .ok()
        .map(|p| SavedPosition { x: p.x, y: p.y });
    let windowed_position = WindowedPositionTracker::new(opened_at);
    let mut position_auto = ChangeGate::<SavedPosition>::default();
    position_auto.seed(restored_position);

    let exit = Rc::new(Cell::new(None::<ExitAction>));
    let error = Rc::new(RefCell::new(None::<ShellError>));

    let access =
        crate::accessibility::AccessBridge::new(config.title.clone(), event_loop.create_proxy());
    let mut shell = ShellLoop {
        access,
        window: Arc::clone(&window),
        gpu: Some(gpu),
        gpu_config,
        shown: false,
        startup,
        painter,
        app,
        host,
        policy: config.redraw_policy,
        screenshot: config.screenshot.clone(),
        screenshot_done: false,
        screenshot_last_paint: Instant::now(),
        input: agg_gui::shell_input::InputForwarder::new(),
        pointer_capture: crate::out_of_view_capture::OutOfViewMouseCapture::new(),
        last_pointer: (0.0, 0.0),
        window_cursor: agg_gui::WindowCursor::new(),
        click_policy_reader: config
            .os_click_policy
            .then_some(crate::click_policy::read_os_double_click as _),
        hovered_files: Vec::new(),
        ime: crate::ime::ImeSync::default(),
        input_since_frame: false,
        pending_resize: None,
        surface_retry_at: None,
        awaiting_event: false,
        bounds_store: config.bounds_store,
        bounds_auto,
        windowed_size,
        windowed_position,
        position_auto,
        maximized,
        display_size: crate::display_metrics::DisplayUsableSize::new(),
        exit: Rc::clone(&exit),
        error: Rc::clone(&error),
        finished: false,
        platform_deactivation: true,
        _waker_guard: waker_guard,
    };
    shell.refresh_click_policy();

    // First frame into the hidden window: after this the surface holds the
    // fully-styled first frame, so showing the window (the loop's first
    // event, `ShellLoop::show_window_before`) never flashes an OS-default
    // background. The screenshot path is deliberately not armed
    // here — a capture counts settle frames from the visible window.
    if let Some(gpu) = shell.gpu.as_mut() {
        shell.painter.paint(
            gpu,
            &window,
            &mut shell.app,
            &mut shell.host,
            PaintRequest {
                pending_resize: &mut None,
                input_since_last_frame: false,
                capture: None,
            },
        )?;
    }
    mark("first frame painted");

    Ok(BroughtUp {
        event_loop,
        shell,
        exit,
        error,
    })
}

/// Closes the system clipboard connection when `run` ends, on every path (an
/// init error's early return, a panic, a clean exit): on X11 closing it hands
/// the copied contents to the desktop's clipboard manager, so what the user
/// copied outlives the app.
struct SystemClipboardGuard;

impl Drop for SystemClipboardGuard {
    fn drop(&mut self) {
        agg_gui::clipboard::release_system_clipboard();
    }
}

/// Start a fresh copy of this executable. Called after the loop has exited and
/// every store has been flushed, so the child reads the state this run wrote.
fn relaunch() -> Result<(), ShellError> {
    let exe = std::env::current_exe().map_err(ShellError::Relaunch)?;
    std::process::Command::new(exe)
        .spawn()
        .map(|_| ())
        .map_err(ShellError::Relaunch)
}

/// The created window and the restored windowed size that was applied.
type CreatedWindow = (Arc<Window>, Option<(u32, u32)>);

/// Create the window, returning it alongside the sanitised restored size that
/// was applied (`None` when nothing was restored). The caller needs that size
/// to seed [`WindowedSizeTracker`]: it is the last *windowed* size, which the
/// live surface does not report when the window came up maximized.
fn create_window(
    event_loop: &EventLoop<()>,
    config: &ShellConfig,
    restored: Option<SavedBounds>,
    restored_position: Option<SavedPosition>,
) -> Result<CreatedWindow, ShellError> {
    // A restored size is physical px and may be corrupt (an old DPI-ratchet
    // bug, a zeroed file), so it is sanitised before winit ever sees it. This
    // first pass has no monitor information: winit 0.30 exposes monitors on
    // the `Window`, not the pre-run `EventLoop`, so the real display size is
    // not available until the window exists. The fallback ceiling already
    // floors tiny values and caps an over-large size below the GPU max; the
    // refinement against the actual monitor happens right after creation.
    let saved = restored.map(|b| (b.width, b.height));
    let mut restored_size = saved.map(|_| sanitize_restored_window_size(saved, None));
    let size = match restored_size {
        Some((w, h)) => WindowSize::Physical(w, h),
        None => config.size,
    };

    let mut attributes = WindowAttributes::default()
        .with_title(config.title.clone())
        .with_inner_size(size.to_winit())
        .with_maximized(restored.map(|b| b.maximized).unwrap_or(config.maximized))
        // Shown by the loop after the first frame is painted, to avoid a
        // white flash (`ShellLoop::show_window_before`).
        .with_visible(false);
    if let Some(min) = config.min_size {
        attributes = attributes.with_min_inner_size(min.to_winit());
    }
    if let Some(icon) = config.icon.as_ref() {
        attributes = attributes.with_window_icon(window_icon(icon));
    }
    if config.fullscreen {
        attributes = attributes.with_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
        agg_gui::fullscreen::set_active(true);
    }

    let window = Arc::new(
        event_loop
            .create_window(attributes)
            .map_err(ShellError::CreateWindow)?,
    );

    // Refine a restored size against the window's real monitor now that it
    // exists: this shrinks a size larger than the display back onto it before
    // the window is shown. The window is still hidden, so the resize is
    // invisible.
    if saved.is_some() {
        if let Some(monitor) = window
            .primary_monitor()
            .or_else(|| window.current_monitor())
        {
            let m = monitor.size();
            let refined = sanitize_restored_window_size(saved, Some((m.width, m.height)));
            restored_size = Some(refined);
            if WindowSize::Physical(refined.0, refined.1) != size {
                let _ =
                    window.request_inner_size(winit::dpi::PhysicalSize::new(refined.0, refined.1));
            }
        }
    }
    // A first-launch logical size is scaled by the display and clamped to it
    // (C# `UiScale.ScaledWindowSize`), so a 150% laptop does not open a
    // window taller than its screen. winit applies the scale itself; only the
    // clamp needs a request, made while the window is still hidden.
    if saved.is_none() && !config.fullscreen && !config.maximized {
        if let (WindowSize::Logical(w, h), Some(monitor)) = (
            size,
            window
                .current_monitor()
                .or_else(|| window.primary_monitor()),
        ) {
            let m = monitor.size();
            let desktop = (
                i32::try_from(m.width).unwrap_or(i32::MAX),
                i32::try_from(m.height).unwrap_or(i32::MAX),
            );
            let scale = crate::display_metrics::usable_display_scale(window.scale_factor());
            let fitted = crate::display_metrics::scaled_window_size(w, h, scale, desktop);
            if fitted != crate::display_metrics::scaled_window_size(w, h, scale, (0, 0)) {
                let _ = window.request_inner_size(winit::dpi::PhysicalSize::new(
                    fitted.0.max(1) as u32,
                    fitted.1.max(1) as u32,
                ));
            }
        }
    }
    // A restored position goes where it lands on a connected monitor, not
    // where an unplugged one used to be (`clamp_restored_position`). It is
    // applied now, while the window is still hidden, because winit 0.30 lists
    // monitors only from a live window.
    if let (Some(saved_position), false) = (restored_position, config.fullscreen) {
        let monitors: Vec<MonitorRect> = window
            .available_monitors()
            .map(|m| {
                let (p, s) = (m.position(), m.size());
                MonitorRect {
                    x: p.x,
                    y: p.y,
                    width: s.width,
                    height: s.height,
                }
            })
            .collect();
        let inner = window.inner_size();
        let window_size = restored_size.unwrap_or((inner.width, inner.height));
        if let Some(p) = clamp_restored_position(saved_position, window_size, &monitors) {
            window.set_outer_position(winit::dpi::PhysicalPosition::new(p.x, p.y));
        }
    }
    Ok((window, restored_size))
}

/// Build a winit icon, logging and dropping one the platform rejects — a bad
/// icon must not stop the app from opening.
fn window_icon(icon: &WindowIcon) -> Option<Icon> {
    match Icon::from_rgba(icon.rgba.clone(), icon.width, icon.height) {
        Ok(icon) => Some(icon),
        Err(err) => {
            log::warn!("agg-gui-shell: ignoring invalid window icon: {err}");
            None
        }
    }
}
