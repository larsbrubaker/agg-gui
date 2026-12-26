//! Lists that are read, not chosen from, for a screen reader: the reorder
//! list, tapped and with its rows moved, and a list an app describes itself.

use super::*;
use crate::{Event, EventResult, Key, Modifiers, MouseButton, WidgetBase};

type Tapped = Rc<RefCell<Vec<usize>>>;

fn labels(names: &[&str]) -> Vec<Box<dyn Widget>> {
    names
        .iter()
        .map(|name| Box::new(Label::new(*name, font())) as Box<dyn Widget>)
        .collect()
}

/// "A", "B" and "C", their taps logged.
fn tappable() -> (ReorderList, Tapped) {
    let (tapped, tap) = log();
    let list = ReorderList::new(labels(&["A", "B", "C"])).on_tap(tap);
    (list, tapped)
}

fn items(screen: &Screen) -> Vec<AccessSnapshotNode> {
    let item = |n: &AccessSnapshotNode| n.node.role == AccessRole::ListItem;
    screen.all().into_iter().filter(item).collect()
}

#[test]
fn a_reorder_list_is_a_list_of_items_holding_their_rows() {
    let screen = Screen::one(ReorderList::new(labels(&["A", "B"])).with_access_name("Steps"));
    assert_eq!(
        screen.outline(),
        [
            "List Steps",
            "ListItem -",
            "Label A",
            "ListItem -",
            "Label B"
        ]
    );
    assert_eq!(screen.role(AccessRole::List).item_count, Some(2));
    let items = items(&screen);
    assert_eq!(items[1].node.position, Some(AccessPosition::new(1, 2)));
    assert_eq!(items[1].children, [screen.named("B").id]);
    assert!(items[1].node.actions.is_empty(), "nobody listens for taps");
}

#[test]
fn a_tap_on_an_item_is_told_to_the_app() {
    let (list, tapped) = tappable();
    let mut screen = Screen::one(list);
    let named = items(&screen)[1].clone();
    assert_eq!(named.node.name.as_deref(), Some("B"));
    assert_eq!(named.node.actions, [AccessActionKind::Click]);
    assert!(screen.act(named.id, AccessAction::Click));
    assert_eq!(*tapped.borrow(), [1]);
    // The mouse's tap runs the same callback, still in its place.
    let at = named.bounds.center();
    let none = Modifiers::default();
    screen
        .app
        .on_mouse_down(at.x, at.y, MouseButton::Left, none);
    screen.app.on_mouse_up(at.x, at.y, MouseButton::Left, none);
    assert_eq!(*tapped.borrow(), [1, 1]);
}

#[test]
fn a_moved_row_keeps_its_id_and_taps_at_its_new_place() {
    let (told, tell) = log();
    let (moved, tell_move) = log();
    let mut tell_move = tell_move;
    let rows = ["A", "B", "C"].map(|n| Box::new(Button::new(n, font())) as Box<dyn Widget>);
    let mut screen = Screen::one(
        ReorderList::new(rows.into())
            .on_tap(tell)
            .on_reorder(move |from, to| tell_move((from, to))),
    );
    let a = items(&screen)[0].clone();
    assert!(screen.act(a.children[0], AccessAction::Focus));
    let a = a.id;
    let alt = Modifiers {
        alt: true,
        ..Modifiers::default()
    };
    screen.app.on_key_down(Key::ArrowDown, alt);
    assert_eq!(*moved.borrow(), [(0, 1)]);
    // Before the next layout.
    let click = AccessAction::Click;
    assert!(screen.tree.perform(&mut screen.app, a, &click));
    assert_eq!(*told.borrow(), [1]);
    screen.frame();
    assert_eq!(items(&screen)[1].id, a);
    assert!(screen.act(a, AccessAction::Click));
    assert_eq!(*told.borrow(), [1, 1]);
}

/// Rows an app builds itself: a list of its own role around items of theirs.
struct Described {
    node: AccessNode,
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    base: WidgetBase,
}

fn described(node: AccessNode, children: Vec<Box<dyn Widget>>) -> Box<dyn Widget> {
    Box::new(Described {
        node,
        bounds: Rect::default(),
        children,
        base: WidgetBase::new(),
    })
}

impl Widget for Described {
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
    fn widget_base(&self) -> Option<&WidgetBase> {
        Some(&self.base)
    }
    fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
        Some(&mut self.base)
    }
    fn layout(&mut self, available: Size) -> Size {
        let mut height = 0.0;
        for child in &mut self.children {
            let size = child.layout(available);
            child.set_bounds(Rect::new(0.0, height, size.width, size.height));
            height += size.height;
        }
        Size::new(available.width, height)
    }
    fn paint(&mut self, _ctx: &mut dyn crate::DrawCtx) {}
    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
    fn access_node(&self) -> Option<AccessNode> {
        Some(self.node.clone())
    }
}

#[test]
fn an_apps_own_container_can_be_a_list() {
    let (count, add) = counter();
    let mut add = Some(add);
    let rows = ["report.txt", "notes.txt"].map(|file| {
        let delete = Button::new("Delete", font());
        let delete = match add.take() {
            Some(add) => delete.on_click(add),
            None => delete,
        };
        let row = FlexRow::new()
            .add(Box::new(Label::new(file, font())))
            .add(Box::new(delete.with_access_name(format!("Delete {file}"))));
        described(AccessNode::new(AccessRole::ListItem), vec![Box::new(row)])
    });
    let list = AccessNode::new(AccessRole::List).with_name("Files");
    let mut screen = Screen::of(described(list, rows.into()));
    assert_eq!(
        screen.outline(),
        [
            "List Files",
            "ListItem -",
            "Label report.txt",
            "Button Delete report.txt",
            "ListItem -",
            "Label notes.txt",
            "Button Delete notes.txt"
        ]
    );
    assert_eq!(screen.role(AccessRole::List).children.len(), 2);
    assert!(screen.click("Delete report.txt"));
    assert_eq!(count.get(), 1);
}
