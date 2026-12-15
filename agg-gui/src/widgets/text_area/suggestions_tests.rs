//! Caret suggestions in a [`TextArea`] (`suggestions.rs`): the production
//! area with a [`TextSuggestionController`] attached, driven through its
//! `on_event` with the keys, clicks and input-method events a user makes,
//! and, where focus routing and root placement matter, through a headless
//! [`App`]. The key map is shared with `TextField`, whose own tests are
//! `text_suggestion/controller_tests.rs`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use super::*;
use crate::event::{Event, MouseButton};
use crate::widget::{App, Widget};
use crate::widgets::text_suggestion::{
    TextSuggestion, TextSuggestionController, TextSuggestionList,
};
use crate::widgets::AbsoluteLayout;
use crate::{Framebuffer, GfxCtx};

mod stale_tests;

const FONT_BYTES: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(FONT_BYTES).expect("font"))
}

/// Snippets as a note app offers them: the word before the caret picks the
/// rows whose label starts with it. `fn` inserts two lines, written with a
/// Windows line ending the area turns into `'\n'`.
fn snippets(text: &str, caret: usize) -> TextSuggestionList {
    const ROWS: [(&str, &str); 4] = [
        ("apple", "apple"),
        ("apricot", "apricot"),
        ("banana", "banana"),
        ("fn", "fn name() {\r\n}"),
    ];
    let bytes = text.as_bytes();
    let mut start = caret;
    while start > 0 && bytes[start - 1].is_ascii_alphabetic() {
        start -= 1;
    }
    let word = &text[start..caret];
    if word.is_empty() {
        return TextSuggestionList::empty();
    }
    let rows = ROWS
        .iter()
        .filter(|(label, _)| label.starts_with(word))
        .map(|(label, insert)| TextSuggestion::new(*insert).with_label(*label))
        .collect();
    TextSuggestionList::new(start, caret - start, rows)
}

fn controller() -> TextSuggestionController {
    TextSuggestionController::new(snippets)
}

/// A focused, laid-out 200×100 area holding `text` (caret at its end) with
/// `ctrl` attached, after `build`.
fn area_with(
    text: &str,
    ctrl: &TextSuggestionController,
    build: impl FnOnce(TextArea) -> TextArea,
) -> TextArea {
    crate::widget::set_current_viewport(Size::new(800.0, 600.0));
    let mut ta = build(
        TextArea::new(font())
            .with_text(text)
            .with_text_suggestions(ctrl.clone()),
    );
    ta.set_bounds(Rect::new(0.0, 0.0, 200.0, 100.0));
    ta.layout(Size::new(200.0, 100.0));
    ta.on_event(&Event::FocusGained);
    ta
}

fn area(text: &str, ctrl: &TextSuggestionController) -> TextArea {
    area_with(text, ctrl, |ta| ta)
}

fn none() -> Modifiers {
    Modifiers::default()
}

fn ctrl_mod() -> Modifiers {
    Modifiers {
        ctrl: true,
        ..Modifiers::default()
    }
}

fn shift_mod() -> Modifiers {
    Modifiers {
        shift: true,
        ..Modifiers::default()
    }
}

fn key_with(ta: &mut TextArea, key: Key, modifiers: Modifiers) -> EventResult {
    let r = ta.on_event(&Event::KeyDown { key, modifiers });
    ta.layout(Size::new(200.0, 100.0));
    r
}

fn key(ta: &mut TextArea, key: Key) -> EventResult {
    key_with(ta, key, none())
}

fn type_str(ta: &mut TextArea, s: &str) {
    for c in s.chars() {
        key(ta, Key::Char(c));
    }
}

