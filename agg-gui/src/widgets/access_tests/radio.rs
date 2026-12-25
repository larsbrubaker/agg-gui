//! Radio buttons and radio groups for a screen reader: one option on at a
//! time, where each is, and where the focus lands.

use super::*;

const ON: Option<AccessToggled> = Some(AccessToggled::On);
const OFF: Option<AccessToggled> = Some(AccessToggled::Off);

fn toggled(screen: &Screen, name: &str) -> Option<AccessToggled> {
    screen.named(name).node.toggled
}

#[test]
fn choosing_a_radio_button_unchecks_its_siblings() {
    let (clicks, add) = counter();
    let (a_told, a_tell) = log();
    let mut screen = Screen::column(vec![
        Box::new(
            RadioButton::new("A", font())
                .with_checked(true)
                .on_checked_state_changed(a_tell),
        ),
        Box::new(RadioButton::new("B", font()).on_click(add)),
    ]);
    assert_eq!(screen.outline(), ["RadioButton A", "RadioButton B"]);
    assert_eq!(screen.named("B").node.actions, CLICK_FOCUS);
    assert_eq!((toggled(&screen, "A"), toggled(&screen, "B")), (ON, OFF));
    assert!(screen.click("B"));
    assert_eq!((toggled(&screen, "A"), toggled(&screen, "B")), (OFF, ON));
    assert_eq!(clicks.get(), 1);
    assert_eq!(*a_told.borrow(), [false]);
}

#[test]
fn a_radio_group_tells_and_changes_its_live_selection() {
    let cell = Rc::new(Cell::new(1));
    let (told, tell) = log();
    let mut screen = Screen::one(
        RadioGroup::new(vec!["Low", "Medium", "High"], 0, font())
            .with_selected_cell(Rc::clone(&cell))
            .on_change(tell)
            .with_access_name("Quality"),
    );
    assert_eq!(
        screen.outline(),
        [
            "RadioGroup Quality",
            "RadioButton Low",
            "RadioButton Medium",
            "RadioButton High"
        ]
    );
    assert_eq!(toggled(&screen, "Medium"), ON);
    assert!(screen.click("High"));
    assert_eq!(
        (toggled(&screen, "Medium"), toggled(&screen, "High")),
        (OFF, ON)
    );
    assert_eq!(cell.get(), 2);
    // A press on the selected option tells `on_change` again, as the mouse's.
    assert!(screen.click("High"));
    assert_eq!(*told.borrow(), [2, 2]);
    // Changed from outside, before the group's next layout.
    cell.set(0);
    screen.tree.update(&screen.app, "Test");
    assert_eq!(
        (toggled(&screen, "Low"), toggled(&screen, "High")),
        (ON, OFF)
    );
}

#[test]
fn the_focus_is_on_the_selected_option() {
    let mut screen =
        Screen::one(RadioGroup::new(vec!["A", "B"], 1, font()).with_access_name("Group"));
    let focus = |s: &Screen| s.tree.full().expect("updated").focus;
    let (group, a, b) = (
        screen.named("Group").id,
        screen.named("A").id,
        screen.named("B").id,
    );
    assert!(screen.act(group, AccessAction::Focus));
    assert_eq!(focus(&screen), b);
    assert!(!screen.act(a, AccessAction::Focus), "only by choosing it");
    assert!(screen.act(b, AccessAction::Focus));
    assert_eq!(focus(&screen), b);
    assert!(screen.click("A"));
    assert_eq!(focus(&screen), a, "it follows the selection");
}

#[test]
fn an_option_is_where_its_dot_and_label_are() {
    let names = ["First", "Second", "Third", "Fourth"];
    for wrap in [false, true] {
        let mut group = RadioGroup::new(names.to_vec(), 0, font()).with_horizontal_wrap(wrap);
        // Narrow enough to wrap onto several lines.
        let size = group.layout(Size::new(160.0, 300.0));
        group.set_bounds(Rect::new(0.0, 0.0, size.width, size.height));
        let parts = group.access_node().expect("a node").virtual_children;
        assert_eq!(parts.len(), names.len());
        for (i, part) in parts.iter().enumerate() {
            let label = group.children()[i].bounds();
            let b = part.bounds;
            // The dot is 14 wide and ends one gap (8) before the label.
            let dot_left = label.x - 8.0 - 14.0;
            assert!(b.x <= dot_left && b.right() >= label.right(), "{wrap} {i}");
            assert!(b.y <= label.y && b.top() >= label.top(), "{wrap} {i}");
            for (j, other) in parts.iter().enumerate() {
                assert!(i == j || !b.contains(other.bounds.center()), "{wrap} {i}");
            }
        }
    }
}
