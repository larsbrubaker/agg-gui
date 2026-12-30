//! An open popup (a menu, a combo box's list): which of its parts is reported
//! as focused while the app's focus is elsewhere, moving its highlight, and
//! what its items say of the whole.

use super::*;

const PANEL: u64 = 1;
const CUT: u64 = 10;
const COPY: u64 = 11;
const PASTE: u64 = 12;

/// What a test sees and sets of a [`Popup`].
#[derive(Default)]
struct State {
    open: Cell<bool>,
    /// The active part.
    highlight: Cell<Option<u64>>,
    /// Each action it was asked for.
    asked: RefCell<Vec<String>>,
}

/// A widget that opens a panel over the window: the rows "Cut" and "Copy",
/// which can be highlighted when asked, and "Paste", which cannot.
struct Popup {
    state: Rc<State>,
    role: AccessRole,
    focusable: bool,
    bounds: Rect,
    children: Children,
}

/// A menu bar never takes the focus; a combo box does.
fn popup(role: AccessRole) -> (Box<Popup>, Rc<State>) {
    let state = Rc::new(State::default());
    let popup = Popup {
        state: Rc::clone(&state),
        role,
        focusable: role == AccessRole::ComboBox,
        bounds: Rect::new(0.0, 0.0, 20.0, 10.0),
        children: Vec::new(),
    };
    (Box::new(popup), state)
}

impl State {
    fn open_at(&self, highlight: Option<u64>) {
        self.open.set(true);
        self.highlight.set(highlight);
    }
}

impl Widget for Popup {
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, b: Rect) {
        self.bounds = b;
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }
    fn layout(&mut self, available: Size) -> Size {
        available
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _e: &Event) -> EventResult {
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        self.focusable
    }
    fn has_active_modal(&self) -> bool {
        self.state.open.get()
    }
    fn access_node(&self) -> Option<AccessNode> {
        let node = AccessNode::new(self.role)
            .with_name("popup")
            .with_popup(AccessPopup::Menu)
            .with_action(AccessActionKind::Click)
            .with_action(AccessActionKind::Expand);
        if !self.state.open.get() {
            return Some(node);
        }
        let row = |key, name: &str| {
            let node = AccessNode::new(AccessRole::MenuItem)
                .with_name(name)
                .with_action(AccessActionKind::Click);
            AccessVirtualChild::new(key, Rect::new(0.0, 0.0, 9.0, 9.0), node)
        };
        let mut panel = AccessNode::new(AccessRole::Menu).with_name("panel");
        for (key, name) in [(CUT, "Cut"), (COPY, "Copy")] {
            let mut row = row(key, name);
            row.node = row.node.with_action(AccessActionKind::Focus);
            panel = panel.with_virtual_child(row);
        }
        panel = panel.with_virtual_child(row(PASTE, "Paste"));
        let panel = AccessVirtualChild::new(PANEL, Rect::new(0.0, 0.0, 9.0, 30.0), panel);
        Some(
            node.with_virtual_child(panel)
                .with_active_child(self.state.highlight.get()),
        )
    }
    fn perform_access_action(&mut self, action: &AccessAction, part: Option<u64>) -> bool {
        let asked = format!("{action:?} {part:?}");
        self.state.asked.borrow_mut().push(asked);
        if *action == AccessAction::Focus {
            self.state.highlight.set(part);
        }
        true
    }
}

/// A field, focused, and beside it `popup`.
fn field_and(popup: Box<dyn Widget>) -> App {
    let mut app = app_of(vec![button("field")]);
    // Focused before the popup shows: a modal keeps Tab to itself.
    tab(&mut app, 1);
    root_children(&mut app).push(popup);
    app.layout(VIEW);
    assert_eq!(app.focused_path(), Some(&[0][..]));
    app
}

/// The name of the focused node.
fn focused(app: &App) -> String {
    let update = full(app);
    let node = update.nodes.iter().find(|n| n.id == update.focus);
    node.and_then(|n| n.node.name.clone()).expect("a name")
}

/// The reported nodes that can take the focus.
fn focusable(app: &App) -> Vec<String> {
    let update = full(app);
    for n in &update.nodes {
        let listed = n.node.actions.contains(&AccessActionKind::Focus);
        assert_eq!(listed, n.focusable, "{:?}", n.node.name);
    }
    let can = update.nodes.into_iter().filter(|n| n.focusable);
    can.filter_map(|n| n.node.name).collect()
}

