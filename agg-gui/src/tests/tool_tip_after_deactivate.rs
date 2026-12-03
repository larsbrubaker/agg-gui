//! The central tooltip controller after the window loses activation in the
//! middle of a press: a press that opens a native file box (or any switch
//! away) never gets its release, so the window losing activation must let go
//! of the press for tips too. Otherwise the controller believes a button is
//! still held and shows no tip anywhere until the user clicks again.
//!
//! Drives the production path: `App` pointer and activation entry points and
//! the per-frame tooltip pass, on the virtual tooltip clock.

use crate::geometry::{Point, Rect};
use crate::layout_props::WidgetBase;
use crate::widgets::tooltip::{
    controller, reset_tooltip_test_state, set_content_factory, tooltip_timings,
};
use crate::{App, Modifiers, MouseButton, Size, Widget};

use super::tool_tip_placement::{Fixed, Restore};

const HEIGHT: f64 = 200.0;

fn tipped(bounds: Rect, tip: &str) -> Box<dyn Widget> {
    let mut w: Box<dyn Widget> = Box::new(Fixed {
        bounds,
        children: Vec::new(),
        size: None,
        base: WidgetBase::new(),
    });
    w.set_tooltip_text(Some(tip.to_string()));
    w
}

/// A 300×200 window: widget "a" on the left third, widget "b" in the middle
/// third, and bare window (no tip) on the right third.
fn window_app() -> App {
    let mut app = App::new(Box::new(Fixed {
        bounds: Rect::default(),
        children: vec![
            tipped(Rect::new(0.0, 0.0, 100.0, HEIGHT), "a"),
            tipped(Rect::new(100.0, 0.0, 100.0, HEIGHT), "b"),
        ],
        size: None,
        base: WidgetBase::new(),
    }));
    app.layout(Size::new(300.0, HEIGHT));
    app
}

fn pin() -> Restore {
    reset_tooltip_test_state();
    controller::reset();
    crate::clock::start_virtual();
    crate::device_scale::set_device_scale(1.0);
    crate::ux_scale::set_ux_scale(1.0);
    // A fixed body, so a tip shows without a system font installed.
    set_content_factory(Some(Box::new(|_text: &str| -> Box<dyn Widget> {
        Box::new(Fixed {
            bounds: Rect::default(),
            children: Vec::new(),
            size: Some(Size::new(80.0, 40.0)),
            base: WidgetBase::new(),
        })
    })));
    Restore
}

fn move_to(app: &mut App, p: Point) {
    app.on_mouse_move(p.x, HEIGHT - p.y);
    app.update_tooltips_for_test();
}

/// Press at `p`, then the window loses activation before the release (the
/// release goes to the file box) and later gets it back.
fn press_then_switch_away_and_back(app: &mut App, p: Point) {
    move_to(app, p);
    app.on_mouse_down(p.x, HEIGHT - p.y, MouseButton::Left, Modifiers::default());
    app.update_tooltips_for_test();
    app.on_window_deactivated();
    app.update_tooltips_for_test();
    app.on_window_activated();
    app.update_tooltips_for_test();
}

/// Hover `p` for the full initial delay and return the tip showing then.
fn tip_after_hovering(app: &mut App, p: Point) -> Option<String> {
    move_to(app, p);
    crate::clock::advance(tooltip_timings().initial_delay);
    app.update_tooltips_for_test();
    controller::visible_text()
}

#[test]
fn tip_shows_on_another_widget_after_a_press_lost_to_deactivation() {
    let _restore = pin();
    let mut app = window_app();

    press_then_switch_away_and_back(&mut app, Point::new(50.0, 100.0));

    assert_eq!(
        tip_after_hovering(&mut app, Point::new(150.0, 100.0)).as_deref(),
        Some("b"),
        "the press whose release went elsewhere must not hold tips down"
    );
}

#[test]
fn tip_shows_after_a_press_on_bare_window_lost_to_deactivation() {
    let _restore = pin();
    let mut app = window_app();

    press_then_switch_away_and_back(&mut app, Point::new(250.0, 100.0));

    assert_eq!(
        tip_after_hovering(&mut app, Point::new(50.0, 100.0)).as_deref(),
        Some("a"),
    );
}

#[test]
fn pressed_widget_keeps_its_tip_down_until_the_pointer_leaves_and_returns() {
    // Deactivation ends the press, not the press's hiding of the pressed
    // widget's tip: as after an ordinary click, it waits for a re-entry.
    let _restore = pin();
    let mut app = window_app();

    press_then_switch_away_and_back(&mut app, Point::new(50.0, 100.0));
    assert_eq!(tip_after_hovering(&mut app, Point::new(60.0, 100.0)), None);

    move_to(&mut app, Point::new(250.0, 100.0));
    assert_eq!(
        tip_after_hovering(&mut app, Point::new(50.0, 100.0)).as_deref(),
        Some("a"),
    );
}
