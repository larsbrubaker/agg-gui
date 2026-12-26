//! Menus that a widget hosts, for a screen reader: the context menu of a text
//! field, a menu opened at a point of its host, long and changing menus, and
//! rows that host widgets. The menu bar is `menu_bar.rs`.

use super::*;
use crate::widget::current_viewport;
use crate::widgets::menu::{MenuResponse, MenuStyle, PopupMenu, ShortcutFormat};
use crate::widgets::rich_text::{single_font_resolver, Block, InlineStyle, TextRun};
use crate::{DrawCtx, Event, EventResult, Key, MenuEntry, MenuItem, Modifiers, MouseButton, Point};

/// The actions an app was told.
pub(super) type Log = Rc<RefCell<Vec<String>>>;

/// Menus sized for the mouse while the guard lives, whatever another test set.
pub(super) fn desktop() -> impl Drop {
    let guard = crate::input_profile::profile_test_lock();
    crate::input_profile::set_input_profile(crate::input_profile::InputProfile::Desktop);
    crate::touch_state::clear_last_touch_event_for_testing();
    crate::ux_scale::set_ux_scale(1.0);
    guard
}

pub(super) fn key(screen: &mut Screen, key: Key) {
    screen.app.on_key_down(key, Modifiers::default());
    screen.painted_frame();
}

pub(super) fn click_with(screen: &mut Screen, at: Point, button: MouseButton) {
    let mods = Modifiers::default();
    screen.app.on_mouse_move(at.x, at.y);
    screen.app.on_mouse_down(at.x, at.y, button, mods);
    screen.painted_frame();
    screen.app.on_mouse_up(at.x, at.y, button, mods);
    screen.painted_frame();
}

/// A whole left click at `at` on the window.
pub(super) fn press(screen: &mut Screen, at: Point) {
    click_with(screen, at, MouseButton::Left);
}

/// A widget with a menu, as an app writes one after `popup_local.rs`.
struct Host {
    menu: PopupMenu,
    told: Log,
    /// The open menu takes every event, as an app's should.
    modal: bool,
}

type Shared = Rc<RefCell<Host>>;

/// The host in the tree; the test keeps the other end.
struct HostWidget(Shared, Rect, Vec<Box<dyn Widget>>);

impl Host {
    fn run(&mut self, response: MenuResponse) {
        if let MenuResponse::Action(action) = response {
            self.told.borrow_mut().push(action);
        }
    }
}

impl Widget for HostWidget {
    fn bounds(&self) -> Rect {
        self.1
    }
    fn set_bounds(&mut self, b: Rect) {
        self.1 = b;
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.2
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.2
    }
    fn layout(&mut self, available: Size) -> Size {
        let size = Size::new(available.width, 40.0);
        for child in &mut self.2 {
            child.layout(size);
            child.set_bounds(Rect::new(0.0, 0.0, size.width, size.height));
        }
        size
    }
    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        self.0.borrow_mut().menu.sync_root_origin(ctx);
    }
    fn paint_global_overlay(&mut self, ctx: &mut dyn DrawCtx) {
        let menu = &mut self.0.borrow_mut().menu;
        menu.paint_local(ctx, font(), 14.0, current_viewport());
    }
    fn has_active_modal(&self) -> bool {
        let host = self.0.borrow();
        host.modal && host.menu.is_open()
    }
    fn hit_test_global_overlay(&self, _pos: Point) -> bool {
        self.has_active_modal()
    }
    fn on_event(&mut self, event: &Event) -> EventResult {
        let mut host = self.0.borrow_mut();
        let (result, response) = host.menu.handle_local_event(event, current_viewport());
        host.run(response);
        result
    }
    fn access_node(&self) -> Option<AccessNode> {
        let menu = &self.0.borrow().menu;
        Some(menu.host_access_node(AccessRole::Group, current_viewport()))
    }
    fn perform_access_action(&mut self, action: &AccessAction, part: Option<u64>) -> bool {
        let mut host = self.0.borrow_mut();
        let response = host
            .menu
            .perform_access_action(action, part, current_viewport());
        let done = response.is_some();
        host.run(response.unwrap_or(MenuResponse::None));
        done
    }
}

