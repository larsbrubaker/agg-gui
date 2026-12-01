//! Tests for `frame_guard.rs`: a frame that ends normally lets the next one
//! run, a frame left unfinished (a JavaScript exception or a WebAssembly trap
//! partway through) is found by the check queued after it or by the next
//! frame, it is reported exactly once however it is found, and from then on
//! no frame runs and nothing touches the GPU, while completions that arrive
//! inside a running frame (wgpu's WebGL2 backend runs them during `submit`)
//! still may.

use super::*;

#[test]
fn a_finished_frame_lets_the_next_run() {
    let guard = FrameGuard::new();
    assert_eq!(guard.begin(), Entry::Run);
    guard.end();
    assert!(!guard.settle(), "a finished frame is not a failure");
    assert_eq!(guard.begin(), Entry::Run);
    guard.end();
    assert!(!guard.is_stopped());
}

#[test]
fn the_check_after_an_unfinished_frame_reports_it_once() {
    let guard = FrameGuard::new();
    assert_eq!(guard.begin(), Entry::Run);
    // The frame threw: `end` never ran.
    assert!(
        guard.settle(),
        "the check after the frame finds it unfinished"
    );
    assert!(guard.is_stopped());
    assert!(!guard.settle(), "reported once");
    assert_eq!(
        guard.begin(),
        Entry::Stopped,
        "no frame runs after a failed one"
    );
}

#[test]
fn the_next_frame_reports_an_unfinished_one_when_no_check_ran() {
    let guard = FrameGuard::new();
    assert_eq!(guard.begin(), Entry::Run);
    // No check was queued (no window to queue it on): the next entry finds
    // the frame unfinished, reports it, and does not run.
    assert_eq!(guard.begin(), Entry::PreviousFailed);
    assert!(guard.is_stopped());
    assert!(!guard.settle(), "already reported");
    assert_eq!(guard.begin(), Entry::Stopped);
}

#[test]
fn completions_inside_a_running_frame_may_touch_the_gpu() {
    let guard = FrameGuard::new();
    assert!(guard.gpu_usable(), "between frames");
    assert_eq!(guard.begin(), Entry::Run);
    // wgpu's WebGL2 backend fires completions inside `queue.submit`.
    assert!(guard.gpu_usable(), "inside a running frame");
    guard.end();
    assert!(guard.gpu_usable());
}

#[test]
fn nothing_touches_the_gpu_after_a_failed_frame() {
    let guard = FrameGuard::new();
    assert_eq!(guard.begin(), Entry::Run);
    assert!(guard.settle());
    assert!(!guard.gpu_usable());
    // A late `end` (it cannot come after a throw, but must not revive it).
    guard.end();
    assert!(guard.is_stopped());
    assert!(!guard.gpu_usable());
}