#[test]
fn typing_a_word_opens_the_list_with_its_matches() {
    let c = controller();
    let mut ta = area("", &c);
    type_str(&mut ta, "ap");
    assert!(c.is_open());
    assert_eq!(c.labels(), ["apple", "apricot"]);
    type_str(&mut ta, "r");
    assert_eq!(c.labels(), ["apricot"], "each typed letter refilters");
    key(&mut ta, Key::Backspace);
    assert_eq!(c.labels(), ["apple", "apricot"], "Backspace refilters too");
    type_str(&mut ta, "x");
    assert!(!c.is_open(), "no matches closes the list");
}

#[test]
fn tab_accepts_and_replaces_only_the_typed_word() {
    let c = controller();
    let changes = Rc::new(RefCell::new(Vec::<String>::new()));
    let seen = Rc::clone(&changes);
    let mut ta = area_with("one\nx ", &c, |ta| {
        ta.on_change(move |t| seen.borrow_mut().push(t.to_string()))
    });
    type_str(&mut ta, "ap");
    assert!(key(&mut ta, Key::Tab).is_consumed());
    assert_eq!(ta.text(), "one\nx apple");
    assert_eq!(ta.cursor(), ta.text().len(), "the caret follows the insert");
    assert_eq!(ta.selection(), None);
    assert!(!c.is_open(), "accepting closes the list");
    assert_eq!(
        changes.borrow().last().map(String::as_str),
        Some("one\nx apple")
    );
}

#[test]
fn undo_after_accepting_restores_the_typed_word_and_caret() {
    let c = controller();
    let mut ta = area("x ", &c);
    type_str(&mut ta, "ap");
    key(&mut ta, Key::Tab);
    assert_eq!(ta.text(), "x apple");
    key_with(&mut ta, Key::Char('z'), ctrl_mod());
    assert_eq!(ta.text(), "x ap", "one undo step takes the accept back");
    assert_eq!(ta.cursor(), 4);
    assert_eq!(ta.selection(), None);
    key_with(&mut ta, Key::Char('z'), ctrl_mod());
    assert_eq!(ta.text(), "x ", "the typing is a step of its own");
}

#[test]
fn escape_closes_without_editing_and_the_next_tab_indents() {
    let c = controller();
    let mut ta = area("", &c);
    type_str(&mut ta, "ap");
    assert!(
        key(&mut ta, Key::Escape).is_consumed(),
        "Escape is the list's"
    );
    assert!(!c.is_open());
    assert_eq!(ta.text(), "ap");
    key(&mut ta, Key::Tab);
    assert_eq!(ta.text(), "ap    ", "with the list closed Tab indents");
}

#[test]
fn enter_accepts_by_default() {
    let c = controller();
    assert!(c.accepts_on_enter());
    let mut ta = area("", &c);
    type_str(&mut ta, "ba");
    key(&mut ta, Key::Enter);
    assert_eq!(ta.text(), "banana");
    assert!(!c.is_open());
}

#[test]
fn enter_without_accept_on_enter_closes_and_starts_a_new_line() {
    let c = controller().with_accept_on_enter(false);
    let mut ta = area("", &c);
    type_str(&mut ta, "ba");
    assert!(c.is_open());
    assert!(key(&mut ta, Key::Enter).is_consumed());
    assert_eq!(ta.text(), "ba\n");
    assert!(!c.is_open());
    // Tab still accepts.
    type_str(&mut ta, "ap");
    key(&mut ta, Key::Tab);
    assert_eq!(ta.text(), "ba\napple");
}

#[test]
fn down_and_up_move_the_highlight_over_several_rows() {
    let c = controller();
    let mut ta = area("first\n", &c);
    type_str(&mut ta, "ap");
    let caret = ta.cursor();
    key(&mut ta, Key::ArrowDown);
    assert_eq!(c.highlight_index(), 1);
    assert_eq!(ta.cursor(), caret, "the caret stays on its line");
    key(&mut ta, Key::ArrowUp);
    key(&mut ta, Key::ArrowUp);
    assert_eq!(c.highlight_index(), 1, "Up past the first row wraps");
    key(&mut ta, Key::Tab);
    assert_eq!(ta.text(), "first\napricot");
}

