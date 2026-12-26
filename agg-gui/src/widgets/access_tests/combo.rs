//! The combo box for a screen reader: what the closed box says, the options of
//! the open list and where they are, and choosing one as a press does.

use super::*;
use crate::framebuffer::Framebuffer;
use crate::gfx_ctx::GfxCtx;
use crate::{Event, Key, Modifiers, MouseButton};

type Picked = Rc<RefCell<Vec<usize>>>;

/// `combo` named "Size", its picks logged.
fn screen_of(combo: ComboBox) -> (Screen, Picked) {
    let (picked, pick) = log();
    let combo = combo.on_change(pick).with_access_name("Size");
    (Screen::one(combo), picked)
}

fn sizes() -> ComboBox {
    ComboBox::new(vec!["Small", "Medium", "Large"], 1, font())
}

/// `n` options, "Row 0" and on.
fn rows(n: usize) -> ComboBox {
    let options: Vec<String> = (0..n).map(|i| format!("Row {i}")).collect();
    ComboBox::new(options, 0, font())
}

/// Lay out, paint and tell the tree: painting places the open list.
fn painted(screen: &mut Screen) {
    screen.app.layout(VIEW);
    let mut fb = Framebuffer::new(VIEW.width as u32, VIEW.height as u32);
    screen.app.paint(&mut GfxCtx::new(&mut fb));
    screen.tree.update(&screen.app, "Test");
}

fn combo_box(screen: &mut Screen) -> &mut ComboBox {
    let child = &mut screen.app.root_mut().children_mut()[0];
    let any = child.as_any_mut().expect("a widget");
    any.downcast_mut().expect("the combo")
}

/// The name of the focused node; "-" when it has none.
fn focused(screen: &Screen) -> String {
    let update = screen.tree.full().expect("updated");
    let node = screen.tree.node(update.focus).expect("told");
    node.node.name.clone().unwrap_or("-".into())
}

fn key(screen: &mut Screen, key: Key) {
    screen.app.on_key_down(key.clone(), Modifiers::default());
    screen.app.on_key_up(key, Modifiers::default());
    screen.frame();
}

fn click_at(screen: &mut Screen, at: crate::Point) {
    let none = Modifiers::default();
    screen
        .app
        .on_mouse_down(at.x, at.y, MouseButton::Left, none);
    screen.app.on_mouse_up(at.x, at.y, MouseButton::Left, none);
    painted(screen);
}

fn open(screen: &mut Screen) {
    let id = screen.role(AccessRole::ComboBox).id;
    assert!(screen.act(id, AccessAction::Expand));
    painted(screen);
}

#[test]
fn a_closed_combo_says_its_choice_and_no_options() {
    let (screen, _) = screen_of(sizes());
    assert_eq!(screen.outline(), ["ComboBox Size"]);
    let node = screen.role(AccessRole::ComboBox).node;
    assert_eq!(node.value.as_deref(), Some("Medium"));
    assert_eq!(node.description, None);
    assert_eq!(node.expanded, Some(false));
    assert_eq!(node.popup, Some(AccessPopup::ListBox));
    use AccessActionKind::*;
    assert_eq!(node.actions, [Click, Expand, Focus]);
}

#[test]
fn the_choice_is_not_the_name() {
    let screen = Screen::one(sizes());
    assert_eq!(screen.role(AccessRole::ComboBox).node.name, None);
}

#[test]
fn a_placeholder_is_no_choice() {
    let (mut screen, picked) = screen_of(sizes().with_no_selection("- select -"));
    let node = screen.role(AccessRole::ComboBox).node;
    assert_eq!(node.value, None);
    assert_eq!(node.description.as_deref(), Some("- select -"));
    open(&mut screen);
    let chosen = |n: &AccessSnapshotNode| n.node.selected == Some(true);
    assert!(!screen.all().iter().any(chosen));
    assert!(screen.click("Large"));
    let node = screen.role(AccessRole::ComboBox).node;
    assert_eq!(node.value.as_deref(), Some("Large"));
    assert_eq!(node.description, None);
    assert_eq!(*picked.borrow(), [2]);
}

