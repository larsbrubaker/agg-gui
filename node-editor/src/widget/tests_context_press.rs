//! Tests for the press a node context menu is asked for
//! ([`crate::NodeContextPress`], `NodeGraphModel::node_context_menu_at` and
//! `on_node_context_action_at`, built in `widget/popup.rs`): a right press
//! on a row inside a hosted card body tells the host the canvas point and
//! the ids of the body widgets under it, innermost first, and a press on
//! the card's title bar, or on a socket drawn over a row, carries the
//! point and no widget ids. The hosted
//! fixtures (`HostedModel`, `dispatch`) come from [`super::tests_hosted`].

use std::cell::RefCell;

use agg_gui::{DrawCtx, Event, EventResult, MenuEntry, MenuItem, Modifiers, MouseButton};
use agg_gui::{Point, Rect, Size};

use super::hosted::HostedNodeBody;
use super::tests_hosted::{dispatch, node_with_sockets, HostedModel};
use super::*;
use crate::draw::{NODE_BOTTOM_PAD, TITLE_HEIGHT};
use crate::model::PropertyValue;
use crate::model::{NodeContextPress, NodeTypeView, NodeView, NoodleResult, NoodleView};

const VIEW: Size = Size {
    width: 800.0,
    height: 600.0,
};
const ROW_H: f64 = 25.0;
const BODY_H: f64 = 2.0 * ROW_H;

/// A hosted model that records every press its node menu and the menu's
/// actions are asked with.
#[derive(Default)]
struct PressModel {
    hosted: HostedModel,
    /// `node_context_menu_at` takes `&self`, as `node_context_menu` does.
    menu_presses: RefCell<Vec<(NodeId, NodeContextPress)>>,
    action_presses: Vec<(NodeId, String, NodeContextPress)>,
}

impl NodeGraphModel for PressModel {
    fn nodes(&self) -> Vec<NodeView> {
        self.hosted.nodes()
    }
    fn noodles(&self) -> Vec<NoodleView> {
        self.hosted.noodles()
    }
    fn node_types_by_category(&self) -> Vec<(String, Vec<NodeTypeView>)> {
        vec![]
    }
    fn set_node_position(&mut self, id: NodeId, pos: [f64; 2]) {
        self.hosted.set_node_position(id, pos)
    }
    fn add_node(&mut self, _: &str, _: [f64; 2]) -> Option<NodeId> {
        None
    }
    fn remove_node(&mut self, id: NodeId) {
        self.hosted.remove_node(id)
    }
    fn try_add_noodle(&mut self, a: NodeId, b: &str, c: NodeId, d: &str) -> NoodleResult {
        self.hosted.try_add_noodle(a, b, c, d)
    }
    fn remove_noodle(&mut self, a: NodeId, b: &str, c: NodeId, d: &str) -> bool {
        self.hosted.remove_noodle(a, b, c, d)
    }
    fn set_property(&mut self, id: NodeId, name: &str, value: PropertyValue) {
        self.hosted.set_property(id, name, value)
    }
    fn body_epoch(&self) -> u64 {
        self.hosted.body_epoch()
    }
    fn node_context_menu_at(
        &self,
        node: NodeId,
        press: &NodeContextPress,
    ) -> Option<Vec<MenuEntry>> {
        self.menu_presses.borrow_mut().push((node, press.clone()));
        Some(vec![MenuEntry::Item(MenuItem::action(
            "Add On-Screen Handle",
            "add-handle",
        ))])
    }
    fn on_node_context_action_at(
        &mut self,
        node: NodeId,
        action: &str,
        press: &NodeContextPress,
    ) -> Option<NodeEditorCommand> {
        self.action_presses
            .push((node, action.to_string(), press.clone()));
        None
    }
}

/// A plain widget with an id that ignores every event, so a right press
/// on it reaches the editor.
struct Named {
    id: &'static str,
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
}

impl Named {
    fn new(id: &'static str, children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            id,
            bounds: Rect::new(0.0, 0.0, 0.0, 0.0),
            children,
        }
    }
}

impl Widget for Named {
    fn type_name(&self) -> &'static str {
        "Named"
    }
    fn id(&self) -> Option<&str> {
        Some(self.id)
    }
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
    fn measure_min_height(&self, _w: f64) -> f64 {
        if self.children.is_empty() {
            ROW_H
        } else {
            BODY_H
        }
    }
    /// Stacks the children top down, `ROW_H` each (Y up).
    fn layout(&mut self, available: Size) -> Size {
        let height = self.measure_min_height(available.width);
        for (i, c) in self.children.iter_mut().enumerate() {
            c.layout(Size::new(available.width, ROW_H));
            let top = height - ROW_H * i as f64;
            c.set_bounds(Rect::new(0.0, top - ROW_H, available.width, ROW_H));
        }
        Size::new(available.width, height)
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
}