#[test]
fn up_with_a_single_row_closes_the_list_and_moves_the_caret() {
    let c = controller();
    let mut ta = area("first\n", &c);
    type_str(&mut ta, "ba");
    assert_eq!(c.labels(), ["banana"]);
    key(&mut ta, Key::ArrowUp);
    assert!(!c.is_open());
    assert!(
        ta.cursor() <= 5,
        "the caret went up a line: {}",
        ta.cursor()
    );
    key(&mut ta, Key::ArrowDown);
    assert_eq!(ta.text(), "first\nba");
    assert!(ta.cursor() > 5, "and Down brings it back");
}

#[test]
fn moving_the_caret_away_closes_the_list() {
    let c = controller();
    let mut ta = area("", &c);
    type_str(&mut ta, "ap");
    key(&mut ta, Key::ArrowLeft);
    assert!(!c.is_open(), "Left closes");
    type_str(&mut ta, "p");
    assert!(c.is_open());
    key(&mut ta, Key::Home);
    assert!(!c.is_open(), "Home closes");
    key(&mut ta, Key::End);
    type_str(&mut ta, "l");
    assert_eq!(ta.text(), "appl");
    assert!(c.is_open());
    ta.on_event(&Event::MouseDown {
        pos: Point::new(150.0, 20.0),
        button: MouseButton::Left,
        modifiers: none(),
    });
    assert!(!c.is_open(), "a click in the text closes");
}

#[test]
fn focus_loss_scrolling_and_read_only_close_the_list() {
    let c = controller();
    let mut ta = area("", &c);
    type_str(&mut ta, "ap");
    ta.on_event(&Event::FocusLost);
    assert!(!c.is_open(), "losing focus closes");

    ta.on_event(&Event::FocusGained);
    type_str(&mut ta, "p");
    assert!(c.is_open());
    ta.on_ancestor_scrolled();
    assert!(!c.is_open(), "a scroll above the area closes");

    type_str(&mut ta, "l");
    assert!(c.is_open());
    ta.set_read_only(true);
    assert!(!c.is_open(), "turning read-only closes");
}

#[test]
fn a_wheel_scroll_of_the_area_closes_the_list() {
    let c = controller();
    let long = "line\n".repeat(40);
    let mut ta = area(&long, &c);
    type_str(&mut ta, "ap");
    assert!(c.is_open());
    let r = ta.on_event(&Event::MouseWheel {
        pos: Point::new(100.0, 50.0),
        delta_x: 0.0,
        delta_y: 1.0,
        modifiers: none(),
    });
    assert!(r.is_consumed(), "the area scrolled");
    assert!(!c.is_open());
}

#[test]
fn a_read_only_area_never_opens_the_list() {
    let c = controller();
    let mut ta = area_with("ap", &c, |ta| ta.with_read_only(true));
    key_with(&mut ta, Key::Char(' '), ctrl_mod());
    assert!(!c.is_open(), "Ctrl+Space asks nothing");
    type_str(&mut ta, "r");
    assert!(!c.is_open(), "typing asks nothing");
    assert!(c.labels().is_empty());
}

#[test]
fn a_selection_keeps_the_list_closed() {
    let c = controller();
    let mut ta = area("ap", &c);
    key_with(&mut ta, Key::ArrowLeft, shift_mod());
    assert_eq!(ta.selection(), Some((1, 2)));
    key_with(&mut ta, Key::Char(' '), ctrl_mod());
    assert!(!c.is_open());
    assert_eq!(ta.text(), "ap", "Ctrl+Space types no space");
    // With nothing selected Ctrl+Space asks at the caret.
    key(&mut ta, Key::End);
    key_with(&mut ta, Key::Char(' '), ctrl_mod());
    assert_eq!(c.labels(), ["apple", "apricot"]);
}

