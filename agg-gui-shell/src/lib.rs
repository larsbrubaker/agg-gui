//! Turn-key native shell for an [`agg_gui::App`] — winit window, wgpu present,
//! input forwarding, redraw scheduling, window-bounds persistence, and
//! device-loss recovery.
//!
//! Every native agg-gui app used to hand-roll the same several hundred lines
//! of event loop, and every copy drifted: one had key-up dispatch and surface
//! recovery, another had touch input and the anti-flash first-paint ordering,
//! a third had the DPI-safe window restore. This crate is the union of them.
//!
//! ```no_run
//! use agg_gui_shell::{run, NoHost, ShellConfig};
//!
//! # fn build_my_app() -> agg_gui::App { unimplemented!() }
//! fn main() -> Result<(), agg_gui_shell::ShellError> {
//!     run(
//!         ShellConfig::new("My App").with_logical_size(1280.0, 720.0),
//!         |_init| Ok((build_my_app(), NoHost)),
//!     )
//! }
//! ```
//!
//! # What the shell owns
//!
//! - Window creation with DPI-safe restore of a saved size (see
//!   [`WindowBoundsStore`]) and the paint-first-then-show ordering that avoids
//!   a white flash on start-up: the window is shown as the loop handles its
//!   first event, with the first frame already in it.
//! - Window position restore, clamped onto a connected monitor
//!   ([`WindowBoundsStore::load_position`] / [`WindowBoundsStore::save_position`]).
//! - Files the OS asks the app to open on macOS (Finder, Dock drop), queued from
//!   start-up and handed to [`ShellHost::on_open_files`].
//! - The accessibility tree ([`agg_gui::access`]) handed to the platform's
//!   screen readers through AccessKit, and their requests (a press, a focus
//!   move, a new value) carried out as the user's input. Until a client asks
//!   for the tree none is built. Feature `accessibility`, on by default.
//! - Mouse, wheel (including the shift→horizontal remap), trackpad pinch (as
//!   a marked wheel), keyboard **down and
//!   up**, touch, cursor-leave, modifiers, and the OS cursor icon.
//! - Reactive redraw scheduling: `Poll` while the app wants frames,
//!   `WaitUntil` for a scheduled deadline, `Wait` otherwise — or
//!   [`RedrawPolicy::Continuous`] when the app wants every frame.
//! - The agg-gui host waker, so a background thread's
//!   `animation::signal_async_state_change` wakes a parked loop; installed
//!   only after the window and GPU came up and cleared on every exit path.
//! - Surface-acquire recovery, swap-chain resize coalescing, and rebuilding
//!   the device after a **device loss** (TDR, driver reset, GPU removal, RDP
//!   session change) — see [`ShellHost::on_gpu_rebuilt`].
//! - The system clipboard: `run` calls
//!   `agg_gui::clipboard::use_system_clipboard` at start-up (agg-gui stays on
//!   an in-process clipboard until then) and releases the connection on exit.
//! - Optional deterministic screenshot capture, and fullscreen toggles
//!   requested through `agg_gui::fullscreen`.
//! - A native application menu bar built from a [`menu_bar::MenuBarModel`]
//!   (macOS; a no-op elsewhere), its picked items run on the UI thread at
//!   the loop's next idle pass — see [`menu_bar`].
//! - agg-sharp's GPU time limits: a device that does not arrive within
//!   [`agg_gui_wgpu::GPU_STARTUP_BUDGET`] ends [`run`] with
//!   [`ShellError::Gpu`]`(`[`agg_gui_wgpu::GpuInitError::StartupTimedOut`]`)`,
//!   whose text is the message to show the user; closing waits at most
//!   [`agg_gui_wgpu::GPU_TEARDOWN_BUDGET`] for the GPU to drain.
//! - Software rendering on request: [`ShellConfig::force_fallback_adapter`]
//!   puts the window on wgpu's fallback adapter (WARP, lavapipe) for a user
//!   whose GPU driver is broken; `ShellInit::gpu().adapter()` reports which
//!   adapter the window got.
//! - The OS reader for LCD subpixel detection,
//!   [`WindowsLcdDisplayEnvironmentProvider`] (Windows' ClearType settings;
//!   "cannot say" elsewhere), for an app to feed
//!   [`agg_gui::lcd_display_detection`] at startup.
//!
//! - [`ShellSession`]: the same window and loop with the event loop pumped by
//!   the caller, for a test that drives a real window step by step, with
//!   gates that drop real input and window activation while simulated input
//!   gets through.
//!
//! # What the app owns
//!
//! Everything else, through [`ShellHost`]: per-frame state ticks, a custom
//! frame body, GPU read-back after the render is submitted, geometry change
//! notifications, idle-time work, exit and relaunch. Every method has a
//! default, so [`NoHost`] is a complete implementation for an app that just
//! wants a window.
//!
//! # Public API surface
//!
//! `winit` and `wgpu` types appear in this crate's API ([`ShellConfig`]'s
//! present mode, [`ShellHost::paint`]'s render context, the window handed to a
//! builder closure). Their major versions are therefore part of *this* crate's
//! public API: a `winit` 0.31 or `wgpu` 30 will be a breaking release here,
//! and an app must depend on the same majors this crate does.
//!
//! The browser equivalent of this crate is `agg-gui-web-shell`, whose
//! `WebShellHost` mirrors [`ShellHost`] method for method.

