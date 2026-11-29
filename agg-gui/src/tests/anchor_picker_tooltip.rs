//! `AnchorPicker` through the `App`: the central tooltip controller shows the
//! hovered cell's caller-supplied name and re-arms when the pointer moves to
//! another cell, and a click focuses the picker so the arrow keys move its
//! selection, as for agg-gui's other focusable controls.
//!
//! Drives the production path: `App` layout, real pointer and key events, the
//! virtual tooltip clock and `App::paint` into a `PaintRecorder`.

use super::keyboard_lift_harness::{ScaleGuard, SystemFontGuard, TooltipGuard};
use super::paint_recorder::PaintRecorder;
use super::*;

use crate::text::Font;
use crate::widgets::tooltip::{controller, tooltip_timings};
use crate::{AnchorChoice, AnchorPicker, AnchorSide};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

const VP: Size = Size {
    width: 200.0,
    height: 100.0,
};

fn guards() -> (ScaleGuard, TooltipGuard, SystemFontGuard) {
    (
        ScaleGuard::set(1.0, 1.0),
        TooltipGuard::new(),
        SystemFontGuard::set(Arc::new(Font::from_slice(TEST_FONT).expect("test font"))),
    )
}

fn paint(app: &mut App) {
    let mut ctx = PaintRecorder::new();
    app.paint(&mut ctx);
}

/// The logical (Y-up) centre of `cell` for a picker at the root's origin.
fn cell_center(cell: AnchorChoice) -> (f64, f64) {
    let r = AnchorPicker::new(Rc::new(Cell::new(cell))).cell_rect(cell);
    (r.x + r.width * 0.5, r.y + r.height * 0.5)
}

fn hover(app: &mut App, cell: AnchorChoice) {
    let (x, y) = cell_center(cell);
    app.on_mouse_move(x, VP.height - y);
}

fn named_picker(selected: Rc<Cell<AnchorChoice>>) -> AnchorPicker {
    let mut p = AnchorPicker::new(selected);
    for cell in AnchorChoice::ALL {
        let name = format!("{:?} {:?}", cell.v, cell.h);
        p = p.with_cell_tooltip(cell, name);
    }
    p
}

#[test]
fn hovered_cell_shows_its_name_and_a_new_cell_rearms_the_tip() {
    let _g = guards();
    let selected = Rc::new(Cell::new(AnchorChoice::CENTER));
    let mut app = App::new(Box::new(named_picker(selected)));
    app.layout(VP);

    let front_left = AnchorChoice::new(AnchorSide::Start, AnchorSide::Start);
    hover(&mut app, front_left);
    paint(&mut app);
    crate::clock::advance(tooltip_timings().initial_delay + Duration::from_millis(10));
    paint(&mut app);
    assert_eq!(controller::visible_text().as_deref(), Some("Start Start"));

    hover(
        &mut app,
        AnchorChoice::new(AnchorSide::End, AnchorSide::End),
    );
    paint(&mut app);
    assert!(!controller::is_visible(), "another cell re-arms the tip");
    crate::clock::advance(tooltip_timings().reshow_delay + Duration::from_millis(10));
    paint(&mut app);
    assert_eq!(controller::visible_text().as_deref(), Some("End End"));
}

#[test]
fn a_click_focuses_the_picker_and_arrows_then_move_the_selection() {
    let _g = guards();
    let selected = Rc::new(Cell::new(AnchorChoice::CENTER));
    let fired = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&fired);
    let picker = named_picker(Rc::clone(&selected)).on_change(move |c| log.borrow_mut().push(c));
    let mut app = App::new(Box::new(picker));
    app.layout(VP);

    let top_right = AnchorChoice::new(AnchorSide::End, AnchorSide::End);
    let (x, y) = cell_center(top_right);
    app.on_mouse_move(x, VP.height - y);
    app.on_mouse_down(x, VP.height - y, MouseButton::Left, Modifiers::default());
    app.on_mouse_up(x, VP.height - y, MouseButton::Left, Modifiers::default());
    assert_eq!(selected.get(), top_right);

    app.on_key_down(Key::ArrowDown, Modifiers::default());
    app.on_key_down(Key::ArrowLeft, Modifiers::default());
    app.on_key_down(Key::ArrowRight, Modifiers::default());
    app.on_key_down(Key::ArrowRight, Modifiers::default());
    let right_middle = AnchorChoice::new(AnchorSide::End, AnchorSide::Center);
    assert_eq!(selected.get(), right_middle);
    assert_eq!(
        *fired.borrow(),
        vec![top_right, right_middle, AnchorChoice::CENTER, right_middle,],
        "one callback per change; the clamped Right fires nothing"
    );
}
