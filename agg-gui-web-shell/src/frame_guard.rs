//! The failed-frame guard: notices a tick or work run that never finished
//! and stops the page cleanly, once.
//!
//! Every tick and work run of the crate's `web::frame` module holds Rust
//! borrows while it works: the GPU state for the whole painted frame, the app
//! and host around each host call, the frame scheduler's "in a tick" flag. A
//! JavaScript exception thrown through that work (a WebGPU call the browser
//! refuses) or a WebAssembly trap (a panic, an allocation that cannot grow
//! memory) leaves the call stack without running a single Rust destructor, so
//! those borrows stay taken for the rest of the page. Left alone, the next
//! code to borrow them (a GPU completion, the next tick) panics with
//! "already mutably borrowed", a second error that hides the first.
//!
//! So each run is bracketed: [`FrameGuard::begin`] before its work,
//! [`FrameGuard::end`] after it. At `begin` the frame loop also queues a
//! microtask whose only job is [`FrameGuard::settle`]. A microtask runs only
//! once the JavaScript call stack is empty, after the animation-frame or
//! message callback has returned or thrown, never inside it, so a settle that
//! still finds the run unfinished knows it did not finish. Should the check
//! not have been queued, a later `begin` finds it instead, but only a run
//! that was already on its way (an animation frame or work run requested
//! before the failure, a deadline timer): the scheduler's "in a tick" flag
//! stays set by the cut-short tick, so no wake asks for a new frame.
//! Whichever finds it first reports it, and from then on no tick runs and
//! nothing touches the GPU: after a trap, the less Rust runs in the instance
//! the better.
//!
//! A run that is merely in progress is not a failure. wgpu's WebGL2 backend
//! runs `on_submitted_work_done` callbacks inside `queue.submit`, so a
//! completion can arrive in the middle of a painted frame; it may still run
//! ([`FrameGuard::gpu_usable`]), only not borrow what the frame holds.
//!
//! Platform-neutral so `cargo test` reaches the production state machine.

use std::cell::Cell;

/// Where the guard is: between runs, inside one, or stopped for good.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Idle,
    Running,
    Failed,
}

/// What [`FrameGuard::begin`] lets the caller do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    /// Run the tick; call [`FrameGuard::end`] when it is done.
    Run,
    /// The previous run never finished, and this is the moment it was found:
    /// report it, and run nothing.
    PreviousFailed,
    /// A run failed earlier and was reported: run nothing.
    Stopped,
}

/// The guard itself; one per page, in a thread-local.
#[derive(Debug)]
pub(crate) struct FrameGuard {
    state: Cell<State>,
}

impl FrameGuard {
    /// A guard between runs.
    pub(crate) const fn new() -> Self {
        Self {
            state: Cell::new(State::Idle),
        }
    }

    /// A tick or work run is about to start.
    pub(crate) fn begin(&self) -> Entry {
        match self.state.get() {
            State::Idle => {
                self.state.set(State::Running);
                Entry::Run
            }
            State::Running => {
                self.state.set(State::Failed);
                Entry::PreviousFailed
            }
            State::Failed => Entry::Stopped,
        }
    }

    /// The run finished its work. A run already found failed stays failed.
    pub(crate) fn end(&self) {
        if self.state.get() == State::Running {
            self.state.set(State::Idle);
        }
    }

    /// The check queued at [`Self::begin`], run once the run's callback has
    /// returned or thrown. Returns `true` exactly when this call is the one
    /// that found the run unfinished: the moment to report it.
    pub(crate) fn settle(&self) -> bool {
        if self.state.get() == State::Running {
            self.state.set(State::Failed);
            true
        } else {
            false
        }
    }

    /// Whether a run failed and the page has stopped.
    pub(crate) fn is_stopped(&self) -> bool {
        self.state.get() == State::Failed
    }

    /// Whether code outside a run (a GPU completion, a rebuilt device) may
    /// still use the GPU: everywhere until a run fails.
    pub(crate) fn gpu_usable(&self) -> bool {
        !self.is_stopped()
    }
}

#[cfg(test)]
#[path = "frame_guard_tests.rs"]
mod tests;