/// One hosted card at canvas top-left `(100, 400)` whose body ("body")
/// holds "row-a" over "row-b", viewed panned and zoomed.
fn fixture() -> (NodeEditor, Arc<Mutex<PressModel>>) {
    let model = Arc::new(Mutex::new(PressModel::default()));
    model.lock().unwrap().hosted.inner.nodes = vec![node_with_sockets(1, [100.0, 400.0])];
    let shared: SharedModel = model.clone();
    let mut editor = NodeEditor::new(shared).with_body_factory(|_n: &NodeView| {
        let rows: Vec<Box<dyn Widget>> = vec![
            Box::new(Named::new("row-a", Vec::new())),
            Box::new(Named::new("row-b", Vec::new())),
        ];
        Some(HostedNodeBody::new(Box::new(Named::new("body", rows))))
    });
    editor.canvas_offset = [37.0, -21.0];
    editor.canvas_scale = 1.5;
    editor.layout(VIEW);
    (editor, model)
}

fn to_screen(canvas: [f64; 2]) -> Point {
    Point::new(canvas[0] * 1.5 + 37.0, canvas[1] * 1.5 - 21.0)
}

fn right_press(editor: &mut NodeEditor, at: Point) {
    let event = Event::MouseDown {
        pos: at,
        button: MouseButton::Right,
        modifiers: Modifiers::default(),
    };
    dispatch(editor, event, at);
}

fn assert_near(got: [f64; 2], want: [f64; 2]) {
    assert!(
        (got[0] - want[0]).abs() < 1e-9 && (got[1] - want[1]).abs() < 1e-9,
        "canvas_pos {got:?}, expected {want:?}"
    );
}

#[test]
fn a_right_press_on_a_hosted_row_names_the_row_to_the_menu_and_its_action() {
    let (mut editor, model) = fixture();
    let card_bottom = 400.0 - (TITLE_HEIGHT + BODY_H + NODE_BOTTOM_PAD);
    // Body-local y 10 is inside the lower row, "row-b".
    let canvas = [120.0, card_bottom + NODE_BOTTOM_PAD + 10.0];
    right_press(&mut editor, to_screen(canvas));

    assert!(
        editor.open_context_menu().is_some(),
        "the host's menu opens"
    );
    {
        let m = model.lock().unwrap();
        let presses = m.menu_presses.borrow();
        assert_eq!(presses.len(), 1);
        let (node, press) = &presses[0];
        assert_eq!(*node, NodeId(1));
        assert_near(press.canvas_pos, canvas);
        assert_eq!(press.widget_ids, ["row-b", "body"]);
    }

    editor.handle_popup_action("add-handle");
    let m = model.lock().unwrap();
    assert_eq!(m.action_presses.len(), 1);
    let (node, action, press) = &m.action_presses[0];
    assert_eq!((*node, action.as_str()), (NodeId(1), "add-handle"));
    assert_eq!(press.widget_ids, ["row-b", "body"]);
    assert_near(press.canvas_pos, canvas);
}

#[test]
fn a_right_press_on_the_title_bar_names_no_widget() {
    let (mut editor, model) = fixture();
    let canvas = [120.0, 400.0 - TITLE_HEIGHT / 2.0];
    right_press(&mut editor, to_screen(canvas));

    let m = model.lock().unwrap();
    let presses = m.menu_presses.borrow();
    assert_eq!(presses.len(), 1);
    let (node, press) = &presses[0];
    assert_eq!(*node, NodeId(1));
    assert_near(press.canvas_pos, canvas);
    assert!(press.widget_ids.is_empty(), "got {:?}", press.widget_ids);
}

#[test]
fn a_right_press_on_a_socket_over_a_row_names_no_widget() {
    let (mut editor, model) = fixture();
    // The `Width` input stacks second under the title bar, 1.5 rows down
    // the body's left edge, over "row-b"; the card claims the press there.
    let canvas = [102.0, 400.0 - TITLE_HEIGHT - 1.5 * crate::draw::ROW_HEIGHT];
    right_press(&mut editor, to_screen(canvas));

    let m = model.lock().unwrap();
    let presses = m.menu_presses.borrow();
    assert_eq!(presses.len(), 1);
    assert_near(presses[0].1.canvas_pos, canvas);
    assert!(
        presses[0].1.widget_ids.is_empty(),
        "got {:?}",
        presses[0].1.widget_ids
    );
}