#[test]
fn an_input_method_composition_keeps_the_list_closed() {
    let c = controller();
    let mut ta = area("", &c);
    ta.on_event(&Event::ImePreedit {
        text: "ap".into(),
        cursor: Some((2, 2)),
    });
    assert!(!c.is_open());
    key_with(&mut ta, Key::Char(' '), ctrl_mod());
    assert!(!c.is_open(), "no list over a composition");
    // A composition starting while the list shows closes it.
    ta.on_event(&Event::ImePreedit {
        text: String::new(),
        cursor: None,
    });
    type_str(&mut ta, "ap");
    assert!(c.is_open());
    ta.on_event(&Event::ImePreedit {
        text: "x".into(),
        cursor: Some((1, 1)),
    });
    assert!(!c.is_open());
    ta.on_event(&Event::TextInput { text: "x".into() });
    assert!(!c.is_open(), "the committed \"apx\" matches nothing");
    assert_eq!(ta.text(), "apx");
}

#[test]
fn a_multi_line_insert_is_one_step_with_normalised_line_ends() {
    let c = controller();
    let mut ta = area("", &c);
    type_str(&mut ta, "fn");
    key(&mut ta, Key::Tab);
    assert_eq!(ta.text(), "fn name() {\n}");
    assert_eq!(ta.cursor(), ta.text().len());
    key_with(&mut ta, Key::Char('z'), ctrl_mod());
    assert_eq!(ta.text(), "fn");
}

#[test]
fn a_text_filter_that_would_change_the_insert_keeps_the_text() {
    let c = controller();
    let mut ta = area_with("", &c, |ta| {
        ta.with_text_filter(|_, after| after.len() <= 4)
    });
    type_str(&mut ta, "ap");
    key(&mut ta, Key::Tab);
    assert_eq!(ta.text(), "ap", "a cut-short accept would not be the row");
    assert_eq!(ta.cursor(), 2);
    assert_eq!(ta.selection(), None);
    assert!(!c.is_open());
}

#[test]
fn without_a_controller_tab_enter_and_escape_are_unchanged() {
    crate::widget::set_current_viewport(Size::new(800.0, 600.0));
    let mut ta = TextArea::new(font()).with_text("ap");
    ta.set_bounds(Rect::new(0.0, 0.0, 200.0, 100.0));
    ta.layout(Size::new(200.0, 100.0));
    ta.on_event(&Event::FocusGained);
    assert!(ta.text_suggestions().is_none());
    key(&mut ta, Key::Tab);
    assert_eq!(ta.text(), "ap    ");
    key(&mut ta, Key::Enter);
    assert_eq!(ta.text(), "ap    \n");
    assert_eq!(key(&mut ta, Key::Escape), EventResult::Ignored);
}

// ── Placement and the mouse, through an App ──────────────────────────────

/// The area at (50, 120) in a 400×300 window, 200×120, focused by a click.
struct Harness {
    app: App,
    controller: TextSuggestionController,
}

const ORIGIN: Point = Point::new(50.0, 120.0);
const WINDOW: Size = Size::new(400.0, 300.0);

impl Harness {
    fn new(text: &str, build: impl FnOnce(TextArea) -> TextArea) -> Self {
        let controller = controller();
        let ta = build(
            TextArea::new(font())
                .with_text(text)
                .with_text_suggestions(controller.clone())
                .with_max_size(Size::new(200.0, 120.0)),
        );
        let root = AbsoluteLayout::new().add(Box::new(ta.with_origin(ORIGIN.x, ORIGIN.y)));
        let mut h = Self {
            app: App::new(Box::new(root)),
            controller,
        };
        h.frame();
        h.click(Point::new(ORIGIN.x + 190.0, ORIGIN.y + 5.0));
        assert_eq!(h.app.focused_path(), Some([0].as_slice()));
        h
    }

