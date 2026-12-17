//! A window whose device is lost while the desktop is not showing it (here:
//! hidden, as it is when covered by another window, on another desktop or
//! behind a locked screen) is rebuilt once, presents nothing while it stays
//! hidden, and presents again when it is shown. Its surface refuses every
//! frame until then (macOS), which is not a shell that stopped painting, so
//! the wait the device-loss tests share must not count the hidden time
//! against the shell:
//! - a wait whose limit is far shorter than the time the window stays hidden
//!   ends blaming the cover ([`Stop::Covered`]), never as a failed recovery;
//! - once the window is shown again the same wait sees the rebuilt device
//!   present frames.
//!
//! That is what makes `lost_device_mid_frame_tests` say "skipped" instead of
//! "no recovery within 30 s" when the person at the machine puts a window
//! over its window. The production code pinned here is
//! `ShellSession::window_occluded` (the OS's word that the window is not on
//! show) and the shell's repaint when the window is uncovered
//! (`WindowEvent::Occluded(false)` in `shell_loop.rs`), after a rebuild made
//! while it was covered. The window, host and waits are in
//! `support/lost_device.rs`.
//!
//! A `harness = false` binary: winit wants its event loop on the main thread
//! (macOS) and allows one per process. Where no window or GPU can come up, or
//! the platform never reports a hidden window as occluded (Windows, Wayland:
//! there a hidden window is presented to as usual), it says why and passes.

#[path = "support/lost_device.rs"]
mod lost_device;

use std::process::ExitCode;
use std::time::Duration;

use lost_device::{
    expect_rebuild, lose_between_frames, open, outcome, pump_until, warm_up, Outcome, Patience,
    Probe, ProbeHost, Stop, Waited, RECOVERY,
};

use agg_gui_shell::ShellSession;

/// The recovery wait made while the window is hidden: a limit a healthy
/// recovery meets many times over, and three times that hidden.
const HIDDEN_WAIT: Patience = Patience {
    shown: Duration::from_secs(2),
    covered: Duration::from_secs(6),
};

fn a_device_lost_while_the_window_is_covered_recovers_when_it_is_shown_again(
) -> Result<Outcome, String> {
    let (mut session, probe) = match open("covered_window_recovery_tests", false) {
        Ok(opened) => opened,
        Err(why) => return Ok(Outcome::Skipped(why)),
    };
    if let Err(why) = warm_up(&mut session) {
        return Ok(Outcome::Skipped(why));
    }

    // Hide the window: the desktop stops showing it, and the OS says so.
    session.window().set_visible(false);
    let reported = pump_until(&mut session, Patience::shown(Duration::from_secs(5)), |s| {
        s.window_occluded()
    });
    if !session.window_occluded() {
        return Ok(Outcome::Skipped(format!(
            "this platform does not report a hidden window as occluded ({reported:?}), so a \
             covered window is presented to as usual"
        )));
    }
    println!("the window is hidden, and reported occluded");

    let result = outcome(covered_phases(&mut session, &probe));
    if matches!(result, Ok(Outcome::Passed)) {
        session.force_close();
        session.pump(Some(Duration::ZERO));
    }
    drop(session);
    result
}

/// The phases on a hidden window: lose the device, wait past the limit,
/// show the window, see the frames.
fn covered_phases(session: &mut ShellSession<ProbeHost>, probe: &Probe) -> Result<(), Stop> {
    let phase = "lost while the window is hidden";
    let presented_hidden = session.presented_frames();
    let rebuilds_before = lose_between_frames(probe, phase)?;
    match expect_rebuild(session, probe, phase, rebuilds_before, HIDDEN_WAIT) {
        // The wait went on three times its limit and blamed the cover.
        Err(Stop::Covered(why)) => println!("{phase}: the wait ended as covered: {why}"),
        Err(Stop::Failed(failure)) => {
            return Err(format!(
                "a window hidden for longer than the wait's limit was counted as a failed \
                 recovery: {failure}"
            )
            .into());
        }
        // Frames reached a window reported occluded: nothing to tell apart
        // here, and the recovery is already proven.
        Ok(()) => {
            println!("note: {phase}: this platform presents frames to an occluded window");
            return Ok(());
        }
    }
    let rebuilds = probe.rebuilds.get() - rebuilds_before;
    if rebuilds != 1 {
        return Err(format!(
            "{phase}: the lost device must be rebuilt once while the window is hidden, not \
             {rebuilds} times"
        )
        .into());
    }
    let presented = session.presented_frames() - presented_hidden;
    if presented != 0 {
        return Err(format!(
            "{phase}: {presented} frame(s) were presented, yet the wait ended as covered"
        )
        .into());
    }

    // Shown again: the shell repaints on the rebuilt device by itself.
    session.window().set_visible(true);
    let shown = pump_until(session, Patience::shown(Duration::from_secs(5)), |s| {
        !s.window_occluded()
    });
    if shown != Waited::Done {
        return Err(Stop::Covered(format!(
            "the window was shown again but stayed occluded ({shown:?}): something else covers it"
        )));
    }
    expect_rebuild(
        session,
        probe,
        "shown again after the loss",
        rebuilds_before,
        RECOVERY,
    )
}

fn main() -> ExitCode {
    lost_device::install_log_sink();
    lost_device::report(
        "a_device_lost_while_the_window_is_covered_recovers_when_it_is_shown_again",
        a_device_lost_while_the_window_is_covered_recovers_when_it_is_shown_again(),
    )
}
