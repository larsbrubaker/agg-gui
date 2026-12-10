//! Drag-reorder tests for [`DocumentTabs`](super::DocumentTabs): the
//! threshold, drops to the right and the left with the right `(from, to)`,
//! a drop in its own slot, Escape and a lost capture, the other tabs sliding
//! out of the way, the dropped tab settling into its new slot once the app
//! reorders, and the strip's edge auto-scroll while dragging. The rig and
//! the 90 px tab geometry are in `document_tabs_tests.rs`.

use super::tests::{frame, rig, rig_with, strip, Rig, MID_Y, TAB_W};
use super::*;
use crate::event::MouseButton;

fn down(r: &mut Rig, x: f64) {
    r.app.on_mouse_move(x, MID_Y);
    r.app
        .on_mouse_down(x, MID_Y, MouseButton::Left, Modifiers::default());
}

fn up(r: &mut Rig, x: f64) {
    r.app
        .on_mouse_up(x, MID_Y, MouseButton::Left, Modifiers::default());
}

/// Press at `from`, pass the threshold, move to `to`.
fn drag(r: &mut Rig, from: f64, to: f64) {
    down(r, from);
    let step = if to > from { 10.0 } else { -10.0 };
    r.app.on_mouse_move(from + step, MID_Y);
    r.app.on_mouse_move(to, MID_Y);
}

/// Tab `i`'s shown left edge (strip-local).
fn shown_x(r: &mut Rig, i: usize) -> f64 {
    strip(&mut r.app).tab_rect(i).map_or(f64::NAN, |t| t.x)
}

#[test]
fn a_move_within_the_threshold_does_not_lift_or_reorder() {
    let mut r = rig(&["A", "B", "C"]);
    down(&mut r, 20.0);
    r.app.on_mouse_move(23.0, MID_Y + 1.0);
    assert!(!strip(&mut r.app).is_dragging());
    up(&mut r, 23.0);
    assert!(r.model.reorders().is_empty());
    assert_eq!(r.model.order(), ["A", "B", "C"]);
}

#[test]
fn dragging_past_a_neighbour_reorders_with_the_right_indices() {
    let mut r = rig(&["A", "B", "C", "D"]);
    // Grabbed 20 px in; its left edge follows to 110, nearest slot 1 (90).
    drag(&mut r, 20.0, 130.0);
    assert!(strip(&mut r.app).is_dragging());
    up(&mut r, 130.0);
    assert_eq!(r.model.reorders(), vec![(0, 1)]);
    frame(&mut r);
    assert_eq!(r.model.order(), ["B", "A", "C", "D"]);
    for _ in 0..30 {
        frame(&mut r);
    }
    // A (now index 1) past two neighbours: left edge 290, nearest slot 3 (270).
    drag(&mut r, TAB_W + 20.0, 310.0);
    up(&mut r, 310.0);
    assert_eq!(r.model.reorders(), vec![(0, 1), (1, 3)]);
    frame(&mut r);
    assert_eq!(r.model.order(), ["B", "C", "D", "A"]);
}

#[test]
fn dragging_left_reorders_toward_the_start() {
    let mut r = rig(&["A", "B", "C", "D"]);
    drag(&mut r, 3.0 * TAB_W + 20.0, 10.0);
    up(&mut r, 10.0);
    assert_eq!(r.model.reorders(), vec![(3, 0)]);
    frame(&mut r);
    assert_eq!(r.model.order(), ["D", "A", "B", "C"]);
}

#[test]
fn a_drop_back_in_its_own_slot_reports_nothing() {
    let mut r = rig(&["A", "B", "C"]);
    drag(&mut r, TAB_W + 20.0, TAB_W + 40.0);
    up(&mut r, TAB_W + 40.0);
    assert!(r.model.reorders().is_empty());
}

#[test]
fn escape_puts_the_tab_back() {
    let mut r = rig(&["A", "B", "C"]);
    drag(&mut r, 20.0, 200.0);
    r.app.on_key_down(Key::Escape, Modifiers::default());
    assert!(!strip(&mut r.app).is_dragging());
    up(&mut r, 200.0);
    assert!(r.model.reorders().is_empty());
    for _ in 0..30 {
        frame(&mut r);
    }
    assert_eq!(shown_x(&mut r, 0), 0.0, "the tab slid home");
    assert_eq!(shown_x(&mut r, 1), TAB_W);
}

#[test]
fn a_lost_capture_puts_the_tab_back() {
    let mut r = rig(&["A", "B", "C"]);
    drag(&mut r, 20.0, 200.0);
    r.app.on_window_deactivated();
    assert!(!strip(&mut r.app).is_dragging());
    assert!(r.model.reorders().is_empty());
}

#[test]
fn the_other_tabs_slide_out_of_the_way() {
    let mut r = rig(&["A", "B", "C"]);
    frame(&mut r);
    // A lifted past B: B's slot is now 0, and it eases there.
    drag(&mut r, 20.0, 130.0);
    frame(&mut r);
    let first = shown_x(&mut r, 1);
    assert!(first < TAB_W && first > 0.0, "B is on its way: {first}");
    assert_eq!(shown_x(&mut r, 0), 110.0, "A stays under the pointer");
    for _ in 0..30 {
        frame(&mut r);
    }
    assert_eq!(shown_x(&mut r, 1), 0.0, "B arrived");
    up(&mut r, 130.0);
    assert_eq!(r.model.reorders(), vec![(0, 1)]);
}

