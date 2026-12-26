//! Tests of the accessibility core, driven through a real [`App`] with small
//! widgets that describe themselves: what is reported and how it is named
//! (`tests/walk.rs`), ids and incremental updates (`tests/updates.rs`),
//! actions (`tests/perform.rs`), open popups (`tests/popup.rs`), and texts
//! (`tests/text.rs`, `tests/text_requests.rs`, with the widget of
//! `tests/page.rs`). This file holds what they share.

mod page;
mod perform;
mod popup;
mod text;
mod text_requests;
mod updates;
mod walk;

use super::*;
use crate::{App, DrawCtx, Event, EventResult, Rect, Size, Widget, WidgetBase};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const VIEW: Size = Size {
    width: 200.0,
    height: 100.0,
};

type Children = Vec<Box<dyn Widget>>;
type FocusBelow = Box<dyn FnMut(&mut Children)>;
type Action = Box<dyn FnMut(&mut Vec<Box<dyn Widget>>, &AccessAction, Option<u64>) -> bool>;

/// A widget that is whatever a test sets it to. It keeps the bounds and the
/// children it is given.
struct Probe {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    base: Option<WidgetBase>,
    node: Option<AccessNode>,
    /// Replaces the name in `node`.
    live_name: Option<Rc<RefCell<String>>>,
    visible: Rc<Cell<bool>>,
    enabled: bool,
    focusable: bool,
    blocks: bool,
    collapsed: bool,
    unpainted: bool,
    overlay: bool,
    modal: bool,
    /// What a text field would give away.
    text: Option<String>,
    action: Option<Action>,
    /// Run as the focus arrives at a widget below, before that one hears.
    on_focus_below: Option<FocusBelow>,
    /// Run as the focus leaves a widget below, before that one hears.
    on_blur_below: Option<FocusBelow>,
    /// Tabs it draws itself, keyed by their place, the first one selected.
    tabs: Option<Rc<RefCell<Vec<&'static str>>>>,
    /// The answer of `tooltip_text`, which can depend on the pointer.
    hover_tip: Option<String>,
}

fn probe(node: Option<AccessNode>) -> Probe {
    Probe {
        bounds: Rect::new(0.0, 0.0, 10.0, 10.0),
        children: Vec::new(),
        base: Some(WidgetBase::new()),
        node,
        live_name: None,
        visible: Rc::new(Cell::new(true)),
        enabled: true,
        focusable: false,
        blocks: false,
        collapsed: false,
        unpainted: false,
        overlay: false,
        modal: false,
        text: None,
        action: None,
        on_focus_below: None,
        on_blur_below: None,
        tabs: None,
        hover_tip: None,
    }
}

/// A container that does not describe itself.
fn plain(children: Vec<Probe>) -> Probe {
    probe(None).holding(children)
}

fn label(name: &str) -> Probe {
    probe(Some(AccessNode::new(AccessRole::Label).with_name(name)))
}

/// A focusable button that can be clicked.
fn button(name: &str) -> Probe {
    let node = AccessNode::new(AccessRole::Button)
        .with_name(name)
        .with_action(AccessActionKind::Click);
    Probe {
        focusable: true,
        ..probe(Some(node))
    }
}

impl Probe {
    fn holding(mut self, children: Vec<Probe>) -> Self {
        self.children = children
            .into_iter()
            .map(|c| Box::new(c) as Box<dyn Widget>)
            .collect();
        self
    }

    fn at(mut self, x: f64, y: f64, w: f64, h: f64) -> Self {
        self.bounds = Rect::new(x, y, w, h);
        self
    }

    fn on_action(
        mut self,
        f: impl FnMut(&mut Vec<Box<dyn Widget>>, &AccessAction, Option<u64>) -> bool + 'static,
    ) -> Self {
        self.action = Some(Box::new(f));
        self
    }
}