/// `menu` hosted between two buttons, not open yet.
fn hosting(menu: PopupMenu) -> (Screen, Shared, Log) {
    hosting_around(menu, Vec::new())
}

/// [`hosting`], the host having `children`.
fn hosting_around(menu: PopupMenu, children: Vec<Box<dyn Widget>>) -> (Screen, Shared, Log) {
    let told = Log::default();
    let host = Rc::new(RefCell::new(Host {
        menu,
        told: Rc::clone(&told),
        modal: true,
    }));
    let widget = HostWidget(Rc::clone(&host), Rect::default(), children);
    let mut screen = Screen::column(vec![
        Box::new(Button::new("above", font())),
        Box::new(widget),
        Box::new(Button::new("below", font())),
    ]);
    screen.painted_frame();
    (screen, host, told)
}

/// [`hosting`], with the menu opened 30 px into its host.
fn open(menu: PopupMenu) -> (Screen, Shared, Log) {
    let (mut screen, host, told) = hosting(menu);
    host.borrow_mut().menu.open_at_local(Point::new(30.0, 10.0));
    screen.painted_frame();
    (screen, host, told)
}

fn actions(labels: &[&str]) -> Vec<MenuEntry> {
    let row = |label: &&str| MenuItem::action(*label, *label).into();
    labels.iter().map(row).collect()
}

fn ask(screen: &mut Screen, name: &str, action: AccessAction) -> bool {
    let id = screen.named(name).id;
    let done = screen.tree.perform(&mut screen.app, id, &action);
    screen.painted_frame();
    done
}

#[test]
fn a_hosts_menu_is_reported_only_while_it_is_open() {
    let _desktop = desktop();
    let (mut screen, host, told) = hosting(PopupMenu::new(actions(&["Cut", "Copy"])));
    let closed = ["Button above", "Group -", "Button below"];
    assert_eq!(screen.outline(), closed);
    host.borrow_mut().menu.open_at_local(Point::new(30.0, 10.0));
    screen.painted_frame();
    assert_eq!(
        screen.outline(),
        [
            "Button above",
            "Group -",
            "Menu -",
            "MenuItem Cut",
            "MenuItem Copy",
            "Button below"
        ]
    );
    let menu = screen.role(AccessRole::Menu);
    assert_eq!(screen.tree.full().expect("updated").focus, menu.id);
    assert!(ask(&mut screen, "Copy", AccessAction::Click));
    assert_eq!(*told.borrow(), ["Copy"]);
    assert_eq!(screen.outline(), closed);
}

/// A client keeps its place in a host's child by its id, which goes by the
/// nodes above it.
#[test]
fn what_is_inside_a_host_stays_the_same_as_its_menu_opens_and_closes() {
    let _desktop = desktop();
    let field = TextField::new(font()).with_access_name("field");
    let menu = PopupMenu::new(actions(&["Cut", "Copy"]));
    let (mut screen, host, _) = hosting_around(menu, vec![Box::new(field)]);
    // One that is not modal leaves the focus and the rest of the window.
    host.borrow_mut().modal = false;
    key(&mut screen, Key::Tab);
    key(&mut screen, Key::Tab);
    assert_eq!(screen.focused(), "field");
    let id = screen.named("field").id;
    let focus = |screen: &Screen| screen.tree.full().expect("updated").focus;
    for _ in 0..2 {
        let at = Point::new(30.0, 10.0);
        host.borrow_mut().menu.open_at_local(at);
        screen.painted_frame();
        assert!(screen.find("Copy").is_some());
        assert_eq!((screen.named("field").id, focus(&screen)), (id, id));
        host.borrow_mut().menu.close();
        screen.painted_frame();
        assert!(screen.find("Copy").is_none());
        assert_eq!((screen.named("field").id, focus(&screen)), (id, id));
    }
}

/// The first frame after the menu opened already places it.
#[test]
fn the_first_frame_places_the_rows_where_the_mouse_finds_them() {
    let _desktop = desktop();
    let (mut screen, _, told) = open(PopupMenu::new(actions(&["Cut", "Copy"])));
    let host = screen.role(AccessRole::Group).bounds;
    let menu = screen.role(AccessRole::Menu).bounds;
    assert_eq!(menu.x, host.x + 30.0);
    let copy = screen.named("Copy").bounds;
    assert!(copy.y >= menu.y && copy.y + copy.height <= menu.y + menu.height);
    press(&mut screen, copy.center());
    assert_eq!(*told.borrow(), ["Copy"]);
}

