//! Number boxes and drag values for a screen reader, and the widgets that hold
//! a text field: each field is told of once.

use super::*;
use crate::{Key, Modifiers, MouseButton};

type Commits = Rc<RefCell<Vec<NumberCommit>>>;

fn number(allow_decimals: bool) -> (NumberEdit, Commits) {
    let (commits, mut commit) = log::<NumberCommit>();
    let options = NumberEditOptions {
        starting_value: 5.0,
        allow_decimals,
        max_value: 20.0,
        increment: 2.0,
        ..NumberEditOptions::default()
    };
    let edit = NumberEdit::new(font(), options)
        .expect("valid options")
        .on_edit_complete(move |c| commit(c.clone()));
    (edit, commits)
}

fn key(screen: &mut Screen, key: Key) {
    screen.key(key, Modifiers::default());
}

fn set(text: &str) -> AccessAction {
    AccessAction::SetText(text.to_owned())
}

fn range(screen: &Screen, id: AccessNodeId) -> (f64, f64, f64, Option<f64>) {
    let range = screen.tree.node(id).expect("reported").node.range;
    let r = range.expect("a range");
    (r.value, r.min, r.max, r.step)
}

#[test]
fn a_number_box_is_one_node_with_its_name() {
    let (edit, _) = number(false);
    let mut screen = Screen::one(edit.with_access_name("Width"));
    assert_eq!(screen.outline(), ["SpinButton Width"]);
    let node = screen.named("Width");
    assert_eq!(screen.text(node.id), "5");
    assert_eq!(range(&screen, node.id), (5.0, 0.0, 20.0, Some(2.0)));
    assert!(node.focusable);
    screen.frame();
    assert_eq!(screen.named("Width").id, node.id);
    assert!(screen.act(node.id, AccessAction::Focus));
    assert_eq!(screen.focused(), "Width");
}

#[test]
fn a_number_box_is_called_by_its_tooltip_when_it_has_no_name() {
    let (edit, _) = number(false);
    let screen = Screen::one(Widget::with_tooltip(edit, "Wall height"));
    assert_eq!(screen.outline(), ["SpinButton Wall height"]);
}

#[test]
fn a_number_a_client_sets_is_committed_as_a_typed_one() {
    let (edit, commits) = number(false);
    let mut screen = Screen::one(edit.with_access_name("Width"));
    let id = screen.named("Width").id;
    key(&mut screen, Key::Tab);
    assert!(screen.act(id, set("50")));
    assert_eq!(screen.text(id), "50", "still being typed");
    assert!(commits.borrow().is_empty());
    assert!(!screen.act(id, set("wide")), "its filter judges the whole");
    assert!(!screen.act(id, set("1.5")));
    key(&mut screen, Key::Enter);
    assert_eq!(screen.text(id), "20");
    assert_eq!(commits.borrow().len(), 1);
    assert_eq!(commits.borrow()[0].value, 20.0);
    // Without the focus there is no Enter to come.
    screen.blur();
    assert!(screen.act(id, set("007")));
    assert_eq!(screen.text(id), "7");
    assert_eq!(commits.borrow().len(), 2);
    assert!(screen.act(id, set("")));
    assert_eq!(screen.text(id), "7", "the last good value");
}

#[test]
fn a_number_box_steps_as_its_arrow_keys_do() {
    let (edit, commits) = number(false);
    let mut screen = Screen::one(edit.with_access_name("Width"));
    let id = screen.named("Width").id;
    assert!(screen.act(id, AccessAction::Increment));
    assert_eq!(range(&screen, id).0, 7.0);
    assert_eq!(
        (screen.text(id).as_str(), screen.selection(id)),
        ("7", (0, 1))
    );
    assert!(screen.act(id, AccessAction::Decrement));
    assert!(screen.act(id, AccessAction::SetValue(3.7)));
    assert_eq!(screen.text(id), "4", "it holds whole numbers");
    assert!(screen.act(id, AccessAction::SetValue(-0.4)));
    assert_eq!(screen.text(id), "0", "without a sign");
    assert!(screen.act(id, AccessAction::SetValue(99.0)));
    let values: Vec<f64> = commits.borrow().iter().map(|c| c.value).collect();
    assert_eq!(values, [7.0, 5.0, 4.0, 0.0, 20.0]);
}

