//! The menu bar for a screen reader: its titles, the open menu's rows and the
//! focus on them while the app's focus stays on a field, each action, rows
//! replaced under an open menu, and the mouse working right after.

use super::menu::{desktop, key, press, Log};
use super::*;
use crate::widgets::menu::{MenuBar, MenuBarStrip, MenuItemsUpdate, MenuOrientation, TopMenu};
use crate::{Key, MenuEntry, MenuItem, Modifiers, MouseButton, Point};

fn file_items() -> Vec<MenuEntry> {
    vec![
        MenuItem::action("New", "new").into(),
        MenuItem::action("Save", "save")
            .shortcut("Alt+S")
            .tooltip("To disk")
            .into(),
        MenuEntry::Separator,
        MenuItem::submenu(
            "Export",
            vec![
                MenuItem::action("PNG", "png").into(),
                MenuItem::submenu("Deep", vec![MenuItem::action("Leaf", "leaf").into()]).into(),
            ],
        )
        .into(),
        MenuItem::action("Print", "print").disabled().into(),
    ]
}

fn view_items() -> Vec<MenuEntry> {
    vec![
        MenuItem::action("Grid", "grid")
            .checked(true)
            .keep_open()
            .into(),
        MenuItem::action("Small", "small")
            .radio(true)
            .keep_open()
            .into(),
        MenuItem::action("Large", "large")
            .radio(false)
            .keep_open()
            .into(),
    ]
}

fn menus() -> Vec<TopMenu> {
    vec![
        TopMenu::new("File", file_items()),
        TopMenu::new("Empty", Vec::new()),
        TopMenu::new("View", view_items()),
    ]
}

/// A bar of `menus` over a field that has the focus and a button called "go",
/// which tells the log.
fn bar_and_field(menus: Vec<TopMenu>) -> (Screen, Log) {
    let (log, mut push) = log::<String>();
    let bar = MenuBar::new(font(), menus, move |action| push(action.to_owned()));
    let pressed = Rc::clone(&log);
    let go = Button::new("go", font()).on_click(move || pressed.borrow_mut().push("go".into()));
    let field = TextField::new(font()).with_access_name("field");
    let mut screen = Screen::column(vec![
        Box::new(MenuBarStrip::new(Box::new(bar))),
        Box::new(field),
        Box::new(go),
    ]);
    key(&mut screen, Key::Tab);
    assert_eq!(screen.focused(), "field");
    (screen, log)
}

/// Ask for `action` on the node called `name`, then draw a frame.
fn ask(screen: &mut Screen, name: &str, action: AccessAction) -> bool {
    let id = screen.named(name).id;
    let done = screen.tree.perform(&mut screen.app, id, &action);
    screen.painted_frame();
    done
}

fn click(screen: &mut Screen, name: &str) -> bool {
    ask(screen, name, AccessAction::Click)
}

/// The nodes below the bar.
fn rows(screen: &Screen) -> Vec<String> {
    let all = screen.outline();
    let is_row = |line: &String| line.starts_with("Menu ") || line.starts_with("MenuItem");
    all.into_iter().filter(is_row).collect()
}

#[test]
fn a_closed_bar_is_its_titles_and_takes_no_focus() {
    let _desktop = desktop();
    let (screen, _) = bar_and_field(menus());
    assert_eq!(
        screen.outline(),
        [
            "MenuBar -",
            "MenuItem File",
            "MenuItem Empty",
            "MenuItem View",
            "TextInput field",
            "Button go"
        ],
        "each title once"
    );
    let bar = screen.role(AccessRole::MenuBar);
    assert!(!bar.focusable && bar.node.actions.is_empty());
    let file = screen.named("File");
    assert!(!file.focusable);
    assert_eq!(file.node.popup, Some(AccessPopup::Menu));
    assert_eq!(file.node.expanded, Some(false));
    assert_eq!(
        file.node.actions,
        [AccessActionKind::Click, AccessActionKind::Expand]
    );
}

#[test]
fn an_open_menu_is_below_its_title_with_its_rows() {
    let _desktop = desktop();
    let (mut screen, _) = bar_and_field(menus());
    assert!(click(&mut screen, "File"));
    assert_eq!(
        rows(&screen),
        [
            "MenuItem File",
            "Menu File",
            "MenuItem New",
            "MenuItem Save",
            "MenuItem Export",
            "MenuItem Print",
            "MenuItem Empty",
            "MenuItem View"
        ]
    );
    assert_eq!(screen.role(AccessRole::Menu).children.len(), 4);
    let save = screen.named("Save").node;
    assert_eq!(save.description.as_deref(), Some("To disk"));
    let shown = MenuItem::action("", "").shortcut("Alt+S");
    let shown = shown.shortcut_text_for_font(crate::platform::current_platform(), &font());
    assert_eq!(save.shortcut, shown);
    assert_eq!((save.selected, save.toggled), (None, None));
    let print = screen.named("Print");
    assert!(print.node.disabled && print.node.actions.is_empty());
    let export = screen.named("Export").node;
    assert_eq!(export.popup, Some(AccessPopup::Menu));
    assert_eq!(export.expanded, Some(false));
}