#[test]
fn a_row_replaced_at_its_place_is_refused() {
    let _desktop = desktop();
    let row = |action: &str| vec![MenuItem::action("Delete", action).into()];
    let (mut screen, host, told) = open(PopupMenu::new(row("delete a")));
    let old = screen.named("Delete").id;
    host.borrow_mut().menu.replace_items(row("delete b"));
    let click = AccessAction::Click;
    assert!(!screen.tree.perform(&mut screen.app, old, &click));
    assert!(told.borrow().is_empty());
    screen.painted_frame();
    assert_ne!(screen.named("Delete").id, old);
    assert!(ask(&mut screen, "Delete", AccessAction::Click));
    assert_eq!(*told.borrow(), ["delete b"]);
}

/// A menu too tall for the window reports every row, the ones out of view
/// where they would be, and scrolls to one it is asked for.
#[test]
fn a_long_menu_scrolls_to_the_row_asked_for() {
    let _desktop = desktop();
    let names: Vec<String> = (0..60).map(|i| format!("Row {i}")).collect();
    let labels: Vec<&str> = names.iter().map(String::as_str).collect();
    let (mut screen, _, told) = open(PopupMenu::new(actions(&labels)));
    let panel = screen.role(AccessRole::Menu);
    assert_eq!(panel.children.len(), 60);
    let in_view = |screen: &Screen, name: &str| {
        let row = screen.named(name).bounds;
        let panel = screen.role(AccessRole::Menu).bounds;
        row.y >= panel.y - 0.5 && row.y + row.height <= panel.y + panel.height + 0.5
    };
    assert!(!in_view(&screen, "Row 59"));
    assert!(ask(&mut screen, "Row 59", AccessAction::ScrollIntoView));
    assert!(in_view(&screen, "Row 59"));
    assert_eq!(screen.focused(), "-", "still on the menu");
    assert!(ask(&mut screen, "Row 0", AccessAction::Focus));
    assert!(in_view(&screen, "Row 0"));
    assert_eq!(screen.focused(), "Row 0");
    // A row out of view can be clicked all the same.
    assert!(ask(&mut screen, "Row 40", AccessAction::Click));
    assert_eq!(*told.borrow(), ["Row 40"]);
}

#[test]
fn the_shortcut_is_as_the_style_draws_it() {
    let _desktop = desktop();
    let items = || vec![MenuItem::action("Save", "save").shortcut("Ctrl+S").into()];
    for format in [ShortcutFormat::Plain, ShortcutFormat::Platform] {
        let style = MenuStyle {
            shortcut_format: format,
            ..MenuStyle::default()
        };
        let (screen, ..) = open(PopupMenu::new(items()).with_style(style));
        let MenuEntry::Item(item) = items().remove(0) else {
            unreachable!()
        };
        let platform = crate::platform::current_platform();
        let drawn = item.shortcut_text_formatted(platform, &font(), format);
        assert_eq!(screen.named("Save").node.shortcut, drawn);
    }
}

#[test]
fn a_row_that_does_nothing_offers_no_click() {
    let _desktop = desktop();
    let mut heading = MenuItem::action("Heading", "");
    heading.action = None;
    let heading = heading.description("What follows").tooltip("unused");
    let (screen, ..) = open(PopupMenu::new(vec![heading.into()]));
    let node = screen.named("Heading").node;
    assert!(!node.actions.contains(&AccessActionKind::Click));
    assert_eq!(node.description.as_deref(), Some("What follows"));
}

