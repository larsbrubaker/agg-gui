//! Where the rich Markdown editor's caret suggestion list hangs
//! (`editor_suggestions.rs`), Rust-only: through an `App`, the editor placed
//! in a window and focused by a click, the list's top just below the caret
//! line of the word it completes, also once the view has scrolled; a click on
//! a row accepts it and keeps the focus, unless the document changed under
//! the list since it was asked, when the click accepts nothing and the next
//! frame closes the list.  The provider is the one of
//! `rust_only_text_suggestions_tests.rs`.

use agg_gui::event::{Key, Modifiers, MouseButton};
use agg_gui::geometry::Point;
use agg_gui::widget::App;
use agg_gui::widgets::markdown_editing::caret_navigator::caret_bounds;
use agg_gui::widgets::markdown_editing::{DocPosition, RichMarkdownEditWidget, RichSelection};
use agg_gui::widgets::TextSuggestionController;
use agg_gui::{DrawCtx, Event, EventResult, Framebuffer, GfxCtx, Rect, Size, Widget};

use super::rich_markdown_edit_widget_tests::fonts;
use super::rust_only_text_suggestions_tests::controller;

const ORIGIN: Point = Point::new(40.0, 60.0);
const WINDOW: Size = Size::new(500.0, 400.0);

const EDITOR: Size = Size::new(300.0, 200.0);

/// The window's root: the editor, laid out at [`EDITOR`]'s size at [`ORIGIN`].
struct Root {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
}

impl Widget for Root {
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
        for child in &mut self.children {
            child.layout(EDITOR);
            child.set_bounds(Rect::new(ORIGIN.x, ORIGIN.y, EDITOR.width, EDITOR.height));
        }
        available
    }
    fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }
}

/// The editor at [`ORIGIN`], [`EDITOR`] in size, in a [`WINDOW`]-sized app.
struct Harness {
    app: App,
    controller: TextSuggestionController,
}

impl Harness {
    fn new(markdown: &str) -> Self {
        let (controller, _) = controller();
        let mut editor =
            RichMarkdownEditWidget::new(fonts(), None).with_text_suggestions(controller.clone());
        editor.set_use_mac_key_bindings(false);
        editor.set_markdown(markdown).unwrap();
        let root = Root {
            bounds: Rect::default(),
            children: vec![Box::new(editor)],
        };
        let mut h = Self {
            app: App::new(Box::new(root)),
            controller,
        };
        h.frame();
        h.click(Point::new(ORIGIN.x + 100.0, ORIGIN.y + 190.0));
        assert_eq!(h.app.focused_path(), Some([0].as_slice()));
        h
    }

    fn frame(&mut self) {
        self.app.layout(WINDOW);
        let mut fb = Framebuffer::new(WINDOW.width as u32, WINDOW.height as u32);
        let mut ctx = GfxCtx::new(&mut fb);
        self.app.paint(&mut ctx);
    }

    /// A click at `root` (Y-up root coordinates).
    fn click(&mut self, root: Point) {
        let y = WINDOW.height - root.y;
        self.app
            .on_mouse_down(root.x, y, MouseButton::Left, Modifiers::default());
        self.app
            .on_mouse_up(root.x, y, MouseButton::Left, Modifiers::default());
        self.frame();
    }

    fn key(&mut self, key: Key) {
        self.app.on_key_down(key, Modifiers::default());
        self.frame();
    }

    fn type_str(&mut self, s: &str) {
        for c in s.chars() {
            self.key(Key::Char(c));
        }
    }

    fn editor(&self) -> &RichMarkdownEditWidget {
        self.app.root().children()[0]
            .as_any()
            .and_then(|a| a.downcast_ref::<RichMarkdownEditWidget>())
            .expect("the editor")
    }

    fn editor_mut(&mut self) -> &mut RichMarkdownEditWidget {
        self.app.root_mut().children_mut()[0]
            .as_any_mut()
            .and_then(|a| a.downcast_mut::<RichMarkdownEditWidget>())
            .expect("the editor")
    }

    /// The caret box at `position` in root coordinates: its bottom-left
    /// corner and its top.
    fn caret_line(&self, position: DocPosition) -> (Point, f64) {
        let editor = self.editor();
        let state = editor.state();
        let caret = caret_bounds(state.view(), state.document(), position, false)
            .unwrap()
            .expect("a laid-out caret");
        let local = editor.view_to_editor(Point::new(caret.x, caret.y));
        let b = editor.bounds();
        let bottom = Point::new(b.x + local.x, b.y + local.y);
        (bottom, bottom.y + caret.height)
    }
}