#[test]
fn an_open_list_holds_the_options_with_the_focus_on_the_highlight() {
    let (mut screen, _) = screen_of(sizes());
    let id = screen.role(AccessRole::ComboBox).id;
    assert!(!screen.act(id, AccessAction::Collapse), "it is closed");
    assert!(screen.act(id, AccessAction::Click));
    assert_eq!(
        screen.outline(),
        [
            "ComboBox Size",
            "ListBox -",
            "ListBoxOption Small",
            "ListBoxOption Medium",
            "ListBoxOption Large"
        ]
    );
    let list = screen.role(AccessRole::ListBox);
    assert_eq!(screen.role(AccessRole::ComboBox).children, [list.id]);
    assert_eq!(list.children.len(), 3);
    let node = screen.role(AccessRole::ComboBox).node;
    assert_eq!(node.expanded, Some(true));
    assert!(node.actions.contains(&AccessActionKind::Collapse));
    assert!(!node.actions.contains(&AccessActionKind::Expand));
    let selected = |s: &Screen, name: &str| s.named(name).node.selected;
    assert_eq!(selected(&screen, "Medium"), Some(true));
    assert_eq!(selected(&screen, "Large"), Some(false));
    let place = screen.named("Large").node.position;
    assert_eq!(place, Some(AccessPosition::new(2, 3)));
    assert_eq!(screen.role(AccessRole::ListBox).item_count, Some(3));
    assert_eq!(screen.named("Medium").node.toggled, None);
    assert_eq!(focused(&screen), "Medium");
    key(&mut screen, Key::ArrowDown);
    assert_eq!(focused(&screen), "Large");
    assert_eq!(selected(&screen, "Medium"), Some(true), "only highlighted");
    key(&mut screen, Key::Escape);
    assert_eq!(screen.outline(), ["ComboBox Size"]);
    assert_eq!(focused(&screen), "Size", "opening it gave it the focus");
    assert!(screen.act(id, AccessAction::Click));
    assert!(screen.act(id, AccessAction::Click), "a click closes it too");
    assert_eq!(screen.outline(), ["ComboBox Size"]);
}

#[test]
fn enter_picks_the_option_said_to_be_focused() {
    // Opened by the mouse, no row is painted highlighted; Enter picks one.
    let (mut screen, picked) = screen_of(sizes());
    let at = screen.role(AccessRole::ComboBox).bounds.center();
    click_at(&mut screen, at);
    assert_eq!(focused(&screen), "Medium");
    let small = screen.named("Small").bounds.center();
    screen.app.on_mouse_move(small.x, small.y);
    painted(&mut screen);
    assert_eq!(focused(&screen), "Small");
    key(&mut screen, Key::Enter);
    assert_eq!(*picked.borrow(), [0]);
    assert_eq!(focused(&screen), "Size", "the mouse gave it the focus");
}

#[test]
fn choosing_an_option_is_a_press_on_its_row() {
    let cell = Rc::new(Cell::new(1));
    let (mut screen, picked) = screen_of(sizes().with_selected_cell(Rc::clone(&cell)));
    open(&mut screen);
    assert!(screen.click("Large"));
    assert_eq!(screen.outline(), ["ComboBox Size"], "it closes");
    assert_eq!(cell.get(), 2);
    // A press on the row that is selected tells the app again.
    open(&mut screen);
    assert!(screen.click("Large"));
    assert_eq!(*picked.borrow(), [2, 2]);
    // The mouse finds nothing left over.
    let at = screen.role(AccessRole::ComboBox).bounds.center();
    click_at(&mut screen, at);
    let small = screen.named("Small").bounds.center();
    click_at(&mut screen, small);
    assert_eq!(*picked.borrow(), [2, 2, 0]);
    assert_eq!(screen.outline(), ["ComboBox Size"]);
}

#[test]
fn a_disabled_option_is_told_and_not_chosen() {
    let (mut screen, picked) = screen_of(
        sizes()
            .with_item_enabled(1, false)
            .with_item_tooltips(vec!["", "Sold out"]),
    );
    open(&mut screen);
    let medium = screen.named("Medium");
    assert!(medium.node.disabled && medium.node.actions.is_empty());
    assert_eq!(medium.node.description.as_deref(), Some("Sold out"));
    assert_eq!(screen.named("Small").node.description, None);
    for action in [AccessAction::Click, AccessAction::Focus] {
        assert!(!screen.act(medium.id, action));
    }
    assert!(picked.borrow().is_empty());
    // The highlight starts on it, and Enter picks nothing there.
    let focus = screen.tree.full().expect("updated").focus;
    assert_eq!(focus, screen.role(AccessRole::ListBox).id);
    key(&mut screen, Key::ArrowDown);
    assert_eq!(focused(&screen), "Large");
}