#[test]
fn the_dropped_tab_settles_into_its_new_slot() {
    let mut r = rig(&["A", "B", "C"]);
    drag(&mut r, 20.0, 125.0);
    up(&mut r, 125.0);
    frame(&mut r);
    // The app reordered: A is now index 1, sliding from where it was let go.
    let start = shown_x(&mut r, 1);
    assert!(start > TAB_W && start <= 105.0, "A eases in: {start}");
    for _ in 0..30 {
        frame(&mut r);
    }
    assert_eq!(shown_x(&mut r, 1), TAB_W);
    assert_eq!(shown_x(&mut r, 0), 0.0);
}

#[test]
fn holding_the_drag_at_the_edge_scrolls_the_strip() {
    let names = ["A", "B", "C", "D", "E", "F", "G", "H"];
    let mut r = rig_with(&names, 300.0, |s| s);
    drag(&mut r, 20.0, 290.0);
    for _ in 0..25 {
        frame(&mut r);
    }
    let scrolled = strip(&mut r.app).scroll_x();
    assert!(scrolled > 200.0, "the strip scrolled: {scrolled}");
    // The lifted tab stayed under the pointer.
    assert_eq!(shown_x(&mut r, 0), 270.0);
    up(&mut r, 290.0);
    let reorders = r.model.reorders();
    assert_eq!(reorders.len(), 1);
    assert_eq!(reorders[0].0, 0);
    assert!(
        reorders[0].1 >= 5,
        "dropped among the scrolled-in tabs: {reorders:?}"
    );
}

#[test]
fn a_drop_after_the_tabs_changed_without_a_layout_is_cancelled_rather_than_misapplied() {
    let mut r = rig(&["A", "B", "C", "D"]);
    drag(&mut r, 20.0, 215.0);
    assert!(strip(&mut r.app).is_dragging());
    // A goes away and nothing lays out before the drop: index 0 is B now.
    r.model.remove(1);
    up(&mut r, 215.0);
    assert!(r.model.reorders().is_empty(), "{:?}", r.model.reorders());
    assert_eq!(r.model.order(), ["B", "C", "D"]);
    for _ in 0..30 {
        frame(&mut r);
    }
    assert_eq!(shown_x(&mut r, 0), 0.0);
}

#[test]
fn another_tab_closing_mid_drag_keeps_the_drag_on_its_tab() {
    let mut r = rig(&["A", "B", "C", "D"]);
    // B grabbed 20 px in, its left edge carried to 270.
    drag(&mut r, TAB_W + 20.0, 290.0);
    r.model.remove(1);
    frame(&mut r);
    assert!(strip(&mut r.app).is_dragging());
    up(&mut r, 290.0);
    // B is index 0 now; its edge is held to the end of the run (180), slot 2.
    assert_eq!(r.model.reorders(), vec![(0, 2)]);
    let reorder = r.model.events.borrow().last().cloned();
    assert_eq!(
        reorder,
        Some(DocumentTabsEvent::Reorder {
            from: 0,
            to: 2,
            id: 2
        })
    );
    frame(&mut r);
    assert_eq!(r.model.order(), ["C", "D", "B"]);
}

#[test]
fn the_dragged_tab_closing_mid_drag_ends_the_drag() {
    let mut r = rig(&["A", "B", "C"]);
    drag(&mut r, 20.0, 200.0);
    r.model.remove(1);
    frame(&mut r);
    assert!(!strip(&mut r.app).is_dragging());
    up(&mut r, 200.0);
    assert!(r.model.reorders().is_empty());
    assert_eq!(r.model.order(), ["B", "C"]);
}

#[test]
fn a_close_mid_drag_that_shrinks_the_scroll_keeps_the_tab_under_the_pointer() {
    let names = ["A", "B", "C", "D", "E", "F", "G", "H"];
    let mut r = rig_with(&names, 300.0, |s| s);
    r.app.on_mouse_move(100.0, MID_Y);
    r.app.on_mouse_wheel(100.0, MID_Y, -100.0);
    frame(&mut r);
    let max = 8.0 * TAB_W + 32.0 - 300.0;
    assert_eq!(strip(&mut r.app).scroll_x(), max);
    // H (630..720 in content) is at 178..268 on screen; grab it 22 px in, move left.
    drag(&mut r, 200.0, 150.0);
    frame(&mut r);
    assert_eq!(shown_x(&mut r, 7), 128.0);
    for id in 1..=4 {
        r.model.remove(id);
    }
    // One layout pass of the strip alone.
    strip(&mut r.app).layout(Size::new(300.0, 100.0));
    // E F G H: the scroll clamps to 392 - 300 = 92 and H stays under the pointer.
    assert_eq!(strip(&mut r.app).scroll_x(), 92.0);
    assert_eq!(shown_x(&mut r, 3), 128.0);
    up(&mut r, 150.0);
}
