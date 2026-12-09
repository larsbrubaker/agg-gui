//! A panic in the middle of a frame (in `ShellHost::paint`, with the
//! window's surface texture acquired) unwinds out of the shell and tears the
//! window down without aborting the process: the panic reaches the caller
//! with its own message, and dropping the `ShellSession` while unwinding
//! (its `Drop` runs `ShellLoop::finish`, which releases the
//! `agg_gui_wgpu::Gpu` and its surface) must not panic again. That is how an
//! unwinding `agg_gui_shell::run` drops its loop. On the machine's hardware
//! adapter; the window and host are in `support/lost_device.rs`, shared with
//! the device-loss tests.
//!
//! A `harness = false` binary: winit wants its event loop on the main thread
//! (macOS) and allows one per process. Where no window or GPU can come up it
//! says why and passes.

#[path = "support/lost_device.rs"]
mod lost_device;

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use lost_device::{
    install_log_sink, open, panic_message, pump_forced, report, warm_up, Outcome, PAINT_PANIC,
};

fn a_panic_in_the_middle_of_a_frame_unwinds_without_aborting() -> Result<Outcome, String> {
    let (mut session, probe) = match open("panic_mid_frame_teardown_tests", false) {
        Ok(opened) => opened,
        Err(why) => return Ok(Outcome::Skipped(why)),
    };
    if let Err(why) = warm_up(&mut session) {
        return Ok(Outcome::Skipped(why));
    }

    // As before any loss: no copy of the device outlives the `Gpu`.
    probe.forget_current();
    probe.arm_panic.set(true);
    println!("arming the host's paint panic: the next panic message is the test's own");
    // The session moves into the closure, so the unwind drops it, as an
    // unwinding `agg_gui_shell::run` drops its loop.
    let unwound = catch_unwind(AssertUnwindSafe(move || {
        let mut session = session;
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline && pump_forced(&mut session) {}
    }));
    match unwound {
        Ok(()) => Err(format!(
            "the paint panic never reached the caller (armed still: {})",
            probe.arm_panic.get()
        )),
        Err(payload) => {
            let message = panic_message(payload.as_ref());
            if message.contains(PAINT_PANIC) {
                println!("the host's panic reached the caller and the window was torn down");
                Ok(Outcome::Passed)
            } else {
                Err(format!(
                    "the panic that reached the caller is not the host's: {message}"
                ))
            }
        }
    }
}

fn main() -> ExitCode {
    install_log_sink();
    report(
        "a_panic_in_the_middle_of_a_frame_unwinds_without_aborting",
        a_panic_in_the_middle_of_a_frame_unwinds_without_aborting(),
    )
}