/// A slider, a switch the keys can reach, and a plain picture.
#[test]
fn rows_with_widgets_are_those_widgets() {
    let _desktop = desktop();
    let mut menu = PopupMenu::new(vec![
        MenuItem::widget_row(0, 30.0).into(),
        MenuItem::widget_row(1, 30.0).keyboard_focusable().into(),
        MenuItem::widget_row(2, 30.0).into(),
        MenuItem::action("Done", "done").into(),
    ]);
    let (seen, on_change) = log::<f64>();
    let slider = Slider::new(5.0, 0.0, 10.0, font())
        .with_step(1.0)
        .on_change(on_change)
        .with_access_name("Volume");
    let (flips, on_flip) = log::<bool>();
    let switch = ToggleSwitch::new(false)
        .on_change(on_flip)
        .with_access_name("Mute");
    menu.set_row_widget(0, Box::new(slider));
    menu.set_row_widget(1, Box::new(switch));
    menu.set_row_widget(2, Box::new(Spacer::new()));
    let (mut screen, host, _) = open(menu);
    let rows = [
        "Button above",
        "Group -",
        "Menu -",
        "Slider Volume",
        "Switch Mute",
        "MenuItem Done",
        "Button below",
    ];
    assert_eq!(screen.outline(), rows);
    assert!(
        !screen.named("Volume").focusable,
        "the keys do not reach it"
    );
    assert!(ask(&mut screen, "Volume", AccessAction::Increment));
    assert_eq!(*seen.borrow(), [6.0]);
    assert_eq!(
        screen.named("Volume").node.range.map(|r| r.value),
        Some(6.0)
    );
    assert!(ask(&mut screen, "Mute", AccessAction::Click));
    assert_eq!(*flips.borrow(), [true]);
    assert_eq!(screen.named("Mute").node.toggled, Some(AccessToggled::On));
    assert!(ask(&mut screen, "Mute", AccessAction::Focus));
    assert_eq!(screen.focused(), "Mute");
    key(&mut screen, Key::ArrowDown);
    assert_eq!(screen.focused(), "Done");
    // Another widget put in the row is another part.
    let old = screen.named("Mute").id;
    let other = ToggleSwitch::new(false).with_access_name("Mute");
    host.borrow_mut().menu.set_row_widget(1, Box::new(other));
    let click = AccessAction::Click;
    assert!(!screen.tree.perform(&mut screen.app, old, &click));
}

/// A number box says nothing itself: its field does, under its name.
#[test]
fn a_row_with_a_wrapped_field_is_that_field() {
    let _desktop = desktop();
    let mut menu = PopupMenu::new(vec![
        MenuItem::widget_row(0, 30.0).keyboard_focusable().into(),
        MenuItem::action("Done", "done").into(),
    ]);
    let (told, mut tell) = log::<f64>();
    let options = NumberEditOptions {
        starting_value: 5.0,
        ..NumberEditOptions::default()
    };
    let edit = NumberEdit::new(font(), options)
        .expect("valid options")
        .on_edit_complete(move |c| tell(c.value))
        .with_access_name("Width");
    menu.set_row_widget(0, Box::new(Named::new("width", Box::new(edit))));
    let (mut screen, ..) = open(menu);
    let node = screen.named("Width");
    assert_eq!(node.node.role, AccessRole::SpinButton);
    assert_eq!(screen.text(node.id), "5");
    assert!(ask(&mut screen, "Width", AccessAction::Increment));
    assert_eq!(screen.text(node.id), "6");
    assert_eq!(*told.borrow(), [6.0]);
}

/// The first run of the text of the row `name` is inside that row.
#[track_caller]
fn assert_text_in_row(screen: &Screen, name: &str) {
    let row = screen.named(name);
    let first = row.text.expect("a text").runs[0];
    let run = screen.tree.text_run(row.id, first).expect("told").bounds;
    let row = row.bounds;
    assert!(run.x >= row.x && run.right() <= row.right(), "{run:?}");
    // Centred, as painted.
    let middle = |r: Rect| r.y + r.height / 2.0;
    assert!((middle(run) - middle(row)).abs() < 4.0, "{run:?} {row:?}");
}

