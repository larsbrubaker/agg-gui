//! The idle wait of a long-running headless loop: a [`HeadlessDriver`]
//! pumped on [`ClockPolicy::Real`](super::ClockPolicy::Real) for as long as
//! a debug host (MatterCAD's `--headless`) runs, between commands from an
//! outside agent.
//!
//! A test pumps frames back to back, but a loop that runs for hours must
//! sleep while nothing is happening and wake when something is: a command
//! arriving on another thread, a worker's result posted to the UI thread, or
//! the app's next scheduled draw (a caret blink, a tooltip delay). So the
//! host's loop is:
//!
//! ```ignore
//! loop {
//!     driver.pump(FrameKind::Reactive);
//!     if let IdleWait::ParkUntil(deadline) = driver.idle_wait() {
//!         parker.park_until(deadline);
//!     }
//!     // take any commands
//! }
//! ```
//!
//! [`HeadlessDriver::idle_wait`] says whether to pump again at once (the app
//! wants a draw, or queued work is due) or park, and until when: the app's
//! next wake time ([`HeadlessDriver::next_wake_at`]), or no later than one
//! [`FRAME_INTERVAL`] from now while background work runs. Don't loop on
//! `!is_idle()` instead: a driver whose background-busy hook reports work is
//! never idle, and on the real clock `pump` never sleeps, so that loop would
//! spin a core for as long as the work runs. A finishing worker wakes the
//! parker early through `signal_async_state_change`; the cap covers one that
//! finishes without posting.
//!
//! Wakes come from two places. The host's own command channel holds a
//! [`HeadlessWaker`] and calls [`HeadlessWaker::wake`] after queueing a
//! command. agg-gui's cross-thread wake path (`UiQueue::run_on_idle`,
//! `signal_async_state_change`, which is how a worker asks the UI thread for
//! a redraw) runs the process-global host waker, which
//! [`HeadlessParker::install_host_waker`] points at the parker for as long
//! as its [`HostWakerGuard`] lives. A draw requested on the UI thread itself
//! needs no wake: it happens while the loop is pumping, and step 2 sees it
//! before parking.
//!
//! A wake is sticky: one that arrives while the loop is busy (not parked)
//! makes the next park return at once, so no wake is lost between the idle
//! check and the park.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Instant;

#[cfg(doc)]
use super::{HeadlessDriver, FRAME_INTERVAL};

/// What a headless loop does after a frame
/// ([`HeadlessDriver::idle_wait`](super::HeadlessDriver::idle_wait)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdleWait {
    /// Pump the next frame at once: the app wants a draw or queued work is
    /// due.
    PumpNow,
    /// Park until this deadline or a wake ([`HeadlessParker::park_until`]);
    /// `None` until a wake.
    ParkUntil(Option<Instant>),
}

/// The parked flag and the condition variable the parker sleeps on.
#[derive(Default)]
struct Shared {
    woken: Mutex<bool>,
    wake: Condvar,
}

impl Shared {
    /// The woken flag, poison-tolerant: a panic on another thread must not
    /// stop the loop from waking.
    fn woken(&self) -> MutexGuard<'_, bool> {
        self.woken.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn wake(&self) {
        *self.woken() = true;
        self.wake.notify_all();
    }
}

/// Where a headless loop's UI thread sleeps while idle; see the module docs.
#[derive(Default)]
pub struct HeadlessParker {
    shared: Arc<Shared>,
}

/// A handle any thread can use to wake a [`HeadlessParker`]. Cheap to clone.
#[derive(Clone)]
pub struct HeadlessWaker {
    shared: Arc<Shared>,
}

impl HeadlessWaker {
    /// Wake the parker now, or make its next park return at once if it is
    /// not parked.
    pub fn wake(&self) {
        self.shared.wake();
    }
}

impl HeadlessParker {
    pub fn new() -> Self {
        Self::default()
    }

    /// A handle that wakes this parker from any thread.
    pub fn waker(&self) -> HeadlessWaker {
        HeadlessWaker {
            shared: Arc::clone(&self.shared),
        }
    }

    /// Sleep until a wake or `deadline` (`None`: until a wake). Returns true
    /// when a wake ended the park (including one that came before the call),
    /// false when the deadline did. Either way the wake is used up.
    ///
    /// `deadline` is wall-clock time, which is the UI clock's time only on
    /// [`ClockPolicy::Real`](super::ClockPolicy::Real).
    pub fn park_until(&self, deadline: Option<Instant>) -> bool {
        let mut woken = self.shared.woken();
        loop {
            if *woken {
                *woken = false;
                return true;
            }
            match deadline {
                None => {
                    woken = self
                        .shared
                        .wake
                        .wait(woken)
                        .unwrap_or_else(|p| p.into_inner());
                }
                Some(deadline) => {
                    let now = Instant::now();
                    if now >= deadline {
                        return false;
                    }
                    woken = self
                        .shared
                        .wake
                        .wait_timeout(woken, deadline - now)
                        .unwrap_or_else(|p| p.into_inner())
                        .0;
                }
            }
        }
    }

    /// Point agg-gui's process-global host waker
    /// (`agg_gui::animation::set_host_waker`) at this parker, so a
    /// cross-thread redraw request or `ui_thread` post wakes it. Dropping
    /// the guard clears the host waker. There is one host waker per process,
    /// so only one headless loop (or shell) should hold it at a time.
    pub fn install_host_waker(&self) -> HostWakerGuard {
        let waker = self.waker();
        agg_gui::animation::set_host_waker(move || waker.wake());
        HostWakerGuard { _private: () }
    }
}

/// Keeps agg-gui's host waker pointed at a [`HeadlessParker`]; dropping it
/// clears the host waker (`agg_gui::animation::clear_host_waker`).
#[must_use = "the host waker is cleared when the guard drops"]
pub struct HostWakerGuard {
    _private: (),
}

impl Drop for HostWakerGuard {
    fn drop(&mut self) {
        agg_gui::animation::clear_host_waker();
    }
}