#[test]
fn the_list_hangs_below_the_words_line() {
    let mut h = Harness::new("First line\n\nSecond  line\n");
    h.editor_mut()
        .select(RichSelection::at(DocPosition::new(1, 7)));
    h.type_str("ap");
    let bounds = h.controller.popup_bounds().expect("the list shows");
    let (line, _) = h.caret_line(DocPosition::new(1, 7));
    assert!(
        (bounds.top() - (line.y - 2.0)).abs() < 0.5,
        "top {} hangs just below the line's bottom {}",
        bounds.top(),
        line.y
    );
    assert!((bounds.x - line.x).abs() < 0.5, "left at the word's start");

    let (first, _) = h.caret_line(DocPosition::new(0, 0));
    assert!(line.y < first.y, "the second block is lower than the first");
}

#[test]
fn the_list_follows_a_scrolled_view() {
    let long = format!("{}Last  word\n", "Filler paragraph.\n\n".repeat(30));
    let mut h = Harness::new(&long);
    let last = h.editor().document().blocks.len() - 1;
    h.editor_mut()
        .select(RichSelection::at(DocPosition::new(last, 5)));
    h.type_str("ap");
    assert!(
        h.editor().scroll_offset_from_top() > 0.0,
        "the caret's block is scrolled into view"
    );
    let bounds = h.controller.popup_bounds().expect("the list shows");
    let (line, line_top) = h.caret_line(DocPosition::new(last, 5));
    assert!(
        line.y >= ORIGIN.y && line.y < ORIGIN.y + 200.0,
        "the caret line is in view: {}",
        line.y
    );
    // Near the window's bottom there may be no room below: then the list
    // sits above the line instead.
    let below = (bounds.top() - (line.y - 2.0)).abs() < 0.5;
    let above = (bounds.y - (line_top + 2.0)).abs() < 0.5;
    assert!(below || above, "list {bounds:?} at the line {line:?}");
    assert!((bounds.x - line.x).abs() < 0.5, "left at the word's start");
}

#[test]
fn clicking_a_row_accepts_it_and_the_editor_keeps_focus() {
    let mut h = Harness::new("Say  now\n");
    h.editor_mut()
        .select(RichSelection::at(DocPosition::new(0, 4)));
    h.type_str("ap");
    let row = h.controller.row_bounds(1).expect("row in view");
    h.click(Point::new(
        row.x + row.width / 2.0,
        row.y + row.height / 2.0,
    ));
    assert_eq!(h.editor().markdown(), "Say apricot now\n");
    assert!(!h.controller.is_open());
    assert_eq!(h.app.focused_path(), Some([0].as_slice()));
}

/// "zz" typed at the start of the paragraph through the editor's state, the
/// caret put back after the word: the list's span now covers other text.
fn edit_under_the_list(h: &mut Harness) {
    let editor = h.editor_mut();
    editor.select(RichSelection::at(DocPosition::new(0, 0)));
    editor.state_mut().type_text("zz").unwrap();
    editor.select(RichSelection::at(DocPosition::new(0, 6)));
}

#[test]
fn a_frame_after_the_document_changed_under_the_list_closes_it() {
    let mut h = Harness::new("Say  now\n");
    h.editor_mut()
        .select(RichSelection::at(DocPosition::new(0, 4)));
    h.type_str("ap");
    assert!(
        h.controller.is_open(),
        "the list survives the editor's frames"
    );
    edit_under_the_list(&mut h);
    h.frame();
    assert!(!h.controller.is_open());
    assert_eq!(h.editor().markdown(), "zzSay ap now\n");
}

#[test]
fn clicking_a_row_after_the_document_changed_accepts_nothing() {
    let mut h = Harness::new("Say  now\n");
    h.editor_mut()
        .select(RichSelection::at(DocPosition::new(0, 4)));
    h.type_str("ap");
    let row = h.controller.row_bounds(0).expect("row in view");
    edit_under_the_list(&mut h);
    h.click(Point::new(
        row.x + row.width / 2.0,
        row.y + row.height / 2.0,
    ));
    assert_eq!(h.editor().markdown(), "zzSay ap now\n");
    assert!(!h.controller.is_open());
}
