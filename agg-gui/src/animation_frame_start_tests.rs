//! Tests for which scheduled draws a frame serves (`animation_frame_start.rs`),
//! on the virtual clock. The shells' own frame start, `on_frame` included, is
//! covered by the `frame_start_tests` of agg-gui-shell and agg-gui-web-shell.

use std::time::Duration;

use super::super::{peek_next_draw_deadline, peek_next_draw_owner, request_draw_after, wants_draw};
use super::*;
use crate::clock;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// A later request does not vanish into a pending deadline that is already
/// due, even in a host that never calls [`begin_frame`].
#[test]
fn request_after_a_due_deadline_keeps_its_own_time() {
    let _clock = clock::scoped_virtual(None);
    reset_draw_signals();
    request_draw_after(ms(50));
    clock::advance(ms(60));
    let line = line!() + 1;
    request_draw_after(ms(200));
    let next = clock::now() + ms(200);
    assert!(wants_draw(), "the due deadline still asks for its frame");
    let (at, owner) = peek_next_draw_owner().expect("the later request is pending");
    assert_eq!((at, owner.line()), (next, line));
    clear_for_paint();
    assert!(!wants_draw(), "one frame serves the due deadline");
    assert_eq!(peek_next_draw_deadline(), Some(next));
    reset_draw_signals();
}

/// The mark belongs to one paint: the next paint, in a host that never marks
/// its frames, serves the deadlines due when it runs.
#[test]
fn the_mark_lasts_for_one_paint() {
    let _clock = clock::scoped_virtual(None);
    reset_draw_signals();
    begin_frame();
    request_draw_after(ms(10));
    clock::advance(ms(20));
    clear_for_paint();
    assert!(
        peek_next_draw_deadline().is_some(),
        "kept by the marked frame"
    );
    clear_for_paint();
    assert_eq!(peek_next_draw_deadline(), None);
    assert!(!wants_draw());
}

/// The immediate request is served by the paint that follows, marked or not.
#[test]
fn an_immediate_request_made_in_the_frame_is_served_by_its_paint() {
    reset_draw_signals();
    begin_frame();
    super::super::request_draw();
    clear_for_paint();
    assert!(!wants_draw());
}