#[test]
fn the_text_of_a_hosted_field_is_where_its_row_is() {
    let _desktop = desktop();
    let number = || {
        let edit = NumberEdit::new(font(), NumberEditOptions::default());
        edit.expect("valid options").with_access_name("Width")
    };
    let field = || {
        let field = TextField::new(font()).with_text("ap");
        field.with_access_name("Search")
    };
    // Below a search entry, and in a submenu.
    let mut items: Vec<MenuEntry> = vec![MenuItem::widget_row(0, 40.0).takes_text().into()];
    items.extend(actions(&["Apple"]));
    let sub = vec![
        MenuItem::action("First", "first").into(),
        MenuItem::widget_row(1, 40.0).keyboard_focusable().into(),
    ];
    items.push(MenuItem::submenu("More", sub).into());
    let mut menu = PopupMenu::new(items);
    menu.set_row_widget(0, Box::new(field()));
    menu.set_row_widget(1, Box::new(number()));
    let (mut screen, ..) = open(menu);
    assert_text_in_row(&screen, "Search");
    assert!(ask(&mut screen, "More", AccessAction::Expand));
    assert_text_in_row(&screen, "Width");

    // In a menu that scrolls.
    let mut items = actions(&["Row"; 60]);
    items.push(MenuItem::widget_row(0, 40.0).keyboard_focusable().into());
    let mut menu = PopupMenu::new(items);
    menu.set_row_widget(0, Box::new(number()));
    let (mut screen, ..) = open(menu);
    let before = screen.named("Width").bounds.y;
    assert!(ask(&mut screen, "Width", AccessAction::ScrollIntoView));
    assert_ne!(screen.named("Width").bounds.y, before);
    assert_text_in_row(&screen, "Width");
}

/// A menu's row is not sent the digits typed, so there is no edit to open.
#[test]
fn a_drag_value_in_a_row_is_stepped_and_set() {
    let _desktop = desktop();
    let mut menu = PopupMenu::new(vec![MenuItem::widget_row(0, 30.0)
        .keyboard_focusable()
        .into()]);
    let value = DragValue::new(3.0, 0.0, 9.0, font()).with_decimals(0);
    menu.set_row_widget(0, Box::new(value.with_access_name("Angle")));
    let (mut screen, ..) = open(menu);
    assert!(!ask(&mut screen, "Angle", AccessAction::Click));
    assert!(ask(&mut screen, "Angle", AccessAction::Increment));
    assert!(ask(&mut screen, "Angle", AccessAction::SetValue(7.0)));
    let node = screen.named("Angle").node;
    assert_eq!(node.value.as_deref(), Some("7"));
}

/// The field at the top of a searching menu has the focus until a row takes
/// it, and is read and set as a field anywhere is.
#[test]
fn the_text_entry_is_the_active_part_while_the_highlight_is_on_it() {
    let _desktop = desktop();
    let mut items: Vec<MenuEntry> = vec![MenuItem::widget_row(0, 30.0).takes_text().into()];
    items.extend(actions(&["Apple", "Pear"]));
    let mut menu = PopupMenu::new(items);
    let field = TextField::new(font())
        .with_text("ap")
        .with_access_name("Search");
    menu.set_row_widget(0, Box::new(field));
    let (mut screen, _, told) = open(menu);
    let search = screen.named("Search");
    assert_eq!(search.node.role, AccessRole::TextInput);
    assert_eq!(screen.tree.text(search.id).as_deref(), Some("ap"));
    let text = AccessAction::SetText("pear".into());
    assert!(ask(&mut screen, "Search", text));
    assert_eq!(screen.tree.text(search.id).as_deref(), Some("pear"));
    assert_eq!(screen.focused(), "Search");
    key(&mut screen, Key::ArrowDown);
    assert_eq!(screen.focused(), "Apple");
    assert!(ask(&mut screen, "Search", AccessAction::Focus));
    assert_eq!(screen.focused(), "Search");
    assert!(ask(&mut screen, "Pear", AccessAction::Click));
    assert_eq!(*told.borrow(), ["Pear"]);
}