/// Where a row is reported is where a mouse clicks it.
#[test]
fn rows_are_where_they_are_drawn() {
    let _desktop = desktop();
    for orientation in [MenuOrientation::Horizontal, MenuOrientation::Vertical] {
        let (log, mut push) = log::<String>();
        let bar = MenuBar::new(font(), menus(), move |a| push(a.to_owned()))
            .with_orientation(orientation);
        let mut screen = Screen::of(Box::new(bar));
        screen.painted_frame();
        let title = screen.named("File").bounds;
        // At its start: a vertical bar as wide as the window has its menu over
        // the rest of the title, and the release would choose there.
        press(&mut screen, Point::new(title.x + 10.0, title.center().y));
        let row = screen.named("New").bounds;
        assert!(row.width > 0.0 && row.height > 0.0, "{orientation:?}");
        press(&mut screen, row.center());
        assert_eq!(*log.borrow(), ["new"], "{orientation:?}");
        assert!(screen.find("New").is_none());
    }
}

#[test]
fn stepping_with_the_keys_moves_the_focus_and_the_field_keeps_the_apps() {
    let _desktop = desktop();
    let (mut screen, log) = bar_and_field(menus());
    let field = screen.app.focused_path().map(<[usize]>::to_vec);
    let title = screen.named("File").bounds.center();
    press(&mut screen, title);
    assert_eq!(screen.focused(), "File");
    assert_eq!(
        screen.tree.full().expect("updated").focus,
        screen.role(AccessRole::Menu).id,
        "the menu itself, no row being highlighted"
    );
    for (pressed, focused) in [
        (Key::ArrowDown, "New"),
        (Key::ArrowDown, "Save"),
        (Key::ArrowDown, "Export"),
        (Key::ArrowRight, "Export"),
        (Key::ArrowDown, "PNG"),
        (Key::ArrowDown, "Deep"),
        (Key::ArrowLeft, "Export"),
        (Key::ArrowUp, "Save"),
        (Key::ArrowUp, "New"),
    ] {
        key(&mut screen, pressed.clone());
        assert_eq!(screen.focused(), focused, "after {pressed:?}");
    }
    assert_eq!(screen.app.focused_path().map(<[usize]>::to_vec), field);
    // Right steps to the next title that has a menu.
    key(&mut screen, Key::ArrowRight);
    assert_eq!(screen.focused(), "View");
    assert_eq!(screen.named("File").node.expanded, Some(false));
    key(&mut screen, Key::Escape);
    assert_eq!(screen.focused(), "field");
    assert_eq!(rows(&screen).len(), 3);
    assert!(log.borrow().is_empty());
}

#[test]
fn a_title_opens_and_closes_by_every_action() {
    let _desktop = desktop();
    let (mut screen, _) = bar_and_field(menus());
    for (open, close) in [
        (AccessAction::Click, AccessAction::Click),
        (AccessAction::Expand, AccessAction::Collapse),
    ] {
        assert!(ask(&mut screen, "File", open));
        assert_eq!(screen.named("Export").node.expanded, Some(false));
        assert_eq!(screen.focused(), "File");
        let titles = screen.all();
        let title = titles.iter().find(|n| n.node.expanded == Some(true));
        let title = title.expect("an open title");
        assert!(title.node.actions.contains(&AccessActionKind::Collapse));
        assert!(!title.node.actions.contains(&AccessActionKind::Expand));
        let id = title.id;
        assert!(screen.tree.perform(&mut screen.app, id, &close));
        screen.painted_frame();
        assert_eq!(screen.focused(), "field");
        assert!(screen.find("New").is_none());
    }
}

#[test]
fn an_empty_menu_declines() {
    let _desktop = desktop();
    let (mut screen, _) = bar_and_field(menus());
    assert!(!click(&mut screen, "Empty"));
    assert!(!ask(&mut screen, "Empty", AccessAction::Expand));
    assert_eq!(screen.named("Empty").node.expanded, Some(false));
    assert_eq!(screen.focused(), "field");
}

