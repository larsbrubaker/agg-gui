//! [`Page`], the widget the text tests read and edit: a text wrapped after a
//! number of characters, each 10 wide on lines 20 high.

use super::*;

/// What a [`Page`] shows; shared with the test.
pub(super) struct State {
    pub text: String,
    pub anchor: usize,
    pub caret: usize,
    /// Characters to a line.
    pub columns: usize,
    pub role: AccessRole,
    pub read_only: bool,
    pub enabled: bool,
    /// Report only these lines.
    pub part: Option<std::ops::Range<usize>>,
    pub scrolled: f64,
    /// The lines last reported, kept until [`State::set`].
    lines: Option<Rc<[AccessTextLine]>>,
    /// What it was asked to do.
    pub asked: Vec<AccessAction>,
}

impl State {
    /// Show `text` with the caret at its end.
    pub fn set(&mut self, text: &str) {
        self.text = text.to_owned();
        self.anchor = text.len();
        self.caret = text.len();
        self.lines = None;
    }

    pub fn type_at(&mut self, at: usize, typed: &str) {
        let mut text = self.text.clone();
        text.insert_str(at, typed);
        self.set(&text);
        self.anchor = at + typed.len();
        self.caret = self.anchor;
    }

    fn secret(&self) -> bool {
        self.role == AccessRole::PasswordInput
    }

    fn describe(&mut self) -> AccessNode {
        let secret = self.secret();
        let lines = self.lines.get_or_insert_with(|| {
            if secret {
                // With word starts, which core must not pass on.
                lines_of(&AccessMask::text(&self.text), self.columns, &[0, 6])
            } else {
                let words = access_word_starts(&self.text, 0..self.text.len());
                lines_of(&self.text, self.columns, &words)
            }
        });
        let shown = match &self.part {
            None => Rc::clone(lines),
            Some(part) => lines[part.clone()].into(),
        };
        let offset = |own| match secret {
            true => AccessMask::offset(&self.text, own),
            false => own,
        };
        let text = AccessText::new(shown)
            .with_selection(offset(self.anchor), offset(self.caret))
            .with_offset(0.0, self.scrolled)
            .with_partial(self.part.is_some());
        AccessNode::new(self.role)
            .with_name("page")
            .with_text(text)
            .with_read_only(self.read_only)
            .with_action(AccessActionKind::SetText)
            .with_action(AccessActionKind::SetTextSelection)
    }
}

/// `text` wrapped after `columns` characters, the first line on top at y 80.
pub(super) fn lines_of(text: &str, columns: usize, words: &[usize]) -> Rc<[AccessTextLine]> {
    let mut lines = Vec::new();
    let mut add = |range: std::ops::Range<usize>| {
        let count = text[range.clone()].chars().count();
        let bounds = Rect::new(
            5.0,
            80.0 - 20.0 * lines.len() as f64,
            10.0 * count as f64,
            20.0,
        );
        let boundaries = (0..=count).map(|at| at as f64 * 10.0).collect();
        lines.push(AccessTextLine::new(text, range, bounds, boundaries, words));
    };
    let (mut start, mut count) = (0, 0);
    for (at, c) in text.char_indices() {
        count += 1;
        if c == '\n' || count == columns {
            add(start..at + c.len_utf8());
            (start, count) = (at + c.len_utf8(), 0);
        }
    }
    if start < text.len() || text.is_empty() || text.ends_with('\n') {
        add(start..text.len());
    }
    lines.into()
}

pub(super) struct Page {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    base: WidgetBase,
    state: Rc<RefCell<State>>,
}

impl Widget for Page {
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
    fn widget_base(&self) -> Option<&WidgetBase> {
        Some(&self.base)
    }
    fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
        Some(&mut self.base)
    }
    fn is_enabled(&self) -> bool {
        self.state.borrow().enabled
    }
    fn access_node(&self) -> Option<AccessNode> {
        Some(self.state.borrow_mut().describe())
    }
    fn perform_access_action(&mut self, action: &AccessAction, _part: Option<u64>) -> bool {
        let mut state = self.state.borrow_mut();
        state.asked.push(action.clone());
        match action {
            AccessAction::SetText(text) => state.set(text),
            AccessAction::SetTextSelection { anchor, caret } => {
                let own = |offset| match state.secret() {
                    true => AccessMask::own_offset(&state.text, offset),
                    false => offset,
                };
                (state.anchor, state.caret) = (own(*anchor), own(*caret));
            }
            _ => return false,
        }
        true
    }
}

/// An app of one page and the tree a client has of it.
pub(super) struct Reader {
    pub app: App,
    pub tree: AccessTree,
    pub state: Rc<RefCell<State>>,
}

impl Reader {
    pub fn new(role: AccessRole, text: &str, columns: usize) -> Self {
        let mut state = State {
            text: String::new(),
            anchor: 0,
            caret: 0,
            columns,
            role,
            read_only: false,
            enabled: true,
            part: None,
            scrolled: 0.0,
            lines: None,
            asked: Vec::new(),
        };
        state.set(text);
        let state = Rc::new(RefCell::new(state));
        let page = Page {
            bounds: Rect::new(10.0, 0.0, 100.0, 100.0),
            children: Vec::new(),
            base: WidgetBase::new(),
            state: Rc::clone(&state),
        };
        let mut app = app_of(Vec::new());
        root_children(&mut app).push(Box::new(page));
        let mut reader = Self {
            app,
            tree: AccessTree::new(),
            state,
        };
        reader.update();
        reader
    }

    pub fn update(&mut self) -> AccessUpdate {
        self.tree.update(&self.app, "Test")
    }

    /// The page as last told.
    pub fn node(&self) -> AccessSnapshotNode {
        named(&self.tree.full().expect("updated"), "page").clone()
    }

    pub fn told(&self) -> AccessSnapshotText {
        self.node().text.expect("a text")
    }

    /// The page's runs as last told.
    pub fn runs(&self) -> Vec<AccessTextRun> {
        let runs = self.tree.full().expect("updated").runs;
        let ids: Vec<_> = runs.iter().map(|run| run.id).collect();
        assert_eq!(*ids, *self.told().runs);
        runs
    }

    pub fn values(&self) -> Vec<String> {
        let runs = self.runs();
        runs.iter().map(|run| run.text.value.clone()).collect()
    }

    /// Where the caret was told to be, as (run, character).
    pub fn caret(&self) -> (usize, usize) {
        let told = self.told();
        let (_, caret) = told.selection.expect("a caret");
        let run = told.runs.iter().position(|run| *run == caret.run);
        (run.expect("a run told of"), caret.character)
    }

    pub fn ask(&mut self, action: AccessAction) -> bool {
        let id = self.node().id;
        self.tree.perform(&mut self.app, id, &action)
    }

    /// Ask for a selection between (run id, character) pairs.
    pub fn select(&mut self, anchor: (AccessNodeId, usize), caret: (AccessNodeId, usize)) -> bool {
        let id = self.node().id;
        let place = |(run, character)| AccessTextPosition { run, character };
        self.tree
            .select_text(&mut self.app, id, place(anchor), place(caret))
    }
}