#[test]
fn the_highlighted_row_is_the_focus_while_the_field_keeps_the_apps() {
    let (bar, state) = popup(AccessRole::MenuBar);
    let app = field_and(bar);
    assert_eq!(focused(&app), "field");
    state.open_at(Some(PANEL));
    assert_eq!(focused(&app), "panel", "no row highlighted yet");
    for (key, name) in [(CUT, "Cut"), (COPY, "Copy"), (PASTE, "Paste")] {
        state.highlight.set(Some(key));
        assert_eq!(focused(&app), name);
    }
    assert_eq!(app.focused_path(), Some(&[0][..]));
    state.open.set(false);
    assert_eq!(focused(&app), "field");
}

#[test]
fn a_client_hears_the_focus_go_to_the_popup_and_back() {
    let (bar, state) = popup(AccessRole::MenuBar);
    let app = field_and(bar);
    let mut tree = AccessTree::new();
    let field = tree.update(&app, "Test").focus;
    state.open_at(Some(CUT));
    let opened = tree.update(&app, "Test");
    assert!(opened.focus_changed);
    assert_eq!(opened.focus, named(&opened, "Cut").id);
    state.open.set(false);
    let closed = tree.update(&app, "Test");
    assert!(closed.focus_changed);
    assert_eq!(closed.focus, field);
}

#[test]
fn of_the_rows_only_the_active_one_and_those_that_say_so_can_be_focused() {
    let (bar, state) = popup(AccessRole::MenuBar);
    let app = field_and(bar);
    state.open_at(Some(PASTE));
    assert_eq!(focusable(&app), ["field", "Cut", "Copy", "Paste"]);
    state.highlight.set(Some(CUT));
    assert_eq!(focusable(&app), ["field", "Cut", "Copy"]);
}

#[test]
fn a_modal_without_an_active_part_changes_nothing() {
    let (bar, state) = popup(AccessRole::MenuBar);
    let app = field_and(bar);
    state.open_at(None);
    assert_eq!(focused(&app), "field");
    assert_eq!(focusable(&app), ["field"]);
    state.highlight.set(Some(99));
    assert_eq!(focused(&app), "field", "it has no such part");
}

#[test]
fn a_popup_folded_into_its_card_leaves_the_focus() {
    let (bar, state) = popup(AccessRole::MenuBar);
    let node = AccessNode::new(AccessRole::Button)
        .with_name("card")
        .with_children_folded();
    let mut card = probe(Some(node));
    card.children.push(bar);
    let app = field_and(Box::new(card));
    state.open_at(Some(CUT));
    assert_eq!(focused(&app), "field");
    assert_eq!(
        outline(&full(&app)),
        ["0 Window Test", "1 Button field", "1 Button card"]
    );
}

#[test]
fn the_rows_of_a_popup_in_a_blocked_panel_are_disabled() {
    let (bar, state) = popup(AccessRole::MenuBar);
    let mut panel = Probe {
        blocks: true,
        ..plain(Vec::new())
    };
    panel.children.push(bar);
    let app = field_and(Box::new(panel));
    state.open_at(Some(CUT));
    assert_eq!(focusable(&app), ["field"]);
    assert!(named(&full(&app), "Cut").node.disabled);
}

/// The dialog holds the open list, and nothing behind it is told.
#[test]
fn a_combo_box_open_in_a_dialog_has_the_focus_in_its_list() {
    let (combo, state) = popup(AccessRole::ComboBox);
    let node = AccessNode::new(AccessRole::Dialog)
        .with_name("dialog")
        .with_modal(true);
    let mut dialog = Probe {
        modal: true,
        ..probe(Some(node))
    }
    .holding(vec![button("OK")]);
    dialog.children.push(combo);
    let mut app = field_and(Box::new(dialog));
    tab(&mut app, 1);
    assert_eq!(focused(&app), "OK");
    state.open_at(Some(COPY));
    assert_eq!(focused(&app), "Copy");
    assert_eq!(
        outline(&full(&app)),
        [
            "0 Window Test",
            "1 Dialog dialog",
            "2 Button OK",
            "2 ComboBox popup",
            "3 Menu panel",
            "4 MenuItem Cut",
            "4 MenuItem Copy",
            "4 MenuItem Paste"
        ]
    );
    // With the app's focus on the combo box itself it is the same.
    tab(&mut app, 1);
    assert_eq!(app.focused_path(), Some(&[1, 1][..]));
    assert_eq!(focused(&app), "Copy");
    state.open.set(false);
    assert_eq!(focused(&app), "popup");
}

/// Whatever is told to open its popup takes the focus first, as a press gives
/// it; the menu bar leaves it where it is.
#[test]
fn opening_a_popup_focuses_what_takes_the_focus() {
    for (role, focus) in [(AccessRole::ComboBox, 1), (AccessRole::MenuBar, 0)] {
        for action in [AccessAction::Click, AccessAction::Expand] {
            let (widget, state) = popup(role);
            let mut app = field_and(widget);
            let mut tree = AccessTree::new();
            let id = named(&tree.update(&app, "Test"), "popup").id;
            assert!(tree.perform(&mut app, id, &action));
            assert_eq!(app.focused_path(), Some(&[focus][..]), "{role:?}");
            assert_eq!(*state.asked.borrow(), [format!("{action:?} None")]);
        }
    }
}