#[test]
fn focusing_an_option_highlights_it() {
    let (mut screen, picked) = screen_of(rows(100));
    open(&mut screen);
    let far = screen.named("Row 90").id;
    assert!(screen.act(far, AccessAction::Focus));
    painted(&mut screen);
    assert_eq!(focused(&screen), "Row 90");
    let list = screen.role(AccessRole::ListBox).bounds;
    assert!(list.contains(screen.named("Row 90").bounds.center()));
    key(&mut screen, Key::Enter);
    assert_eq!(*picked.borrow(), [90]);
}

#[test]
fn an_option_is_where_its_row_is_drawn() {
    let (mut screen, picked) = screen_of(rows(100));
    open(&mut screen);
    let row = screen.named("Row 60").id;
    assert!(screen.act(row, AccessAction::ScrollIntoView));
    painted(&mut screen);
    assert_eq!(focused(&screen), "Row 0", "the highlight stays");
    // Rows scrolled off either end are above and below, not nowhere.
    for i in [0, 30, 60, 99] {
        let drawn = combo_box(&mut screen).open_list_item_rect(i).expect("open");
        let told = screen.named(&format!("Row {i}")).bounds;
        let top = VIEW.height - drawn.top();
        assert!((told.x - drawn.x).abs() < 1e-6, "{i}: {told:?} {drawn:?}");
        assert!((told.y - top).abs() < 1e-6, "{i}: {told:?} {drawn:?}");
        assert_eq!((told.width, told.height), (drawn.width, drawn.height));
    }
    let list = screen.role(AccessRole::ListBox).bounds;
    let at = screen.named("Row 60").bounds.center();
    assert!(list.contains(at));
    assert!(!list.contains(screen.named("Row 0").bounds.center()));
    click_at(&mut screen, at);
    assert_eq!(*picked.borrow(), [60]);
}

#[test]
fn an_open_combo_in_a_dialog_leaves_the_dialog() {
    let (picked, pick) = log();
    let form = FlexColumn::new()
        .add(Box::new(Button::new("Done", font())))
        .add(Box::new(sizes().on_change(pick).with_access_name("Size")));
    let sheet = ModalSheet::new(Rc::new(Cell::new(true)), Box::new(form))
        .with_access_name("Order")
        .with_panel_size(Size::new(200.0, 200.0));
    let stack = Stack::new()
        .add(Box::new(Button::new("Behind", font())))
        .add(Box::new(sheet));
    let mut screen = Screen::of(Box::new(stack));
    open(&mut screen);
    let outline = screen.outline();
    assert_eq!(
        outline[..4],
        ["Dialog Order", "Button Done", "ComboBox Size", "ListBox -"]
    );
    assert_eq!(outline.len(), 7);
    assert_eq!(focused(&screen), "Medium");
    let done = screen.named("Done").id;
    assert!(!screen.act(done, AccessAction::Click), "the list is open");
    assert!(screen.click("Small"));
    assert_eq!(*picked.borrow(), [0]);
    assert_eq!(focused(&screen), "Size");
    assert_eq!(
        screen.outline(),
        ["Dialog Order", "Button Done", "ComboBox Size"]
    );
}

#[test]
fn a_disabled_combo_opens_for_no_one() {
    let enabled = Rc::new(Cell::new(true));
    let is_enabled = Rc::clone(&enabled);
    let (mut screen, picked) = screen_of(sizes().with_enabled_fn(move || is_enabled.get()));
    let id = screen.role(AccessRole::ComboBox).id;
    open(&mut screen);
    let large = screen.named("Large").id;
    // Disabled while open, before the next layout closes it.
    enabled.set(false);
    assert!(!screen.act(large, AccessAction::Click));
    assert_eq!(screen.outline(), ["ComboBox Size"]);
    let combo = screen.role(AccessRole::ComboBox);
    assert!(combo.node.disabled && combo.node.actions.is_empty() && !combo.focusable);
    assert_eq!(combo.node.expanded, Some(false));
    assert_eq!(combo.node.value.as_deref(), Some("Medium"));
    for action in [
        AccessAction::Click,
        AccessAction::Expand,
        AccessAction::Focus,
    ] {
        assert!(!screen.act(id, action));
    }
    assert!(picked.borrow().is_empty());
}