/// As a press on it does: that menu closes, and no title is left tinted.
#[test]
fn a_click_on_an_empty_title_closes_the_open_menu() {
    let _desktop = desktop();
    let (mut screen, _) = bar_and_field(menus());
    let pixels = |screen: &mut Screen| {
        let mut pixels = crate::Framebuffer::new(VIEW.width as u32, VIEW.height as u32);
        screen.app.layout(VIEW);
        screen.app.paint(&mut crate::GfxCtx::new(&mut pixels));
        // The bar's strip, above the field and its caret.
        let bar = screen.role(AccessRole::MenuBar).bounds;
        let below = (VIEW.height - bar.y - bar.height) as usize;
        let row = VIEW.width as usize * 4;
        let rows = below * row..(below + bar.height as usize) * row;
        pixels.pixels()[rows].to_vec()
    };
    let before = pixels(&mut screen);
    assert!(click(&mut screen, "File"));
    assert_ne!(pixels(&mut screen), before, "the open title is tinted");
    assert!(!ask(&mut screen, "Empty", AccessAction::Expand));
    assert!(screen.find("New").is_some(), "to expand it closes nothing");
    assert!(click(&mut screen, "Empty"));
    assert!(screen.find("New").is_none());
    assert_eq!(screen.focused(), "field");
    assert!(pixels(&mut screen) == before, "a title is still tinted");
    assert!(!click(&mut screen, "Empty"), "nothing left to close");
}

/// A client scrolling to a row or stepping onto it while the user drags from
/// the title leaves the release to choose.
#[test]
fn a_drag_from_the_title_still_chooses_after_a_client_looked_around() {
    let _desktop = desktop();
    for action in [AccessAction::ScrollIntoView, AccessAction::Focus] {
        let (mut screen, log) = bar_and_field(menus());
        let (left, mods) = (MouseButton::Left, Modifiers::default());
        let file = screen.named("File").bounds.center();
        screen.app.on_mouse_move(file.x, file.y);
        screen.app.on_mouse_down(file.x, file.y, left, mods);
        screen.painted_frame();
        assert!(ask(&mut screen, "New", action.clone()));
        let save = screen.named("Save").bounds.center();
        screen.app.on_mouse_move(save.x, save.y);
        screen.painted_frame();
        screen.app.on_mouse_up(save.x, save.y, left, mods);
        screen.painted_frame();
        assert_eq!(*log.borrow(), ["save"], "after {action:?}");
        assert!(screen.find("New").is_none());
    }
}

/// A row chosen by a client is the end of the press: its release chooses
/// nothing more.
#[test]
fn a_release_after_a_client_chose_a_row_chooses_nothing() {
    let _desktop = desktop();
    let (mut screen, log) = bar_and_field(menus());
    let (left, mods) = (MouseButton::Left, Modifiers::default());
    let view = screen.named("View").bounds.center();
    screen.app.on_mouse_move(view.x, view.y);
    screen.app.on_mouse_down(view.x, view.y, left, mods);
    screen.painted_frame();
    assert!(click(&mut screen, "Grid"));
    let large = screen.named("Large").bounds.center();
    screen.app.on_mouse_move(large.x, large.y);
    screen.app.on_mouse_up(large.x, large.y, left, mods);
    screen.painted_frame();
    assert_eq!(*log.borrow(), ["grid"]);
}

#[test]
fn a_submenu_opens_is_stepped_into_and_closes() {
    let _desktop = desktop();
    let (mut screen, log) = bar_and_field(menus());
    assert!(click(&mut screen, "File"));
    assert!(ask(&mut screen, "Export", AccessAction::Expand));
    // The focus is on the submenu, which is called by its row.
    let export = screen
        .all()
        .into_iter()
        .find(|n| n.node.role == AccessRole::MenuItem && n.node.name.as_deref() == Some("Export"));
    let export = export.expect("the row");
    assert_eq!(export.node.expanded, Some(true));
    let focus = screen.tree.full().expect("updated").focus;
    assert_eq!(export.children, [focus]);
    assert!(ask(&mut screen, "Deep", AccessAction::Click));
    assert!(screen.find("Leaf").is_some());
    // Back to the first level closes both.
    let act = |screen: &mut Screen, action| {
        let done = screen.tree.perform(&mut screen.app, export.id, &action);
        screen.painted_frame();
        done
    };
    assert!(!act(&mut screen, AccessAction::Expand), "it is open");
    assert!(act(&mut screen, AccessAction::Collapse));
    assert!(screen.find("PNG").is_none() && screen.find("Leaf").is_none());
    assert_eq!(screen.focused(), "Export");
    assert!(act(&mut screen, AccessAction::Click));
    assert!(click(&mut screen, "PNG"));
    assert_eq!(*log.borrow(), ["png"]);
    assert_eq!(screen.focused(), "field");
}

#[test]
fn focus_moves_the_highlight() {
    let _desktop = desktop();
    let (mut screen, log) = bar_and_field(menus());
    let field = screen.app.focused_path().map(<[usize]>::to_vec);
    click(&mut screen, "File");
    assert!(ask(&mut screen, "Save", AccessAction::Focus));
    assert_eq!(screen.focused(), "Save");
    assert!(!ask(&mut screen, "Print", AccessAction::Focus), "disabled");
    assert_eq!(screen.app.focused_path().map(<[usize]>::to_vec), field);
    key(&mut screen, Key::Enter);
    assert_eq!(*log.borrow(), ["save"]);
}

