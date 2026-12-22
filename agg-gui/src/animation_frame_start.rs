//! Where a frame starts for the draw signals: which requests it serves, and
//! the clears that say so. A child module of `animation.rs` (pulled in with
//! `#[path]`), which owns the signals themselves.
//!
//! A frame serves what was asked for before it began. Between that moment and
//! `App::paint` a host runs code of its own (a shell's `on_frame`, surface
//! work, `App::layout`), and a scheduled draw asked for there is for a later
//! frame: with nothing else pending, dropping it puts a reactive host to
//! sleep for good. `App::paint` alone cannot tell such a deadline from one it
//! serves, since either may be due by the time it runs, so a host marks the
//! moment with [`begin_frame`].
//!
//! The immediate request has no such split: `App::paint` clears it whenever
//! it was made, so a `request_draw` from `on_frame` or `layout` is served by
//! the paint that follows. Widgets that call it on every layout would
//! otherwise repaint forever.

use std::cell::Cell;

use super::{
    promote_due_deadlines, pump_async_wakeup, scheduled_draw, take_due_deadlines, NEEDS_DRAW,
    NEXT_DRAW_AT,
};

std::thread_local! {
    /// A host called [`begin_frame`] and `App::paint` has not run since.
    static FRAME_BEGUN: Cell<bool> = const { Cell::new(false) };
}

/// Mark the start of a frame that will be painted, before any app code of
/// that frame runs. `agg-gui-shell`, `agg-gui-web-shell` and
/// [`LayoutTracker::tick`](crate::frame_policy::LayoutTracker::tick) call it;
/// a host with its own loop calls it once per painted frame, before its
/// per-frame callback and `App::layout`.
///
/// The scheduled deadlines due now become the immediate draw request, which
/// the coming `App::paint` serves and clears. That paint then leaves the
/// scheduled deadlines alone, so one asked for during the frame (a timer
/// re-armed in `on_frame`), or that comes due before the paint, gets a later
/// frame instead of being lost. A due deadline nobody re-arms still costs
/// exactly one frame.
///
/// Without this call `App::paint` drops every deadline due when it runs.
pub fn begin_frame() {
    promote_due_deadlines();
    FRAME_BEGUN.with(|c| c.set(true));
}

/// Reset the per-frame draw flags, as `App::paint` does before delegating to
/// the root widget so each frame starts fresh — widgets that still need a draw
/// (animation in flight, focus blink, etc.) must re-arm during their draw,
/// otherwise the loop goes idle.
///
/// A scheduled deadline ([`request_draw_after`]) is cleared only once it is
/// due on the UI clock: this paint serves it.  (In a frame its host started
/// with [`begin_frame`], the paint clears no deadline at all: the ones it
/// serves were taken when the frame began.)  A *future* deadline stays.
/// Requests made since the last paint but outside it — the idle queue's
/// drain arming a draw for its next delayed action or interval, just before
/// the paint — have no one to re-arm them, so dropping them here would leave
/// a reactive host asleep with work still queued.  A deadline whose widget
/// went away costs at most one extra frame, when it comes due.
///
/// Pending cross-thread async wakeups are *merged* first (advancing
/// [`invalidation_epoch`] and [`async_state_epoch`]) and only then is the
/// immediate flag cleared.  Merging — rather than just marking the counter
/// seen — means a worker-thread [`signal_async_state_change`] landing after
/// the host's last `wants_draw()` but before `App::paint` still reaches that
/// paint's async-state dirty walk instead of being silently swallowed.
/// Clearing the flag afterwards keeps the old guarantee that a stale bump
/// cannot reappear on the next `wants_draw` read (parallel tests calling
/// [`signal_async_state_change`] must not leak wakeups into unrelated tests
/// that rely on `wants_draw()` returning `false` after a clear).
///
/// A pending [`request_layout`] is deliberately left alone: only `App::layout`
/// consumes it.
///
/// [`async_state_epoch`]: super::async_state_epoch
/// [`invalidation_epoch`]: super::invalidation_epoch
/// [`request_draw_after`]: super::request_draw_after
/// [`request_layout`]: super::request_layout
/// [`signal_async_state_change`]: super::signal_async_state_change
pub fn clear_draw_request() {
    pump_async_wakeup();
    NEEDS_DRAW.with(|c| c.set(false));
    take_due_deadlines(crate::clock::now());
}

/// The clear at the start of `App::paint`: [`clear_draw_request`], except
/// that in a frame its host began ([`begin_frame`]) every scheduled deadline
/// stays, because one pending now was asked for, or came due, since then.
pub(crate) fn clear_for_paint() {
    if FRAME_BEGUN.with(|c| c.replace(false)) {
        pump_async_wakeup();
        NEEDS_DRAW.with(|c| c.set(false));
    } else {
        clear_draw_request();
    }
}

/// Clear every draw signal, a future scheduled deadline included: a clean
/// slate for a test (or a host discarding its UI), where nothing pending may
/// leak into what follows.  Painting uses [`clear_draw_request`], which keeps
/// a future deadline.
pub fn reset_draw_signals() {
    clear_draw_request();
    NEXT_DRAW_AT.with(|c| c.set(None));
    scheduled_draw::clear_all();
    FRAME_BEGUN.with(|c| c.set(false));
}

/// Clear **only** the immediate draw request ([`request_draw`]'s flag).
///
/// For a host that tried to draw and could not — the surface refused the
/// frame (swap chain backing off after a failed configure, window occluded).
/// That frame never reaches `App::paint`, the only other place the flag is
/// cleared, so left set it keeps `wants_draw()` true and a reactive host
/// spinning in `ControlFlow::Poll`. The host has already arranged its own
/// wake for the retry.
///
/// Unlike [`clear_draw_request`], this leaves the scheduled deadline
/// ([`request_draw_after`]) in place — it may be the very wake that retries
/// the frame.  It also does not pump pending cross-thread
/// [`signal_async_state_change`] bumps; they merge on the next read, where
/// they both advance [`async_state_epoch`] and raise a draw request (whereas
/// `clear_draw_request` merges them into the epochs and then clears the
/// resulting request, since the paint it precedes consumes them).
///
/// [`async_state_epoch`]: super::async_state_epoch
/// [`request_draw_after`]: super::request_draw_after
/// [`request_draw`]: super::request_draw
/// [`signal_async_state_change`]: super::signal_async_state_change
pub fn clear_immediate_draw_request() {
    NEEDS_DRAW.with(|c| c.set(false));
}

#[cfg(test)]
#[path = "animation_frame_start_tests.rs"]
mod tests;