/// Ask for the focus on the part `name`; whether it was done.
fn focus_part(app: &mut App, name: &str) -> bool {
    let mut tree = AccessTree::new();
    let id = named(&tree.update(app, "Test"), name).id;
    tree.perform(app, id, &AccessAction::Focus)
}

#[test]
fn focusing_a_row_moves_the_highlight_and_leaves_the_field_its_focus() {
    let (bar, state) = popup(AccessRole::MenuBar);
    let mut app = field_and(bar);
    state.open_at(Some(CUT));
    assert!(focus_part(&mut app, "Copy"));
    assert_eq!(*state.asked.borrow(), ["Focus Some(11)"]);
    assert_eq!(focused(&app), "Copy");
    assert_eq!(app.focused_path(), Some(&[0][..]));
    // It is there already.
    assert!(focus_part(&mut app, "Copy"));
    assert!(!focus_part(&mut app, "Paste"), "it does not say it can");
    assert_eq!(state.asked.borrow().len(), 1);
    assert_eq!(app.focused_path(), Some(&[0][..]));
}

#[test]
fn the_highlight_of_the_focused_widget_moves_too() {
    let (combo, state) = popup(AccessRole::ComboBox);
    let mut app = field_and(combo);
    // Open, with the focus elsewhere: it stays there.
    state.open_at(Some(CUT));
    assert!(focus_part(&mut app, "Copy"));
    assert_eq!(app.focused_path(), Some(&[0][..]));
    state.open.set(false);
    tab(&mut app, 1);
    assert_eq!(app.focused_path(), Some(&[1][..]));
    state.open_at(Some(COPY));
    assert!(focus_part(&mut app, "Cut"));
    assert_eq!(app.focused_path(), Some(&[1][..]));
    assert_eq!(focused(&app), "Cut");
    assert_eq!(*state.asked.borrow(), ["Focus Some(11)", "Focus Some(10)"]);
}

#[test]
fn a_part_that_only_scrolls_into_view_is_not_operated() {
    use crate::access::tree::can_be_operated;
    let app = |kind| {
        let node = AccessNode::new(AccessRole::TreeItem)
            .with_name("row")
            .with_action(kind);
        full(&app_of(vec![probe(Some(node))]))
    };
    for (kind, operates) in [
        (AccessActionKind::ScrollIntoView, false),
        (AccessActionKind::Focus, false),
        (AccessActionKind::Expand, true),
        (AccessActionKind::Collapse, true),
        (AccessActionKind::Click, true),
    ] {
        assert_eq!(can_be_operated(named(&app(kind), "row")), operates);
    }
}

/// A list of rows, each saying where it is of how many.
fn list(rows: &[(usize, usize)]) -> Probe {
    let rows = rows.iter().map(|&(index, count)| {
        let node = AccessNode::new(AccessRole::ListBoxOption)
            .with_name(format!("row {index}"))
            .with_position(AccessPosition::new(index, count));
        probe(Some(node))
    });
    let node = AccessNode::new(AccessRole::ListBox).with_name("list");
    probe(Some(node)).holding(rows.collect())
}

#[test]
fn a_container_says_how_many_items_its_items_say_there_are() {
    let of = |rows: &[(usize, usize)]| {
        let update = full(&app_of(vec![list(rows)]));
        assert_eq!(update.nodes[0].item_count, None);
        named(&update, "list").item_count
    };
    assert_eq!(of(&[]), None);
    assert_eq!(of(&[(40, 1000), (41, 1000)]), Some(1000));
    assert_eq!(of(&[(0, 2), (0, 3)]), None, "they disagree");
}

/// A row added out of view changes no reported child but in its count.
#[test]
fn a_changed_count_is_told_for_the_container_too() {
    let (mut app, mut tree) = (app_of(vec![list(&[(0, 10)])]), AccessTree::new());
    tree.update(&app, "Test");
    let rows = root_children(&mut app)[0].children_mut();
    let row = rows[0].as_any_mut().and_then(|r| r.downcast_mut::<Probe>());
    let node = row.and_then(|r| r.node.as_mut()).expect("a described row");
    node.position = Some(AccessPosition::new(0, 11));
    let update = tree.update(&app, "Test");
    assert_eq!(update.nodes.len(), 2);
    assert_eq!(named(&update, "list").item_count, Some(11));
}