mod accessibility;
mod bounds;
mod click_policy;
mod close_request;
mod config;
mod display_metrics;
#[cfg(test)]
mod frame_clear_tests;
#[cfg(test)]
mod frame_start_tests;
mod host;
mod ime;
mod input;
mod lcd_display;
mod maximized;
pub mod menu_bar;
mod open_files;
mod out_of_view_capture;
mod paint;
mod position;
mod redraw_schedule;
mod run;
mod screenshot;
mod session;
mod shell_init;
mod shell_loop;
mod shell_window;
mod tooltip;
mod waker;

pub use bounds::{sanitize_restored_window_size, SavedBounds, WindowBoundsStore};
pub use config::{RedrawPolicy, ScreenshotConfig, ShellConfig, WindowIcon, WindowSize};
pub use display_metrics::{scaled_window_size, usable_display_scale, DisplayUsableSize};
pub use host::{default_paint, Frame, NoHost, ShellControl, ShellHost, WindowGeometry};
pub use lcd_display::WindowsLcdDisplayEnvironmentProvider;
pub use position::SavedPosition;
pub use run::run;
pub use session::ShellSession;
pub use shell_init::ShellInit;

// Re-exported so a consumer can build a `ShellHost` without naming the
// renderer crate, and so the versions can never disagree.
/// The start-up and close time limits ([`agg_gui_wgpu::GPU_STARTUP_BUDGET`],
/// [`agg_gui_wgpu::GPU_TEARDOWN_BUDGET`]) and the seconds formatting their
/// messages use, for an app that words its own start-up failure.
pub use agg_gui_wgpu::gpu_budget;
pub use agg_gui_wgpu::{CopySrc, Gpu, GpuInitError, WgpuGfxCtx};

/// The `wgpu` this shell was built against.
///
/// Its major version is part of this crate's public API (present modes, the
/// render context, the device behind [`Gpu`]), so an app that names `wgpu`
/// types itself should reach them through here rather than adding its own
/// `wgpu` dependency, where a mismatched major would silently produce two
/// incompatible sets of types.
pub use wgpu;

/// The `winit` this shell was built against.
///
/// Its major version is part of this crate's public API (the window handed to
/// the builder closure, fullscreen and monitor types), so an app that names
/// `winit` types itself should reach them through here rather than adding its
/// own `winit` dependency.
pub use winit;

/// Why the shell could not start, or could not finish.
#[derive(Debug)]
#[non_exhaustive]
pub enum ShellError {
    /// Creating or running the winit event loop failed.
    EventLoop(winit::error::EventLoopError),
    /// The OS refused to create the window.
    CreateWindow(winit::error::OsError),
    /// wgpu could not produce a usable device or surface — at start-up, or
    /// when rebuilding after a device loss.
    Gpu(agg_gui_wgpu::GpuInitError),
    /// The window's surface stayed unusable — every swap-chain configure
    /// retry failing — for longer than the retry budget
    /// ([`agg_gui_wgpu::GpuConfig::surface_retry_budget`]). The shell exits
    /// with this instead of showing a black window forever.
    Surface(agg_gui_wgpu::SurfaceError),
    /// A configured deterministic capture could not be produced.
    Screenshot(String),
    /// [`ShellControl::request_relaunch`] could not start the new process.
    Relaunch(std::io::Error),
    /// The app's builder closure failed. Build one with [`ShellError::app`].
    App(Box<dyn std::error::Error + Send + Sync>),
}

impl ShellError {
    /// Wrap an app-side start-up failure so a builder closure can use `?`.
    pub fn app(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> Self {
        Self::App(error.into())
    }
}

impl std::fmt::Display for ShellError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EventLoop(e) => write!(f, "winit event loop: {e}"),
            Self::CreateWindow(e) => write!(f, "create window: {e}"),
            Self::Gpu(e) => write!(f, "wgpu init: {e}"),
            Self::Surface(e) => write!(f, "wgpu surface: {e}"),
            Self::Screenshot(msg) => write!(f, "screenshot: {msg}"),
            Self::Relaunch(e) => write!(f, "relaunch: {e}"),
            Self::App(e) => write!(f, "app start-up: {e}"),
        }
    }
}

impl std::error::Error for ShellError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::EventLoop(e) => Some(e),
            Self::CreateWindow(e) => Some(e),
            Self::Gpu(e) => Some(e),
            Self::Surface(e) => Some(e),
            Self::Relaunch(e) => Some(e),
            Self::App(e) => Some(e.as_ref()),
            Self::Screenshot(_) => None,
        }
    }
}