#[test]
fn a_number_box_that_can_not_be_changed_offers_no_change() {
    let (edit, _) = number(true);
    let edit = edit.map_field(|f| f.with_read_only(true));
    let mut screen = Screen::one(edit.with_access_name("Width"));
    let node = screen.named("Width");
    let kinds = [AccessActionKind::SetTextSelection, AccessActionKind::Focus];
    assert!(node.node.read_only);
    assert_eq!(node.node.actions, kinds);
    assert!(!screen.act(node.id, AccessAction::Increment));
    // The app steps this one itself.
    let (edit, _) = number(true);
    let screen = Screen::one(edit.with_arrow_stepping(false));
    let actions = screen.role(AccessRole::SpinButton).node.actions;
    assert!(!actions.contains(&AccessActionKind::Increment));
    assert!(actions.contains(&AccessActionKind::SetValue));
}

fn drag(value: DragValue) -> (Screen, AccessNodeId, Rc<RefCell<Vec<f64>>>) {
    let (told, tell) = log();
    let screen = Screen::one(value.on_change(tell).with_access_name("Angle"));
    let id = screen.named("Angle").id;
    (screen, id, told)
}

#[test]
fn a_drag_value_is_stepped_and_set() {
    let cell = Rc::new(Cell::new(30.0));
    let value = DragValue::new(30.0, 0.0, 45.0, font())
        .with_step(10.0)
        .with_decimals(0)
        .with_suffix("°")
        .with_value_cell(Rc::clone(&cell));
    let (mut screen, id, told) = drag(value);
    assert_eq!(screen.outline(), ["SpinButton Angle"]);
    let node = screen.named("Angle").node;
    assert_eq!(node.value.as_deref(), Some("30°"));
    assert_eq!(range(&screen, id), (30.0, 0.0, 45.0, Some(10.0)));
    assert!(screen.act(id, AccessAction::Increment));
    assert_eq!(cell.get(), 40.0);
    assert!(screen.act(id, AccessAction::Increment));
    assert!(screen.act(id, AccessAction::SetValue(12.0)));
    assert!(screen.act(id, AccessAction::Decrement));
    assert!(screen.act(id, AccessAction::Decrement));
    assert_eq!(*told.borrow(), [40.0, 45.0, 10.0, 0.0], "each once");
    // What another widget set is what is stepped from.
    cell.set(20.0);
    let step = AccessAction::Increment;
    assert!(screen.tree.perform(&mut screen.app, id, &step));
    assert_eq!(cell.get(), 30.0);
}

#[test]
fn a_drag_value_without_steps_moves_as_a_pixel_of_a_drag() {
    let value = DragValue::new(1.0, 0.0, f64::INFINITY, font()).with_speed(0.25);
    let (mut screen, id, told) = drag(value);
    let node = screen.named("Angle").node;
    assert_eq!(node.range, None, "an endless range is none");
    assert!(!node.actions.contains(&AccessActionKind::SetValue));
    assert!(screen.act(id, AccessAction::Increment));
    assert_eq!(*told.borrow(), [1.25]);
}

#[test]
fn the_inline_edit_of_a_drag_value_is_a_text() {
    let (mut screen, id, told) = drag(DragValue::new(3.0, 0.0, 90.0, font()).with_decimals(0));
    let at = screen.named("Angle").bounds.center();
    screen.app.on_mouse_move(at.x, at.y);
    let (left, mods) = (MouseButton::Left, Modifiers::default());
    screen.app.on_mouse_down(at.x, at.y, left, mods);
    screen.app.on_mouse_up(at.x, at.y, left, mods);
    screen.frame();
    let node = screen.named("Angle");
    assert_eq!((node.id, node.node.role), (id, AccessRole::SpinButton));
    assert_eq!((node.node.value, node.node.range), (None, None));
    screen.type_text("4");
    assert_eq!(
        (screen.text(id).as_str(), screen.selection(id)),
        ("34", (2, 2))
    );
    key(&mut screen, Key::ArrowLeft);
    assert_eq!(screen.selection(id), (1, 1));
    let place = |anchor, caret| AccessAction::SetTextSelection { anchor, caret };
    assert!(!screen.act(id, place(0, 1)), "it has no selection");
    assert!(screen.act(id, place(0, 0)));
    assert!(!screen.act(id, set("1e5")));
    assert_eq!(
        (screen.text(id).as_str(), screen.selection(id)),
        ("34", (0, 0))
    );
    assert!(screen.act(id, set("77")));
    assert!(told.borrow().is_empty(), "not taken over yet");
    key(&mut screen, Key::Enter);
    assert_eq!(*told.borrow(), [77.0]);
    let node = screen.named("Angle").node;
    assert_eq!(node.value.as_deref(), Some("77"));
}