/// The pointer leaving the rows takes the highlight, not the typing.
#[test]
fn the_text_entry_stays_the_active_part_when_nothing_is_highlighted() {
    let _desktop = desktop();
    let mut items: Vec<MenuEntry> = vec![MenuItem::widget_row(0, 30.0).takes_text().into()];
    items.extend(actions(&["Apple"]));
    items.push(MenuItem::submenu("More", actions(&["Pear"])).into());
    let mut menu = PopupMenu::new(items);
    let field = TextField::new(font()).with_access_name("Search");
    menu.set_row_widget(0, Box::new(field));
    let (mut screen, host, _) = open(menu);
    let apple = screen.named("Apple").bounds.center();
    screen.app.on_mouse_move(apple.x, apple.y);
    screen.painted_frame();
    assert_eq!(screen.focused(), "Apple");
    screen.app.on_mouse_move(395.0, 595.0);
    screen.painted_frame();
    assert_eq!(host.borrow().menu.state.hover_path, None);
    assert!(host.borrow().menu.text_entry_focused());
    assert_eq!(screen.focused(), "Search");
    // The keys act on a submenu that has opened.
    assert!(ask(&mut screen, "More", AccessAction::Expand));
    let focus = screen.tree.full().expect("updated").focus;
    let node = screen.tree.node(focus).expect("reported").node.clone();
    assert_eq!(
        (node.role, node.name.as_deref()),
        (AccessRole::Menu, Some("More"))
    );
}

#[test]
fn the_menu_is_the_active_part_while_its_text_entry_is_hidden() {
    let _desktop = desktop();
    let mut items: Vec<MenuEntry> = vec![MenuItem::widget_row(0, 30.0).takes_text().into()];
    items.extend(actions(&["Apple"]));
    let mut menu = PopupMenu::new(items);
    let shown = Rc::new(Cell::new(true));
    let field = TextField::new(font()).with_access_name("Search");
    let field = Conditional::new(Rc::clone(&shown), Box::new(field)).with_access_name("Search");
    menu.set_row_widget(0, Box::new(field));
    let (mut screen, host, _) = open(menu);
    screen.app.on_mouse_move(395.0, 595.0);
    screen.painted_frame();
    assert!(host.borrow().menu.text_entry_focused());
    assert_eq!(screen.focused(), "Search");
    shown.set(false);
    screen.painted_frame();
    assert!(screen.find("Search").is_none());
    let menu = screen.role(AccessRole::Menu).id;
    assert_eq!(screen.tree.full().expect("updated").focus, menu);
}

/// A field with `text` in it, focused, with its menu open.
fn field_menu(field: TextField) -> Screen {
    let mut screen = Screen::one(field.with_access_name("field"));
    key(&mut screen, Key::Tab);
    let at = screen.named("field").bounds.center();
    click_with(&mut screen, at, MouseButton::Right);
    screen
}

#[test]
fn a_text_fields_menu_is_a_part_of_it() {
    let _desktop = desktop();
    let mut screen = field_menu(TextField::new(font()).with_text("some text"));
    assert_eq!(
        screen.outline(),
        [
            "TextInput field",
            "Menu -",
            "MenuItem Cut",
            "MenuItem Copy",
            "MenuItem Paste",
            "MenuItem Select All"
        ]
    );
    let field = screen.named("field").id;
    assert_eq!(screen.tree.text(field).as_deref(), Some("some text"));
    // As the keys and the mouse, a client reaches only the menu.
    for action in [
        AccessAction::SetText("other".into()),
        AccessAction::SetTextSelection {
            anchor: 0,
            caret: 4,
        },
    ] {
        assert!(!ask(&mut screen, "field", action));
    }
    assert_eq!(screen.tree.text(field).as_deref(), Some("some text"));
    assert!(screen.named("Copy").node.disabled, "nothing is selected");
    assert!(!ask(&mut screen, "Copy", AccessAction::Click));
    assert!(ask(&mut screen, "Select All", AccessAction::Click));
    assert_eq!(screen.outline(), ["TextInput field"]);
    assert_eq!(screen.named("field").id, field);
    assert_eq!(screen.focused(), "field");
    // It did select: the menu offers to copy now.
    let at = screen.named("field").bounds.center();
    click_with(&mut screen, at, MouseButton::Right);
    assert!(!screen.named("Copy").node.disabled);
    assert!(ask(&mut screen, "Paste", AccessAction::Focus));
    assert_eq!(screen.focused(), "Paste");
    key(&mut screen, Key::Escape);
    assert_eq!(screen.focused(), "field");
}