impl Widget for Probe {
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
    fn preview_event(&mut self, event: &Event) -> EventResult {
        let hook = match event {
            Event::FocusGained => self.on_focus_below.as_mut(),
            Event::FocusLost => self.on_blur_below.as_mut(),
            _ => None,
        };
        if let Some(f) = hook {
            f(&mut self.children);
        }
        EventResult::Ignored
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
    fn tooltip_text(&self) -> Option<&str> {
        let own = self.base.as_ref().and_then(|b| b.tooltip.as_deref());
        self.hover_tip.as_deref().or(own)
    }
    fn widget_base(&self) -> Option<&WidgetBase> {
        self.base.as_ref()
    }
    fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
        self.base.as_mut()
    }
    fn is_visible(&self) -> bool {
        self.visible.get()
    }
    fn is_enabled(&self) -> bool {
        self.enabled
    }
    fn is_focusable(&self) -> bool {
        self.focusable
    }
    fn blocks_child_interaction(&self) -> bool {
        self.blocks
    }
    fn suppresses_paint(&self) -> bool {
        self.unpainted
    }
    fn defer_paint_to_overlay(&self) -> bool {
        self.overlay
    }
    fn has_active_modal(&self) -> bool {
        self.modal
    }
    fn clip_children_rect(&self) -> Option<(f64, f64, f64, f64)> {
        let h = if self.collapsed {
            0.0
        } else {
            self.bounds.height
        };
        Some((0.0, 0.0, self.bounds.width, h))
    }
    fn text_input_value(&self) -> Option<String> {
        self.text.clone()
    }
    fn access_node(&self) -> Option<AccessNode> {
        let mut node = self.node.clone()?;
        if let Some(name) = &self.live_name {
            node.name = Some(name.borrow().clone());
        }
        let tabs = self.tabs.iter().flat_map(|tabs| tabs.borrow().clone());
        for (i, name) in tabs.enumerate() {
            let tab = AccessNode::new(AccessRole::Tab)
                .with_name(name)
                .with_selected(i == 0)
                .with_action(AccessActionKind::Click);
            let bounds = Rect::new(0.0, 0.0, 5.0, 5.0);
            node = node.with_virtual_child(AccessVirtualChild::new(i as u64, bounds, tab));
        }
        Some(node)
    }
    fn perform_access_action(&mut self, action: &AccessAction, part: Option<u64>) -> bool {
        match self.action.as_mut() {
            Some(f) => f(&mut self.children, action, part),
            None => false,
        }
    }
}

/// An app showing `children` in a root that does not describe itself.
fn app_of(children: Vec<Probe>) -> App {
    let mut app = App::new(Box::new(plain(children)));
    app.layout(VIEW);
    app
}

/// The whole tree of `app`, from a fresh start.
fn full(app: &App) -> AccessUpdate {
    AccessTree::new().update(app, "Test")
}

/// Each node as "depth role name", in reading order.
fn outline(update: &AccessUpdate) -> Vec<String> {
    fn add(update: &AccessUpdate, id: AccessNodeId, depth: usize, out: &mut Vec<String>) {
        let n = update.nodes.iter().find(|n| n.id == id).expect("known id");
        let name = n.node.name.as_deref().unwrap_or("-");
        out.push(format!("{depth} {:?} {name}", n.node.role));
        for &child in &n.children {
            add(update, child, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    add(update, update.root, 0, &mut out);
    out
}

fn named<'a>(update: &'a AccessUpdate, name: &str) -> &'a AccessSnapshotNode {
    update
        .nodes
        .iter()
        .find(|n| n.node.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no node named {name}"))
}

/// The children of the root widget.
fn root_children(app: &mut App) -> &mut Vec<Box<dyn Widget>> {
    app.root_mut().children_mut()
}

/// Replace `children` by `new` as a rebuild does, each new widget at the
/// address of the old one in its place: what an allocator handing out the
/// freed blocks again comes to, without depending on it.
fn rebuild_in_place(children: &mut Children, new: Vec<Probe>) {
    children.truncate(new.len());
    for (place, probe) in new.into_iter().enumerate() {
        match children.get_mut(place).and_then(|c| c.as_any_mut()) {
            Some(old) => *old.downcast_mut::<Probe>().expect("a probe") = probe,
            None => children.push(Box::new(probe)),
        }
    }
}

/// Focus the `n`th focusable widget as Tab does.
fn tab(app: &mut App, n: usize) {
    for _ in 0..n {
        app.on_key_down(crate::Key::Tab, crate::Modifiers::default());
    }
}