#[test]
fn checks_and_radios_toggle_and_the_menu_stays() {
    let _desktop = desktop();
    let (mut screen, log) = bar_and_field(menus());
    click(&mut screen, "View");
    let state = |screen: &Screen, name: &str| {
        let node = screen.named(name).node;
        (node.role, node.toggled == Some(AccessToggled::On))
    };
    let (check, radio) = (AccessRole::MenuItemCheckBox, AccessRole::MenuItemRadio);
    assert_eq!(state(&screen, "Grid"), (check, true));
    let grid = screen.named("Grid").id;
    assert!(click(&mut screen, "Grid"));
    assert_eq!(state(&screen, "Grid"), (check, false));
    assert_eq!(screen.named("Grid").id, grid, "the same row");
    assert_eq!(screen.focused(), "Grid");
    assert_eq!(state(&screen, "Small"), (radio, true));
    assert!(!click(&mut screen, "Small"), "it is chosen already");
    assert!(click(&mut screen, "Large"));
    assert_eq!(state(&screen, "Small"), (radio, false));
    assert_eq!(state(&screen, "Large"), (radio, true));
    assert_eq!(*log.borrow(), ["grid", "large"]);
    // The marks last until the menu is opened again.
    key(&mut screen, Key::Escape);
    click(&mut screen, "View");
    assert_eq!(state(&screen, "Large"), (radio, true));
}

#[test]
fn a_provider_makes_the_rows_as_the_menu_opens() {
    let _desktop = desktop();
    let made = Rc::new(Cell::new(0));
    let count = Rc::clone(&made);
    let menu = TopMenu::new("Recent", Vec::new()).with_items_provider(move || {
        count.set(count.get() + 1);
        let label = format!("File {}", count.get());
        vec![MenuItem::action(label, "open").into()]
    });
    let (mut screen, log) = bar_and_field(vec![menu]);
    screen.painted_frame();
    assert_eq!(made.get(), 0, "reading the bar asks for no rows");
    assert!(click(&mut screen, "Recent"));
    assert_eq!(made.get(), 1);
    assert!(click(&mut screen, "File 1"));
    assert_eq!(*log.borrow(), ["open"]);
}

/// Rows set from outside while the menu is open are not in the popup yet when
/// the user's action for an old one comes.
#[test]
fn a_row_replaced_from_outside_is_refused() {
    let _desktop = desktop();
    let update = MenuItemsUpdate::new();
    let row = |action: &str| vec![MenuItem::action("Delete", action).into()];
    let menu = TopMenu::new("Edit", row("delete a")).with_items_update(update.clone());
    let (mut screen, log) = bar_and_field(vec![menu]);
    click(&mut screen, "Edit");
    let old = screen.named("Delete").id;
    update.set(row("delete b"));
    let delete = |screen: &mut Screen, id| {
        let done = screen
            .tree
            .perform(&mut screen.app, id, &AccessAction::Click);
        screen.painted_frame();
        done
    };
    assert!(!delete(&mut screen, old), "it deletes something else now");
    assert!(log.borrow().is_empty());
    let new = screen.named("Delete").id;
    assert_ne!(new, old);
    assert!(!delete(&mut screen, old));
    assert!(delete(&mut screen, new));
    assert_eq!(*log.borrow(), ["delete b"]);
}

#[test]
fn the_mouse_works_right_after() {
    let _desktop = desktop();
    let (mut screen, log) = bar_and_field(menus());
    let go = screen.named("go").bounds.center();
    click(&mut screen, "File");
    click(&mut screen, "New");
    // One click opens the menu, and one chooses in it.
    let title = screen.named("File").bounds.center();
    press(&mut screen, title);
    let save = screen.named("Save").bounds.center();
    press(&mut screen, save);
    assert_eq!(*log.borrow(), ["new", "save"]);
    // Opened by the client, chosen with the mouse, and the other way round.
    click(&mut screen, "View");
    let grid = screen.named("Grid").bounds.center();
    press(&mut screen, grid);
    assert_eq!(log.borrow().len(), 3);
    assert!(click(&mut screen, "Large"));
    // A press outside only closes the menu, and the next one is the button's.
    press(&mut screen, go);
    assert!(screen.find("Grid").is_none());
    assert_eq!(log.borrow().len(), 4);
    press(&mut screen, go);
    assert_eq!(log.borrow().last().map(String::as_str), Some("go"));
    // So is the first one after a client's choice closed the menu.
    click(&mut screen, "File");
    click(&mut screen, "New");
    press(&mut screen, go);
    let told = log.borrow();
    assert_eq!(told[told.len() - 2..], ["new", "go"]);
}