#[test]
fn every_text_widget_has_its_menu_read() {
    let _desktop = desktop();
    let plain = InlineStyle::default();
    let doc = RichDoc::from_blocks(vec![Block::from_run(TextRun::new("secret", plain))]);
    let unknown = AccessRole::Unknown;
    let widgets: [(Box<dyn Widget>, AccessRole); 3] = [
        (
            Box::new(TextArea::new(font()).with_text("secret")),
            AccessRole::MultilineTextInput,
        ),
        (Box::new(MarkdownView::new("secret", font())), unknown),
        (
            Box::new(RichTextEdit::new(doc, single_font_resolver(font()))),
            unknown,
        ),
    ];
    for (widget, role) in widgets {
        let name = widget.type_name();
        let alone = [format!("{role:?} -")];
        let mut screen = Screen::column(vec![widget]);
        screen.painted_frame();
        assert_eq!(screen.outline(), alone, "{name}");
        let at = screen.role(role).bounds;
        let at = Point::new(at.x + 12.0, at.y + 12.0);
        click_with(&mut screen, at, MouseButton::Right);
        if role == unknown {
            assert!(!format!("{:?}", screen.all()).contains("secret"), "{name}");
        }
        assert!(
            ask(&mut screen, "Select All", AccessAction::Click),
            "{name}"
        );
        assert_eq!(screen.outline(), alone, "{name}");
        // Nothing is left of the click that never was: this one opens the menu.
        click_with(&mut screen, at, MouseButton::Right);
        assert!(screen.find("Copy").is_some(), "{name}");
        press(&mut screen, Point::new(390.0, 590.0));
        assert_eq!(screen.outline(), alone, "{name}");
    }
}

#[test]
fn the_menu_of_an_image_in_markdown_is_read() {
    let _desktop = desktop();
    let (opened, mut open) = log::<String>();
    let view = MarkdownView::new("![hero](hero.png)", font())
        .with_image_provider(|_| Some((vec![255; 96 * 48 * 4], 96, 48)))
        .on_image_open(move |url| open(url.to_owned()));
    let mut screen = Screen::one(view);
    screen.painted_frame();
    assert_eq!(screen.outline(), ["Unknown -"]);
    let view = screen.role(AccessRole::Unknown);
    let at = Point::new(view.bounds.x + 20.0, view.bounds.y + 20.0);
    click_with(&mut screen, at, MouseButton::Right);
    assert_eq!(
        screen.outline(),
        [
            "Unknown -",
            "Menu -",
            "MenuItem Copy Image",
            "MenuItem Copy Image URL",
            "MenuItem Open Image"
        ]
    );
    assert_eq!(screen.role(AccessRole::Unknown).id, view.id);
    assert!(ask(&mut screen, "Open Image", AccessAction::Click));
    assert_eq!(*opened.borrow(), ["hero.png"]);
    assert_eq!(screen.outline(), ["Unknown -"]);
}

#[test]
fn the_menu_of_a_document_tab_is_read() {
    let _desktop = desktop();
    let (told, tell) = log::<DocumentTabsEvent>();
    let tabs = || vec![DocumentTab::new(7, "one"), DocumentTab::new(8, "two")];
    let strip = DocumentTabs::new(font(), tabs, tell)
        .with_context_menu(|_, _| actions(&["Close", "Close others"]));
    let mut screen = Screen::one(strip);
    screen.painted_frame();
    let strip = screen.role(AccessRole::TabList).id;
    click_with(&mut screen, Point::new(20.0, 15.0), MouseButton::Right);
    assert_eq!(
        screen.outline(),
        [
            "TabList -",
            "Menu -",
            "MenuItem Close",
            "MenuItem Close others"
        ],
        "only the menu can be used"
    );
    assert!(ask(&mut screen, "Close others", AccessAction::Click));
    let event = told.borrow().last().cloned().expect("told");
    let DocumentTabsEvent::MenuAction { index, id, action } = event else {
        panic!("{event:?}");
    };
    assert_eq!((index, id, action.as_str()), (0, 7, "Close others"));
    assert!(screen.find("one").is_some() && screen.find("two").is_some());
    assert_eq!(screen.role(AccessRole::TabList).id, strip);
}
