//! Segmented controls for a screen reader: a radio group whose options are
//! the segments, of which some may be off.

use super::*;
use crate::{Key, Modifiers};

const ON: Option<AccessToggled> = Some(AccessToggled::On);
const OFF: Option<AccessToggled> = Some(AccessToggled::Off);

fn period(cell: &Rc<Cell<usize>>) -> SegmentedControl {
    SegmentedControl::new(vec!["Day", "Week", "Month"], Rc::clone(cell), font())
}

fn toggled(screen: &Screen) -> Vec<Option<AccessToggled>> {
    ["Day", "Week", "Month"]
        .iter()
        .map(|name| screen.named(name).node.toggled)
        .collect()
}

#[test]
fn a_segmented_control_is_a_radio_group_of_its_segments() {
    let cell = Rc::new(Cell::new(1));
    let mut screen = Screen::one(period(&cell).with_access_name("Period"));
    assert_eq!(
        screen.outline(),
        [
            "RadioGroup Period",
            "RadioButton Day",
            "RadioButton Week",
            "RadioButton Month"
        ],
        "the labels are the segments' names"
    );
    assert_eq!(toggled(&screen), [OFF, ON, OFF]);
    assert_eq!(screen.named("Day").node.actions, [AccessActionKind::Click]);
    // Changed from outside, before the control's next layout.
    cell.set(2);
    screen.tree.update(&screen.app, "Test");
    assert_eq!(toggled(&screen), [OFF, OFF, ON]);
    let at_rest = screen.tree.update(&screen.app, "Test");
    assert!(at_rest.is_empty());
}

#[test]
fn a_segment_is_chosen_as_by_a_press() {
    let cell = Rc::new(Cell::new(0));
    let (told, tell) = log();
    let mut screen = Screen::one(period(&cell).on_change(tell).with_access_name("Period"));
    let ids = screen.named("Period").children;
    assert!(screen.click("Month"));
    assert_eq!(toggled(&screen), [OFF, OFF, ON]);
    assert_eq!(cell.get(), 2);
    assert!(screen.click("Month"), "nothing to change is no refusal");
    assert_eq!(*told.borrow(), [2], "told of a change only, as by a press");
    assert_eq!(screen.named("Period").children, ids);
}

#[test]
fn a_segment_is_where_the_mouse_presses_it() {
    let cell = Rc::new(Cell::new(0));
    let mut screen = Screen::one(period(&cell));
    for (i, name) in ["Day", "Week", "Month"].iter().enumerate().rev() {
        let at = screen.named(name).bounds.center();
        let (left, mods) = (crate::MouseButton::Left, Modifiers::default());
        screen.app.on_mouse_down(at.x, at.y, left, mods);
        screen.app.on_mouse_up(at.x, at.y, left, mods);
        assert_eq!(cell.get(), i, "{name}");
    }
}

#[test]
fn a_segment_that_is_off_is_told_and_refused() {
    let cell = Rc::new(Cell::new(0));
    let week_on = Rc::new(Cell::new(false));
    let read = Rc::clone(&week_on);
    let (told, tell) = log();
    let mut screen = Screen::one(
        period(&cell)
            .with_segment_enabled_fn(move |i| i != 1 || read.get())
            .on_change(tell)
            .with_access_name("Period"),
    );
    let week = screen.named("Week");
    assert!(week.node.disabled && week.node.actions.is_empty());
    assert!(!screen.named("Month").node.disabled);
    assert!(!screen.click("Week"));
    week_on.set(true);
    screen.frame();
    assert!(!screen.named("Week").node.disabled);
    // Off again since the client was told.
    week_on.set(false);
    assert!(!screen
        .tree
        .perform(&mut screen.app, week.id, &AccessAction::Click));
    assert_eq!(cell.get(), 0);
    assert!(told.borrow().is_empty());
}

#[test]
fn a_segmented_control_that_is_off_offers_nothing() {
    let cell = Rc::new(Cell::new(0));
    let mut screen = Screen::one(
        period(&cell)
            .with_enabled_fn(|| false)
            .with_access_name("Period"),
    );
    for name in ["Period", "Day", "Week", "Month"] {
        let node = screen.named(name);
        assert!(node.node.disabled && !node.focusable, "{name}");
        assert!(!screen.act(node.id, AccessAction::Click), "{name}");
        assert!(!screen.act(node.id, AccessAction::Focus), "{name}");
    }
    assert_eq!(cell.get(), 0);
}

#[test]
fn the_focus_follows_the_chosen_segment() {
    let cell = Rc::new(Cell::new(1));
    let on = Rc::new(Cell::new(true));
    let read = Rc::clone(&on);
    let mut screen = Screen::one(
        period(&cell)
            .with_segment_enabled_fn(move |i| i != 2 || read.get())
            .with_access_name("Period"),
    );
    let (group, day) = (screen.named("Period").id, screen.named("Day").id);
    assert!(screen.act(group, AccessAction::Focus));
    assert_eq!(screen.focused(), "Week");
    assert!(!screen.act(day, AccessAction::Focus), "only by choosing it");
    screen.key(Key::ArrowRight, Modifiers::default());
    assert_eq!(screen.focused(), "Month");
    // Nothing that is off has the focus.
    on.set(false);
    screen.frame();
    assert_eq!(screen.focused(), "Period");
}
