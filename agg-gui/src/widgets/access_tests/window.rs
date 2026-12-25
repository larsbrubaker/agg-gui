//! Windows and modal sheets for a screen reader: the title-bar buttons, a
//! folded window's content, and what an open dialog hides.

use super::*;

const AT: Rect = Rect {
    x: 50.0,
    y: 100.0,
    width: 200.0,
    height: 150.0,
};

fn window(title: &str) -> Window {
    let content = Button::new("Inside", font());
    Window::new(title, font(), Box::new(content)).with_bounds(AT)
}

fn stack(widgets: Vec<Box<dyn Widget>>) -> Screen {
    let mut stack = Stack::new();
    for w in widgets {
        stack = stack.add(w);
    }
    Screen::of(Box::new(stack))
}

#[test]
fn a_window_is_a_group_with_its_title_and_buttons() {
    let screen = stack(vec![Box::new(window("Tools"))]);
    assert_eq!(
        screen.outline(),
        [
            "Group Tools",
            "Button Collapse",
            "Button Maximize",
            "Button Close",
            "Button Inside"
        ],
        "the title is read once"
    );
    assert!(!screen.named("Tools").node.modal);
}

#[test]
fn a_title_button_is_where_the_mouse_presses_it() {
    for name in ["Collapse", "Maximize", "Close"] {
        let mut screen = stack(vec![Box::new(window("Tools"))]);
        let at = screen.named(name).bounds.center();
        screen.app.on_mouse_down(
            at.x,
            at.y,
            crate::MouseButton::Left,
            crate::Modifiers::default(),
        );
        screen.frame();
        assert!(screen.find(name).is_none(), "{name} was pressed");
    }
}

#[test]
fn collapsing_hides_the_content_and_expanding_brings_it_back() {
    let mut screen = stack(vec![Box::new(window("Tools"))]);
    assert!(screen.click("Collapse"));
    assert_eq!(
        screen.outline(),
        [
            "Group Tools",
            "Button Expand",
            "Button Maximize",
            "Button Close"
        ]
    );
    assert_eq!(screen.named("Tools").bounds.height, 28.0);
    assert!(screen.click("Expand"));
    assert!(screen.find("Inside").is_some());
    assert_eq!(screen.named("Tools").bounds.height, AT.height);
}

#[test]
fn maximizing_and_restoring() {
    let mut screen = stack(vec![Box::new(window("Tools"))]);
    assert!(screen.click("Maximize"));
    assert_eq!(screen.named("Tools").bounds.width, VIEW.width);
    assert!(screen.click("Restore"));
    assert_eq!(screen.named("Tools").bounds.width, AT.width);
}

#[test]
fn closing_runs_on_close_once_even_while_it_fades() {
    let (reasons, tell) = log();
    let (raised, mut raise) = counter();
    let visible = Rc::new(Cell::new(true));
    let mut screen = stack(vec![Box::new(
        window("Tools")
            .with_visible_cell(Rc::clone(&visible))
            .on_close(tell)
            .on_raised(move |_| raise()),
    )]);
    let close = screen.named("Close").id;
    assert!(screen.act(close, AccessAction::Click));
    assert!(!visible.get());
    assert!(!screen.act(close, AccessAction::Click));
    assert_eq!(*reasons.borrow(), [CloseReason::CloseButton]);
    assert_eq!(raised.get(), 1, "a press raises it, as the mouse's");
}

#[test]
fn a_fading_window_offers_nothing() {
    let visible = Rc::new(Cell::new(true));
    let mut w = window("Tools").with_visible_cell(Rc::clone(&visible));
    w.backbuffer_spec();
    visible.set(false);
    w.backbuffer_spec();
    assert!(Widget::is_visible(&w), "still fading");
    assert!(w.access_node().expect("a node").disabled);
}

#[test]
fn only_the_buttons_shown_are_told() {
    let screen = stack(vec![Box::new(
        window("Tools")
            .with_maximizable(false)
            .with_collapsible_cell(Rc::new(Cell::new(false))),
    )]);
    assert_eq!(
        screen.outline(),
        ["Group Tools", "Button Close", "Button Inside"]
    );
    let bare = stack(vec![Box::new(window("Tools").with_chrome(false))]);
    assert_eq!(bare.outline(), ["Group Tools", "Button Inside"]);
}

#[test]
fn a_window_is_called_by_the_title_it_shows() {
    let title = Rc::new(RefCell::new("Now".to_string()));
    let screen = stack(vec![Box::new(
        window("Identity").with_title_cell(Rc::clone(&title)),
    )]);
    assert!(screen.find("Now").is_some() && screen.find("Identity").is_none());
}

#[test]
fn a_modal_window_hides_what_is_behind_it() {
    let visible = Rc::new(Cell::new(false));
    let mut screen = stack(vec![
        Box::new(Button::new("Behind", font())),
        Box::new(
            window("Colour")
                .with_modal(true)
                .with_visible_cell(Rc::clone(&visible)),
        ),
    ]);
    assert_eq!(screen.outline(), ["Button Behind"]);
    let behind = screen.named("Behind").id;
    visible.set(true);
    screen.frame();
    let dialog = screen.role(AccessRole::Dialog).node;
    assert_eq!(dialog.name.as_deref(), Some("Colour"));
    assert!(dialog.modal);
    assert!(screen.find("Inside").is_some() && screen.find("Behind").is_none());
    assert!(!screen.act(behind, AccessAction::Click));
    assert!(screen.click("Close"));
    assert_eq!(screen.outline(), ["Button Behind"]);
}

#[test]
fn a_showing_sheet_hides_what_is_behind_it() {
    let visible = Rc::new(Cell::new(false));
    let content = Button::new("Done", font());
    let mut screen = stack(vec![
        Box::new(Button::new("Behind", font())),
        Box::new(
            ModalSheet::new(Rc::clone(&visible), Box::new(content)).with_access_name("Settings"),
        ),
    ]);
    assert_eq!(screen.outline(), ["Button Behind"]);
    visible.set(true);
    screen.frame();
    assert_eq!(screen.outline(), ["Dialog Settings", "Button Done"]);
    assert!(screen.role(AccessRole::Dialog).node.modal);
}

#[test]
fn a_sheet_is_where_its_panel_is_not_all_it_dims() {
    crate::set_device_scale(2.0);
    let sheet = ModalSheet::new(
        Rc::new(Cell::new(true)),
        Box::new(Button::new("Done", font())),
    );
    let mut screen = stack(vec![Box::new(
        sheet.with_panel_size(Size::new(200.0, 100.0)),
    )]);
    screen
        .app
        .layout(Size::new(VIEW.width * 2.0, VIEW.height * 2.0));
    screen.tree.update(&screen.app, "Test");
    let bounds = screen.role(AccessRole::Dialog).bounds;
    crate::set_device_scale(1.0);
    assert_eq!(bounds, Rect::new(200.0, 500.0, 400.0, 200.0));
}
