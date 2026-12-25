//! The slider for a screen reader: its range and value text, and stepping and
//! setting it, over the ranges a slider supports.

use super::*;

type Log = Rc<RefCell<Vec<f64>>>;

/// `slider` named "S", with logs of its `on_change` and `on_release`.
fn screen_of(slider: Slider) -> (Screen, Log, Log) {
    let (changed, change) = log();
    let (released, release) = log();
    let slider = slider
        .on_change(change)
        .on_release(release)
        .with_access_name("S");
    (Screen::one(slider), changed, released)
}

fn range(screen: &Screen) -> Option<AccessRange> {
    screen.role(AccessRole::Slider).node.range
}

fn value(screen: &Screen) -> f64 {
    range(screen).expect("a range").value
}

#[test]
fn it_tells_its_range_and_steps_and_sets_as_whole_edits() {
    let (mut screen, changed, released) = screen_of(
        Slider::new(50.0, 0.0, 100.0, font())
            .with_step(5.0)
            .with_suffix(" %"),
    );
    let node = screen.role(AccessRole::Slider);
    let id = node.id;
    assert_eq!(screen.outline(), ["Slider S"]);
    assert_eq!(node.node.value.as_deref(), Some("50 %"));
    assert!(!node.node.vertical);
    let r = node.node.range.expect("a range");
    assert_eq!(
        (r.value, r.min, r.max, r.step),
        (50.0, 0.0, 100.0, Some(5.0))
    );
    for kind in [
        AccessActionKind::Increment,
        AccessActionKind::Decrement,
        AccessActionKind::SetValue,
        AccessActionKind::Focus,
    ] {
        assert!(node.node.actions.contains(&kind), "{kind:?}");
    }
    assert!(screen.act(id, AccessAction::Increment));
    assert_eq!(value(&screen), 55.0);
    assert!(screen.act(id, AccessAction::Decrement));
    assert!(screen.act(id, AccessAction::SetValue(23.0)));
    assert_eq!(value(&screen), 25.0, "set to the nearest step");
    assert!(screen.act(id, AccessAction::SetValue(1e9)));
    assert_eq!(value(&screen), 100.0, "kept in the range");
    assert_eq!(*changed.borrow(), [55.0, 50.0, 25.0, 100.0]);
    assert_eq!(*released.borrow(), *changed.borrow());
}

#[test]
fn a_vertical_slider_says_so() {
    let (screen, ..) = screen_of(
        Slider::new(0.5, 0.0, 1.0, font()).with_orientation(slider::SliderOrientation::Vertical),
    );
    assert!(screen.role(AccessRole::Slider).node.vertical);
}

#[test]
fn a_reversed_range_is_told_low_to_high_and_increment_raises_it() {
    // Without a step of its own a reversed slider moves along its track; with
    // one it adds the step.
    for step in [None, Some(1.0)] {
        let mut slider = Slider::new(5.0, 10.0, 0.0, font());
        if let Some(step) = step {
            slider = slider.with_step(step);
        }
        let (mut screen, ..) = screen_of(slider);
        let r = range(&screen).expect("a range");
        assert_eq!((r.min, r.max, r.step), (0.0, 10.0, step));
        let id = screen.role(AccessRole::Slider).id;
        assert!(screen.act(id, AccessAction::Increment));
        let raised = value(&screen);
        assert!(raised > 5.0, "{step:?}: {raised}");
        assert!(screen.act(id, AccessAction::Decrement));
        assert!(value(&screen) < raised, "{step:?}");
    }
}

#[test]
fn a_logarithmic_slider_steps_both_ways() {
    let (mut screen, ..) = screen_of(
        Slider::new(100.0, 1.0, 10000.0, font())
            .with_logarithmic(true)
            .with_step(0.0),
    );
    assert_eq!(range(&screen).expect("a range").step, None, "no fixed step");
    let id = screen.role(AccessRole::Slider).id;
    assert!(screen.act(id, AccessAction::Increment));
    let raised = value(&screen);
    assert!(raised > 100.0);
    assert!(screen.act(id, AccessAction::Decrement));
    assert!(value(&screen) < raised);
}

#[test]
fn an_endless_slider_is_told_by_its_text_alone() {
    let (mut screen, changed, _) = screen_of(
        Slider::new(10.0, f64::NEG_INFINITY, f64::INFINITY, font()).with_logarithmic(true),
    );
    let node = screen.role(AccessRole::Slider);
    assert_eq!(node.node.range, None);
    assert_eq!(node.node.value.as_deref(), Some("10.00"));
    assert!(!node.node.actions.contains(&AccessActionKind::SetValue));
    assert!(screen.act(node.id, AccessAction::Increment));
    let raised = changed.borrow()[0];
    assert!(raised.is_finite() && raised > 10.0, "{raised}");
}

#[test]
fn an_integer_slider_keeps_to_whole_numbers() {
    let (mut screen, changed, _) = screen_of(
        Slider::new(3.0, 0.0, 9.0, font())
            .with_integer(true)
            .with_step(1.0),
    );
    let node = screen.role(AccessRole::Slider);
    assert_eq!(node.node.value.as_deref(), Some("3"));
    assert_eq!(node.node.range.expect("a range").step, Some(1.0));
    assert!(screen.act(node.id, AccessAction::Increment));
    assert!(screen.act(node.id, AccessAction::SetValue(6.6)));
    assert_eq!(*changed.borrow(), [4.0, 7.0]);
}
