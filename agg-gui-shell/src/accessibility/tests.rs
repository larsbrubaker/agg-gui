//! Tests of the accessibility module without a window: the vocabulary both
//! ways (`tests/mapping.rs`), what the publisher sends and does
//! (`tests/publisher.rs`), and texts as AccessKit reads them (`tests/text.rs`,
//! with the widget of `tests/page.rs`), and what is announced
//! (`tests/live.rs`), against a real [`App`] and the tree AccessKit's platform
//! adapters keep, which panics on a malformed update. This file holds the
//! widget they share.

mod live;
mod mapping;
mod page;
mod publisher;
mod text;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use agg_gui::access::{AccessAction, AccessActionKind, AccessNode, AccessRole};
use agg_gui::{App, DrawCtx, Event, EventResult, Rect, Size, Widget};

const VIEW: Size = Size {
    width: 200.0,
    height: 100.0,
};

/// A widget that describes itself as `node` and counts its clicks.
struct Probe {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    node: Rc<RefCell<Option<AccessNode>>>,
    clicks: Rc<Cell<u32>>,
    /// The numbers it was set to.
    values: Rc<RefCell<Vec<f64>>>,
    /// How often it was asked what it is: once per walk of the tree.
    walks: Rc<Cell<u32>>,
    layouts: Rc<Cell<u32>>,
}

impl Probe {
    fn new(node: Option<AccessNode>) -> Self {
        Self {
            bounds: Rect::new(10.0, 20.0, 30.0, 40.0),
            children: Vec::new(),
            node: Rc::new(RefCell::new(node)),
            clicks: Rc::default(),
            values: Rc::default(),
            walks: Rc::default(),
            layouts: Rc::default(),
        }
    }
}

impl Widget for Probe {
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }
    fn layout(&mut self, available: Size) -> Size {
        self.layouts.set(self.layouts.get() + 1);
        available
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
    fn access_node(&self) -> Option<AccessNode> {
        self.walks.set(self.walks.get() + 1);
        self.node.borrow().clone()
    }
    fn perform_access_action(&mut self, action: &AccessAction, _part: Option<u64>) -> bool {
        let click = *action == AccessAction::Click;
        self.clicks.set(self.clicks.get() + u32::from(click));
        if let AccessAction::SetValue(value) = action {
            self.values.borrow_mut().push(*value);
            return true;
        }
        click
    }
}

/// An app of a "Save" button and a "Ready" label, with handles on both.
struct Scene {
    app: App,
    button: Rc<RefCell<Option<AccessNode>>>,
    label: Rc<RefCell<Option<AccessNode>>>,
    clicks: Rc<Cell<u32>>,
    walks: Rc<Cell<u32>>,
    /// How often the app was laid out.
    layouts: Rc<Cell<u32>>,
}

fn scene() -> Scene {
    let button = Probe::new(Some(
        AccessNode::new(AccessRole::Button)
            .with_name("Save")
            .with_action(AccessActionKind::Click),
    ));
    let label = Probe::new(Some(AccessNode::new(AccessRole::Label).with_name("Ready")));
    let mut root = Probe::new(None);
    let (button_node, label_node) = (Rc::clone(&button.node), Rc::clone(&label.node));
    let (clicks, walks) = (Rc::clone(&button.clicks), Rc::clone(&button.walks));
    let layouts = Rc::clone(&root.layouts);
    root.children = vec![Box::new(button), Box::new(label)];
    let mut app = App::new(Box::new(root));
    app.layout(VIEW);
    Scene {
        app,
        button: button_node,
        label: label_node,
        clicks,
        walks,
        layouts,
    }
}