    fn frame(&mut self) {
        self.app.layout(WINDOW);
        let mut fb = Framebuffer::new(WINDOW.width as u32, WINDOW.height as u32);
        let mut ctx = GfxCtx::new(&mut fb);
        self.app.paint(&mut ctx);
    }

    fn click(&mut self, root: Point) {
        let y = WINDOW.height - root.y;
        self.app
            .on_mouse_down(root.x, y, MouseButton::Left, Modifiers::default());
        self.app
            .on_mouse_up(root.x, y, MouseButton::Left, Modifiers::default());
        self.frame();
    }

    fn type_str(&mut self, s: &str) {
        for c in s.chars() {
            self.app.on_key_down(Key::Char(c), Modifiers::default());
            self.frame();
        }
    }

    fn area(&self) -> &TextArea {
        self.app.root().children()[0]
            .as_any()
            .and_then(|a| a.downcast_ref::<TextArea>())
            .expect("the area")
    }

    /// The bottom-left of the line where the list's span starts, in root
    /// coordinates.
    fn replace_line_bottom(&self) -> Point {
        let ta = self.area();
        let b = ta.bounds();
        let p = ta.pos_for_cursor(self.controller.suggestions().replace_start);
        Point::new(b.x + p.x, b.y + p.y)
    }
}

#[test]
fn the_list_hangs_below_the_caret_line_and_follows_it_down() {
    let mut h = Harness::new("", |ta| ta);
    h.type_str("ap");
    let bounds = h.controller.popup_bounds().expect("the list shows");
    let line = h.replace_line_bottom();
    assert!(
        (bounds.top() - (line.y - 2.0)).abs() < 0.5,
        "top {} hangs just below the line's bottom {}",
        bounds.top(),
        line.y
    );
    assert!((bounds.x - line.x).abs() < 0.5, "left at the word's start");

    let mut h = Harness::new("one\ntwo\n", |ta| ta);
    h.type_str("ap");
    let lower = h.controller.popup_bounds().expect("the list shows");
    assert!(
        lower.top() < bounds.top() - 20.0,
        "a later line hangs the list lower: {} vs {}",
        lower.top(),
        bounds.top()
    );
    let line = h.replace_line_bottom();
    assert!((lower.top() - (line.y - 2.0)).abs() < 0.5);
}

#[test]
fn the_list_follows_a_scrolled_and_unwrapped_caret() {
    let long = format!("{}\n{}", "line\n".repeat(30), "w".repeat(80));
    let mut h = Harness::new(&long, |ta| ta.with_word_wrap(false));
    h.type_str(" ap");
    let ta = h.area();
    assert!(
        ta.scroll_offset() > 0.0,
        "the caret's line is scrolled into view"
    );
    let bounds = h.controller.popup_bounds().expect("the list shows");
    let line = h.replace_line_bottom();
    assert!(
        line.x > ORIGIN.x && line.x < ORIGIN.x + 200.0,
        "scrolled sideways to the caret: {}",
        line.x
    );
    assert!(
        line.y >= ORIGIN.y && line.y < ORIGIN.y + 120.0,
        "scrolled down to the caret: {}",
        line.y
    );
    assert!((bounds.x - line.x).abs() < 0.5, "left at the word's start");
    assert!(
        (bounds.top() - (line.y - 2.0)).abs() < 0.5,
        "top {} hangs just below the line's bottom {}",
        bounds.top(),
        line.y
    );
}

#[test]
fn clicking_a_row_accepts_it_and_the_area_keeps_focus() {
    let mut h = Harness::new("", |ta| ta);
    h.type_str("ap");
    let row = h.controller.row_bounds(1).expect("row in view");
    let center = Point::new(row.x + row.width / 2.0, row.y + row.height / 2.0);
    h.click(center);
    assert_eq!(h.area().text(), "apricot");
    assert!(!h.controller.is_open());
    assert_eq!(h.app.focused_path(), Some([0].as_slice()));
}