#[test]
fn an_option_of_a_replaced_list_is_refused() {
    let list = |names: &[&str]| names.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let click = AccessAction::Click;
    for name in ["A", "B", "C"] {
        // The open list still shows the old options, whose numbers now mean
        // others. As a press does, the click closes it.
        let options = Rc::new(RefCell::new(list(&["A", "B", "C"])));
        let (mut screen, picked) = screen_of(sizes().with_options_cell(Rc::clone(&options)));
        open(&mut screen);
        *options.borrow_mut() = list(&["X", "A", "C"]);
        assert!(!screen.click(name));
        assert_eq!(screen.outline(), ["ComboBox Size"]);

        // Closed, and opened again with the new list, before the next update.
        *options.borrow_mut() = list(&["A", "B", "C"]);
        screen.frame();
        open(&mut screen);
        let id = screen.named(name).id;
        *options.borrow_mut() = list(&["X", "A", "C"]);
        combo_box(&mut screen).on_event(&Event::WindowDeactivated);
        screen.app.layout(VIEW);
        combo_box(&mut screen).on_event(&Event::KeyDown {
            key: Key::Enter,
            modifiers: Modifiers::default(),
        });
        let picks: &[usize] = match name {
            "A" => &[1],
            "B" => &[],
            _ => &[2],
        };
        let done = screen.tree.perform(&mut screen.app, id, &click);
        assert_eq!(done, !picks.is_empty(), "{name}");
        assert_eq!(*picked.borrow(), picks, "its number in the new list");
    }
}

#[test]
fn two_options_with_one_text_are_told_apart() {
    let combo = ComboBox::new(vec!["Same", "Other", "Same"], 0, font());
    let (mut screen, picked) = screen_of(combo);
    open(&mut screen);
    let options = screen.role(AccessRole::ListBox).children;
    assert_ne!(options[0], options[2]);
    assert!(screen.act(options[2], AccessAction::Click));
    assert_eq!(*picked.borrow(), [2]);
}

#[test]
fn an_option_whose_namesake_went_is_another() {
    let options = Rc::new(RefCell::new(vec!["Same".to_string(), "Same".into()]));
    let (mut screen, picked) = screen_of(sizes().with_options_cell(Rc::clone(&options)));
    open(&mut screen);
    let first = screen.role(AccessRole::ListBox).children[0];
    // Closed, replaced and opened again before the next update.
    combo_box(&mut screen).on_event(&Event::WindowDeactivated);
    options.borrow_mut().remove(0);
    screen.app.layout(VIEW);
    combo_box(&mut screen).on_event(&Event::KeyDown {
        key: Key::Enter,
        modifiers: Modifiers::default(),
    });
    assert!(!screen.act(first, AccessAction::Click));
    assert!(picked.borrow().is_empty());
}

#[test]
fn telling_of_a_long_font_list_asks_for_no_font() {
    let asked = Rc::new(Cell::new(0));
    let count = Rc::clone(&asked);
    let combo = rows(1500).with_item_font_fn(move |_| {
        count.set(count.get() + 1);
        None
    });
    let (mut screen, _) = screen_of(combo);
    let id = screen.role(AccessRole::ComboBox).id;
    assert!(screen.act(id, AccessAction::Expand));
    assert_eq!(screen.role(AccessRole::ListBox).children.len(), 1500);
    assert_eq!(asked.get(), 0);
    painted(&mut screen);
    let shown = asked.get();
    assert!((1..100).contains(&shown), "only those painted: {shown}");
    let update = screen.tree.update(&screen.app, "Test");
    assert!(update.is_empty());
    assert_eq!(asked.get(), shown);
}

#[test]
fn an_empty_list_has_the_focus_itself() {
    let (mut screen, picked) = screen_of(ComboBox::new(Vec::<String>::new(), 0, font()));
    assert_eq!(screen.role(AccessRole::ComboBox).node.value, None);
    open(&mut screen);
    assert_eq!(screen.outline(), ["ComboBox Size", "ListBox -"]);
    let focus = screen.tree.full().expect("updated").focus;
    assert_eq!(focus, screen.role(AccessRole::ListBox).id);
    key(&mut screen, Key::Enter);
    assert_eq!(screen.outline(), ["ComboBox Size"]);
    assert!(picked.borrow().is_empty());
}

/// How long describing an open list of 1,500 options takes; run with
/// `cargo test -p agg-gui --release access_tests -- --ignored --nocapture`.
#[test]
#[ignore = "timing"]
fn describing_a_long_list_timing() {
    let (mut screen, _) = screen_of(rows(1500));
    open(&mut screen);
    let start = std::time::Instant::now();
    for _ in 0..100 {
        std::hint::black_box(combo_box(&mut screen).access_node());
    }
    println!("describe 1,500 options: {:?}", start.elapsed() / 100);
    let start = std::time::Instant::now();
    for _ in 0..100 {
        screen.tree.update(&screen.app, "Test");
    }
    println!("whole update: {:?}", start.elapsed() / 100);
}