#[test]
fn a_click_on_a_drag_value_opens_its_edit_with_the_focus() {
    let (edit, _) = number(false);
    let (told, tell) = log();
    let value = DragValue::new(3.0, 0.0, 90.0, font()).with_decimals(0);
    let mut screen = Screen::column(vec![
        Box::new(edit.with_access_name("Width")),
        Box::new(value.on_change(tell).with_access_name("Angle")),
    ]);
    let id = screen.named("Width").id;
    assert!(screen.act(id, AccessAction::Focus));
    assert!(screen.click("Angle"));
    assert_eq!(screen.focused(), "Angle");
    let node = screen.named("Angle");
    assert_eq!(screen.text(node.id), "3");
    assert!(!node.node.actions.contains(&AccessActionKind::Click));
    assert!(!screen.act(node.id, AccessAction::Click), "it is open");
    screen.type_text("4");
    key(&mut screen, Key::Enter);
    assert_eq!(*told.borrow(), [34.0]);
    assert_eq!(screen.focused(), "Angle");
    // With the focus there already.
    assert!(screen.click("Angle"));
    screen.type_text("5");
    assert_eq!(screen.text(node.id), "345");
    screen.blur();
    assert_eq!(*told.borrow(), [34.0, 90.0], "leaving takes it over");
}

#[test]
fn a_field_in_another_widget_is_told_of_once() {
    let picker = ColorWheelPicker::new(crate::Color::rgb(1.0, 0.0, 0.0), font());
    let screen = Screen::one(picker);
    let hex = screen.role(AccessRole::TextInput).node;
    assert_eq!(hex.name.as_deref(), Some("Hex color"));
    let field = TextField::new(font()).with_access_name("Find");
    let screen = Screen::one(Named::new("search", Box::new(field)));
    assert_eq!(screen.outline(), ["TextInput Find"]);
}

#[test]
fn a_request_ends_a_drag_in_a_number_box() {
    let (left, mods) = (MouseButton::Left, Modifiers::default());
    let options = NumberEditOptions {
        starting_value: 12345.0,
        ..NumberEditOptions::default()
    };
    let edit = NumberEdit::new(font(), options).expect("valid options");
    let mut screen = Screen::one(edit.with_access_name("Width"));
    let node = screen.named("Width");
    let run = screen
        .tree
        .text_run(node.id, node.text.expect("a text").runs[0]);
    let at = run.expect("told").bounds.center();
    screen.app.on_mouse_down(at.x, at.y, left, mods);
    screen.app.on_mouse_up(at.x, at.y, left, mods);
    screen.app.on_mouse_down(at.x, at.y, left, mods);
    assert!(screen.act(node.id, AccessAction::SetValue(5.0)));
    screen.app.on_mouse_move(at.x + 9.0, at.y);
    screen.frame();
    assert_eq!(screen.selection(node.id), (0, 1));
    screen.type_text("7");
    assert_eq!(screen.text(node.id), "7");
}

#[test]
fn a_request_ends_the_drag_of_a_drag_value() {
    let (left, mods) = (MouseButton::Left, Modifiers::default());
    let value = DragValue::new(30.0, 0.0, 90.0, font()).with_decimals(0);
    let (mut screen, id, told) = drag(value);
    let at = screen.named("Angle").bounds.center();
    screen.app.on_mouse_down(at.x, at.y, left, mods);
    screen.app.on_mouse_move(at.x + 10.0, at.y);
    assert!(screen.act(id, AccessAction::SetValue(3.0)));
    screen.app.on_mouse_move(at.x + 20.0, at.y);
    screen.app.on_mouse_up(at.x + 20.0, at.y, left, mods);
    screen.frame();
    assert_eq!(told.borrow().last(), Some(&3.0));
    let node = screen.named("Angle").node;
    assert_eq!(node.value.as_deref(), Some("3"), "and no edit opened");
}
