//! Tab, Shift+Tab and Ctrl+Tab while a popup is open. An open drop-down list
//! or right-click menu is an active modal for the pointer, but encloses no
//! widgets of its own: the keys go on to the next widget around it, which
//! closes a drop-down list. In a dialog (`ModalSheet`, a modal `Window`) that
//! next widget is the dialog's ([`Widget::modal_keeps_focus`]).

use super::*;
use crate::text::Font;
use crate::widgets::{ModalSheet, Window};
use crate::{ComboBox, FlexColumn, Rect, Stack};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

const VIEW: Size = Size {
    width: 400.0,
    height: 300.0,
};

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(TEST_FONT).unwrap())
}

fn field(id: u64) -> Box<dyn Widget> {
    Box::new(TextField::new(font()).with_focus_id(id))
}

/// A field, a drop-down and a field, one under the other.
fn fields_around_a_combo() -> FlexColumn {
    let combo = ComboBox::new(vec!["Apple", "Banana"], 0, font());
    FlexColumn::new()
        .add(field(61))
        .add(Box::new(combo))
        .add(field(62))
}

fn at<'a>(app: &'a App, path: &[usize]) -> &'a dyn Widget {
    let mut widget = app.root();
    for &index in path {
        widget = widget.children()[index].as_ref();
    }
    widget
}

fn press(app: &mut App, key: Key, modifiers: Modifiers) {
    app.on_key_down(key, modifiers);
    app.layout(VIEW);
}

/// Every way Tab moves the focus: whether forward, and the keys held.
fn ways() -> [(bool, Modifiers); 4] {
    [(true, false), (false, false), (true, true), (false, true)].map(|(forward, ctrl)| {
        let modifiers = Modifiers {
            shift: !forward,
            ctrl,
            ..Default::default()
        };
        (forward, modifiers)
    })
}

/// Opens the list of the combo at `column`'s second place, then tabs out of it
/// each way: the list closes, and the focus is on the combo's neighbour.
fn tabs_out_of_the_open_list(mut app: App, column: &[usize]) {
    let place = |index: usize| [column, &[index]].concat();
    app.layout(VIEW);
    for (forward, modifiers) in ways() {
        crate::focus::request_focus(61);
        app.layout(VIEW);
        press(&mut app, Key::Tab, Modifiers::default());
        assert_eq!(app.focused_path(), Some(&place(1)[..]));
        press(&mut app, Key::Enter, Modifiers::default());
        assert!(at(&app, &place(1)).has_active_modal(), "the list is open");

        press(&mut app, Key::Tab, modifiers);
        let next = place(if forward { 2 } else { 0 });
        assert_eq!(app.focused_path(), Some(&next[..]), "{modifiers:?}");
        assert!(!at(&app, &place(1)).has_active_modal(), "{modifiers:?}");
    }
}

#[test]
fn tab_leaves_an_open_drop_down_list_and_closes_it() {
    tabs_out_of_the_open_list(App::new(Box::new(fields_around_a_combo())), &[]);
}

#[test]
fn tab_from_an_open_list_in_a_sheet_goes_to_the_sheets_next_widget() {
    let sheet = ModalSheet::new(Rc::new(Cell::new(true)), Box::new(fields_around_a_combo()));
    let root = Stack::new().add(field(60)).add(Box::new(sheet));
    let mut app = App::new(Box::new(root));
    app.layout(VIEW);
    tabs_out_of_the_open_list(app, &[1, 0]);
}

/// The combo is the sheet's only widget: there is nowhere else to go, and
/// above all not to the field behind the sheet.
#[test]
fn tab_from_an_open_list_never_reaches_behind_the_sheet() {
    let combo = ComboBox::new(vec!["Apple", "Banana"], 0, font());
    let sheet = ModalSheet::new(Rc::new(Cell::new(true)), Box::new(combo));
    let root = Stack::new().add(field(60)).add(Box::new(sheet));
    let mut app = App::new(Box::new(root));
    app.layout(VIEW);
    press(&mut app, Key::Tab, Modifiers::default());
    assert_eq!(app.focused_path(), Some(&[1, 0][..]));
    for (_, modifiers) in ways() {
        press(&mut app, Key::Enter, Modifiers::default());
        press(&mut app, Key::Tab, modifiers);
        assert_eq!(app.focused_path(), Some(&[1, 0][..]), "{modifiers:?}");
    }
}

#[test]
fn tab_goes_round_a_modal_windows_own_widgets() {
    let content = FlexColumn::new().add(field(61)).add(field(62));
    let window = Window::new("Dialog", font(), Box::new(content))
        .with_bounds(Rect::new(50.0, 50.0, 200.0, 150.0))
        .with_modal(true);
    let root = Stack::new().add(field(60)).add(Box::new(window));
    let mut app = App::new(Box::new(root));
    app.layout(VIEW);
    crate::focus::request_focus(61);
    app.layout(VIEW);
    let first = app.focused_path().expect("a focus").to_vec();
    for (_, modifiers) in ways() {
        press(&mut app, Key::Tab, modifiers);
        let second = app.focused_path().expect("a focus").to_vec();
        assert!(second != first && second[0] == 1, "{modifiers:?}");
        press(&mut app, Key::Tab, modifiers);
        assert_eq!(app.focused_path(), Some(&first[..]), "{modifiers:?}");
    }
}

/// A field's right-click menu does not hold Tab: the focus moves on. The menu
/// itself stays until a press or Escape, which it gets as the active modal.
#[test]
fn tab_leaves_a_field_with_its_context_menu_open() {
    for (_, modifiers) in ways() {
        let column = FlexColumn::new().add(field(61)).add(field(62));
        let mut app = App::new(Box::new(column));
        app.layout(VIEW);
        let bounds = at(&app, &[0]).bounds();
        let (x, y) = (
            bounds.x + 20.0,
            VIEW.height - bounds.y - bounds.height / 2.0,
        );
        app.on_mouse_down(x, y, MouseButton::Right, Modifiers::default());
        app.on_mouse_up(x, y, MouseButton::Right, Modifiers::default());
        assert!(at(&app, &[0]).has_active_modal(), "the menu is open");
        assert_eq!(app.focused_path(), Some(&[0][..]));

        press(&mut app, Key::Tab, modifiers);
        assert_eq!(app.focused_path(), Some(&[1][..]), "{modifiers:?}");
        assert!(at(&app, &[0]).has_active_modal());
        press(&mut app, Key::Escape, Modifiers::default());
        assert!(!at(&app, &[0]).has_active_modal());
    }
}
