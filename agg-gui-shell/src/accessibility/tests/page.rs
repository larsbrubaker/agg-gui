//! [`Page`], a widget that holds a text wrapped after a number of characters,
//! each 10 wide on lines 20 high, and [`Client`], the tree a platform adapter
//! keeps of it.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use accesskit::{Action, ActionData, ActionRequest, NodeId, TreeId, TreeUpdate};
use accesskit_consumer::{NodeRef, Tree};
use agg_gui::access::{
    access_word_starts, AccessAction, AccessActionKind, AccessMask, AccessNode, AccessRole,
    AccessText, AccessTextLine, AccessTree,
};
use agg_gui::{App, DrawCtx, Event, EventResult, Rect, Widget, WidgetBase};

use super::super::mapping::{asked_action, tree_update, Asked};
use super::publisher::NoChanges;
use super::VIEW;

pub(super) struct State {
    pub text: String,
    pub anchor: usize,
    pub caret: usize,
    columns: usize,
    role: AccessRole,
    pub scrolled: f64,
    lines: Rc<[AccessTextLine]>,
}

impl State {
    pub fn set(&mut self, text: String, caret: usize) {
        self.lines = if self.role == AccessRole::PasswordInput {
            lines_of(&AccessMask::text(&text), self.columns, &[])
        } else {
            let words = access_word_starts(&text, 0..text.len());
            lines_of(&text, self.columns, &words)
        };
        (self.text, self.anchor, self.caret) = (text, caret, caret);
    }
}

pub(super) fn lines_of(text: &str, columns: usize, words: &[usize]) -> Rc<[AccessTextLine]> {
    let mut lines = Vec::new();
    let mut add = |range: Range<usize>, count: usize| {
        let y = 80.0 - 20.0 * lines.len() as f64;
        let bounds = Rect::new(0.0, y, 10.0 * count as f64, 20.0);
        let boundaries = (0..=count).map(|at| at as f64 * 10.0).collect();
        lines.push(AccessTextLine::new(text, range, bounds, boundaries, words));
    };
    let (mut start, mut count) = (0, 0);
    for (at, c) in text.char_indices() {
        count += 1;
        if c == '\n' || count == columns {
            add(start..at + c.len_utf8(), count);
            (start, count) = (at + c.len_utf8(), 0);
        }
    }
    if start < text.len() || text.is_empty() || text.ends_with('\n') {
        add(start..text.len(), count);
    }
    lines.into()
}

struct Page {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    base: WidgetBase,
    state: Rc<RefCell<State>>,
}

impl Widget for Page {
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
    fn layout(&mut self, available: agg_gui::Size) -> agg_gui::Size {
        available
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
    fn widget_base(&self) -> Option<&WidgetBase> {
        Some(&self.base)
    }
    fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
        Some(&mut self.base)
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn access_node(&self) -> Option<AccessNode> {
        let state = self.state.borrow();
        let offset = |own| match state.role {
            AccessRole::PasswordInput => AccessMask::offset(&state.text, own),
            _ => own,
        };
        let text = AccessText::new(Rc::clone(&state.lines))
            .with_selection(offset(state.anchor), offset(state.caret))
            .with_offset(0.0, state.scrolled);
        Some(
            AccessNode::new(state.role)
                .with_name("page")
                .with_placeholder("Write here")
                .with_text(text)
                .with_action(AccessActionKind::SetText)
                .with_action(AccessActionKind::SetTextSelection),
        )
    }
    fn perform_access_action(&mut self, action: &AccessAction, _part: Option<u64>) -> bool {
        let mut state = self.state.borrow_mut();
        match action {
            AccessAction::SetText(text) => state.set(text.clone(), text.len()),
            AccessAction::SetTextSelection { anchor, caret } => {
                let own = |offset| match state.role {
                    AccessRole::PasswordInput => AccessMask::own_offset(&state.text, offset),
                    _ => offset,
                };
                (state.anchor, state.caret) = (own(*anchor), own(*caret));
            }
            _ => return false,
        }
        true
    }
}

/// A page and what a platform adapter knows of it.
pub(super) struct Client {
    pub app: App,
    pub ours: AccessTree,
    pub theirs: Tree,
    pub state: Rc<RefCell<State>>,
}

/// An app of one page.
pub(super) fn page(role: AccessRole, text: &str, columns: usize) -> (App, Rc<RefCell<State>>) {
    let mut state = State {
        text: String::new(),
        anchor: 0,
        caret: 0,
        columns,
        role,
        scrolled: 0.0,
        lines: Rc::new([]),
    };
    state.set(text.to_owned(), text.len());
    let state = Rc::new(RefCell::new(state));
    let mut app = App::new(Box::new(Page {
        bounds: Rect::default(),
        children: Vec::new(),
        base: WidgetBase::new(),
        state: Rc::clone(&state),
    }));
    app.layout(VIEW);
    (app, state)
}

impl Client {
    pub fn new(role: AccessRole, text: &str, columns: usize) -> Self {
        let (app, state) = page(role, text, columns);
        let mut ours = AccessTree::new();
        let first = tree_update(&ours.update(&app, "Title"), true);
        Self {
            app,
            ours,
            theirs: Tree::new(first, true),
            state,
        }
    }

    /// Tell the platform what changed; returns what was sent.
    pub fn update(&mut self) -> TreeUpdate {
        let update = tree_update(&self.ours.update(&self.app, "Title"), false);
        let sent = update.clone();
        self.theirs
            .update_and_process_changes(update, &mut NoChanges);
        sent
    }

    pub fn node(&self) -> NodeRef<'_> {
        self.theirs
            .state()
            .root()
            .children()
            .next()
            .expect("the page")
    }

    /// Everything the platform can read of the text.
    pub fn read(&self) -> String {
        self.node().document_range().text()
    }

    /// Send a request as an adapter does. Returns whether it was done.
    pub fn ask(&mut self, action: Action, data: ActionData) -> bool {
        let page = self.theirs.state().locate_node(self.node().id());
        let (target_node, _): (NodeId, TreeId) = page.expect("the page");
        let request = ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node,
            data: Some(data),
        };
        let has_text = |id| self.ours.node(id).is_some_and(|node| node.text.is_some());
        match asked_action(&request, has_text) {
            Some((id, Asked::Action(action))) => self.ours.perform(&mut self.app, id, &action),
            Some((id, Asked::Selection { anchor, caret })) => {
                self.ours.select_text(&mut self.app, id, anchor, caret)
            }
            None => false,
        }
    }
}
