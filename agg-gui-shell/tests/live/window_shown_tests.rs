//! A session's window is hidden until its first pump, with its first frame
//! painted or at least tried, is on screen after that pump, and goes on
//! presenting frames. Production code: `ShellLoop::show_window_before`
//! (`shell_window.rs`), which also attaches the accessibility adapter to the
//! hidden window; AccessKit panics when that comes too late, so this passes
//! only if the order holds with the GPU's surface already on the window.
//!
//! A `harness = false` binary: winit wants its event loop on the main thread
//! (macOS) and allows one per process. Where no window or GPU can come up it
//! says why and passes.

#[path = "support/lost_device.rs"]
mod lost_device;

use std::process::ExitCode;
use std::time::Duration;

use agg_gui_shell::winit::event::WindowEvent;
use lost_device::{open, warm_up, Outcome};

fn the_first_pump_shows_the_window() -> Result<Outcome, String> {
    let (mut session, _probe) = match open("window_shown_tests", false) {
        Ok(opened) => opened,
        Err(why) => return Ok(Outcome::Skipped(why)),
    };
    // `None` where the platform cannot say (Wayland).
    if session.window().is_visible() == Some(true) {
        return Err("the window was shown before the event loop ran".into());
    }
    // Queued events are delivered on the way, and must find it shown.
    session.queue_window_event(WindowEvent::Focused(true));
    if !session.pump(Some(Duration::from_millis(10))) {
        return Err(format!("the loop exited: {:?}", session.take_error()));
    }
    if session.window().is_visible() == Some(false) {
        return Err("the window is still hidden after the first pump".into());
    }
    if let Err(why) = warm_up(&mut session) {
        return Ok(Outcome::Skipped(why));
    }
    session.force_close();
    session.pump(Some(Duration::ZERO));
    Ok(Outcome::Passed)
}

fn main() -> ExitCode {
    lost_device::install_log_sink();
    lost_device::report(
        "the_first_pump_shows_the_window",
        the_first_pump_shows_the_window(),
    )
}
