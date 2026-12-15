//! Caret suggestions in the rich Markdown editor (`editor_suggestions.rs`,
//! `suggestion_text.rs`), Rust-only: a `TextSuggestionController` attached to
//! a `RichMarkdownEditWidget` opens on typing, takes Tab (before list indent,
//! table cell moves and code indent), Enter per `accept_on_enter`, Escape and
//! Up/Down, and an accepted row replaces only the typed word as one undo
//! step, keeping the word's formatting and every other block's source bytes.
//! Driven through the widget's own `on_event`, focused, on Windows key
//! bindings; the list's placement through an `App` is
//! `rust_only_text_suggestions_placement_tests.rs`.

use std::cell::RefCell;
use std::rc::Rc;

use agg_gui::event::{Event, EventResult, Key, Modifiers};
use agg_gui::widgets::markdown_editing::{
    DocPosition, RichBlockKind, RichInlineContent, RichMarkdownEditWidget, RichSelection,
    SUGGESTION_ATOM_CHAR,
};
use agg_gui::widgets::{TextSuggestion, TextSuggestionController, TextSuggestionList};
use agg_gui::{Rect, Size, Widget};

use super::rich_markdown_edit_widget_tests::fonts;

/// Every question the provider was asked: (text, caret).
pub(crate) type Seen = Rc<RefCell<Vec<(String, usize)>>>;

/// The rows for a word: two for `ap`, one each for `cu`, `br` and `tw`.
fn rows(word: &str) -> Vec<TextSuggestion> {
    let all = [
        TextSuggestion::new("apple"),
        TextSuggestion::new("apricot"),
        TextSuggestion::new("12/14/26").with_label("curdate"),
        TextSuggestion::new("[]")
            .with_label("brk")
            .with_caret_offset(1),
        TextSuggestion::new("first\nsecond").with_label("twol"),
    ];
    all.into_iter()
        .filter(|s| s.label.starts_with(word))
        .collect()
}

/// The word of letters and digits before the caret, offered when it is two
/// characters or more.
pub(crate) fn snippets(text: &str, caret: usize) -> TextSuggestionList {
    let start = text[..caret]
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_alphanumeric())
        .last()
        .map_or(caret, |(i, _)| i);
    let word = &text[start..caret];
    if word.chars().count() < 2 {
        return TextSuggestionList::empty();
    }
    TextSuggestionList::new(start, caret - start, rows(word))
}

/// A controller over [`snippets`] recording what it is asked.
pub(crate) fn controller() -> (TextSuggestionController, Seen) {
    let seen: Seen = Rc::default();
    let record = Rc::clone(&seen);
    let controller = TextSuggestionController::new(move |text: &str, caret: usize| {
        record.borrow_mut().push((text.to_string(), caret));
        snippets(text, caret)
    });
    (controller, seen)
}

/// A focused 400×300 editor over `markdown` with `controller` attached (none
/// when `None`) and the caret at `caret`.
fn editor_with(
    markdown: &str,
    caret: DocPosition,
    controller: Option<&TextSuggestionController>,
) -> RichMarkdownEditWidget {
    agg_gui::widget::set_current_viewport(Size::new(400.0, 300.0));
    let mut editor = RichMarkdownEditWidget::new(fonts(), None);
    if let Some(controller) = controller {
        editor = editor.with_text_suggestions(controller.clone());
    }
    editor.set_use_mac_key_bindings(false);
    editor.set_markdown(markdown).unwrap();
    editor.layout(Size::new(400.0, 300.0));
    editor.set_bounds(Rect::new(0.0, 0.0, 400.0, 300.0));
    editor.on_event(&Event::FocusGained);
    editor.select(RichSelection::at(caret));
    editor
}

fn editor(
    markdown: &str,
    caret: DocPosition,
    controller: &TextSuggestionController,
) -> RichMarkdownEditWidget {
    editor_with(markdown, caret, Some(controller))
}

fn at(block: usize, offset: usize) -> DocPosition {
    DocPosition::new(block, offset)
}

fn key_with(editor: &mut RichMarkdownEditWidget, key: Key, modifiers: Modifiers) -> EventResult {
    editor.on_event(&Event::KeyDown { key, modifiers })
}

fn key(editor: &mut RichMarkdownEditWidget, key: Key) -> EventResult {
    key_with(editor, key, Modifiers::default())
}

fn ctrl() -> Modifiers {
    Modifiers {
        ctrl: true,
        ..Modifiers::default()
    }
}

fn type_str(editor: &mut RichMarkdownEditWidget, text: &str) {
    for c in text.chars() {
        key(editor, Key::Char(c));
    }
}

/// Block `index`'s text as the user sees it (a cell's for a table cell
/// position), hard breaks as line breaks.
fn block_text(editor: &RichMarkdownEditWidget, index: usize) -> String {
    let block = &editor.document().blocks[index];
    if block.kind == RichBlockKind::CodeBlock {
        return block.code_text.clone();
    }
    block
        .inlines
        .iter()
        .map(|inline| match &inline.content {
            RichInlineContent::Run(run) => run.text.clone(),
            RichInlineContent::Atom(_) => "\n".to_string(),
        })
        .collect()
}

fn caret(editor: &RichMarkdownEditWidget) -> DocPosition {
    editor.selection().caret
}

// ─── Opening and what the provider sees ─────────────────────────────────────

#[test]
fn typing_a_word_opens_the_list_with_its_matches() {
    let (c, _) = controller();
    let mut e = editor("Say  now\n", at(0, 4), &c);
    type_str(&mut e, "a");
    assert!(!c.is_open(), "one letter matches nothing");
    type_str(&mut e, "p");
    assert!(c.is_open());
    assert_eq!(c.labels(), ["apple", "apricot"]);
    type_str(&mut e, "r");
    assert_eq!(c.labels(), ["apricot"], "each character refilters");
}

#[test]
fn the_provider_sees_the_blocks_plain_text_without_markdown() {
    let (c, seen) = controller();
    let mut e = editor("Some **a  b** text\n", at(0, 7), &c);
    type_str(&mut e, "cu");
    let last = seen.borrow().last().cloned();
    assert_eq!(last, Some(("Some a cu b text".to_string(), 9)));
}

#[test]
fn hard_breaks_are_line_breaks_and_other_atoms_one_character() {
    let (c, seen) = controller();
    let markdown = "one\\\ntwo ![i](p.png)  x\n";
    // "one", the break, "two ", the image, then the caret between the spaces.
    let mut e = editor(markdown, at(0, 10), &c);
    type_str(&mut e, "cu");
    let expected = format!("one\ntwo {SUGGESTION_ATOM_CHAR} cu x");
    let caret = expected.find(" x").unwrap();
    assert_eq!(seen.borrow().last().cloned(), Some((expected, caret)));
    assert!(c.is_open());
}

#[test]
fn in_a_code_block_the_provider_sees_the_carets_line() {
    let (c, seen) = controller();
    let mut e = editor("```\nfirst line\nlet  x\nlast\n```\n", at(0, 15), &c);
    type_str(&mut e, "cu");
    assert_eq!(
        seen.borrow().last().cloned(),
        Some(("let cu x".to_string(), 6))
    );
    key(&mut e, Key::Tab);
    assert_eq!(block_text(&e, 0), "first line\nlet 12/14/26 x\nlast");
    assert_eq!(e.markdown(), "```\nfirst line\nlet 12/14/26 x\nlast\n```\n");
}

#[test]
fn ctrl_space_asks_on_demand() {
    let (c, _) = controller();
    let mut e = editor("Say ap now\n", at(0, 6), &c);
    assert!(!c.is_open());
    assert_eq!(
        key_with(&mut e, Key::Char(' '), ctrl()),
        EventResult::Consumed
    );
    assert_eq!(c.labels(), ["apple", "apricot"]);
    assert_eq!(e.markdown(), "Say ap now\n", "Ctrl+Space types nothing");
}

// ─── Accepting ───────────────────────────────────────────────────────────────

#[test]
fn tab_replaces_only_the_typed_word_in_a_paragraph() {
    let (c, _) = controller();
    let mut e = editor("Say  now\n", at(0, 4), &c);
    type_str(&mut e, "cu");
    assert_eq!(key(&mut e, Key::Tab), EventResult::Consumed);
    assert!(!c.is_open(), "accepting closes the list");
    assert_eq!(e.markdown(), "Say 12/14/26 now\n");
    assert_eq!(caret(&e), at(0, 12), "the caret after the insert");
}

#[test]
fn one_undo_takes_the_accept_back_to_the_typed_word() {
    let (c, _) = controller();
    let mut e = editor("Say  now\n", at(0, 4), &c);
    type_str(&mut e, "cu");
    key(&mut e, Key::Tab);
    key_with(&mut e, Key::Char('z'), ctrl());
    assert_eq!(block_text(&e, 0), "Say cu now");
    assert_eq!(caret(&e), at(0, 6));
    key_with(&mut e, Key::Char('z'), ctrl());
    assert_eq!(e.markdown(), "Say  now\n", "the typing was its own step");
}

#[test]
fn inside_bold_and_italic_the_insert_keeps_the_words_style() {
    let (c, _) = controller();
    let mut e = editor("Some **a  b** text\n", at(0, 7), &c);
    type_str(&mut e, "cu");
    key(&mut e, Key::Tab);
    assert_eq!(e.markdown(), "Some **a 12/14/26 b** text\n");

    let (c, _) = controller();
    let mut e = editor("Some *a  b* text\n", at(0, 7), &c);
    type_str(&mut e, "cu");
    key(&mut e, Key::Tab);
    assert_eq!(e.markdown(), "Some *a 12/14/26 b* text\n");
}

#[test]
fn in_a_list_item_tab_accepts_while_open_and_indents_once_closed() {
    let (c, _) = controller();
    let mut e = editor("- one\n- say  now\n", at(1, 4), &c);
    type_str(&mut e, "cu");
    key(&mut e, Key::Tab);
    assert_eq!(e.markdown(), "- one\n- say 12/14/26 now\n");
    let depth = |e: &RichMarkdownEditWidget| e.document().blocks[1].list.as_ref().map(|l| l.depth);
    assert_eq!(depth(&e), Some(0), "Tab accepted rather than indenting");

    type_str(&mut e, " cu");
    assert!(c.is_open());
    assert_eq!(key(&mut e, Key::Escape), EventResult::Consumed);
    key(&mut e, Key::Tab);
    assert_eq!(depth(&e), Some(1), "with the list closed Tab indents");
}

#[test]
fn in_a_heading() {
    let (c, _) = controller();
    let mut e = editor("# Head  line\n\nBody\n", at(0, 5), &c);
    type_str(&mut e, "cu");
    key(&mut e, Key::Tab);
    assert_eq!(e.markdown(), "# Head 12/14/26 line\n\nBody\n");
}

#[test]
fn in_a_table_cell_tab_accepts_instead_of_moving_to_the_next_cell() {
    let (c, seen) = controller();
    let markdown = "| a | b |\n| --- | --- |\n| x  y | z |\n";
    let mut e = editor(markdown, DocPosition::in_cell(0, 2, 1, 0), &c);
    type_str(&mut e, "cu");
    assert_eq!(
        seen.borrow().last().cloned(),
        Some(("x cu y".to_string(), 4))
    );
    key(&mut e, Key::Tab);
    let cell = &e.document().blocks[0].table_rows[1][0];
    let text: String = cell.inlines.iter().filter_map(|i| i.text()).collect();
    assert_eq!(text, "x 12/14/26 y");
    assert_eq!(
        caret(&e),
        DocPosition::in_cell(0, 10, 1, 0),
        "still in the cell"
    );
    assert!(e.markdown().contains("x 12/14/26 y"), "{}", e.markdown());
}

#[test]
fn the_rows_caret_offset_places_the_caret_inside_the_insert() {
    let (c, _) = controller();
    let mut e = editor("Say  now\n", at(0, 4), &c);
    type_str(&mut e, "br");
    key(&mut e, Key::Tab);
    assert_eq!(block_text(&e, 0), "Say [] now");
    assert_eq!(caret(&e), at(0, 5), "between the brackets");
    type_str(&mut e, "x");
    assert_eq!(block_text(&e, 0), "Say [x] now");
}

#[test]
fn a_multi_line_insert_goes_in_as_pasted_lines_in_one_step() {
    let (c, _) = controller();
    let mut e = editor("Say  now\n\nNext\n", at(0, 4), &c);
    type_str(&mut e, "tw");
    key(&mut e, Key::Tab);
    assert_eq!(
        e.document().blocks.len(),
        2,
        "the lines stay in the paragraph"
    );
    assert_eq!(block_text(&e, 0), "Say first\nsecond now");
    assert_eq!(caret(&e), at(0, 16), "after the insert");
    assert!(e.markdown().ends_with("\n\nNext\n"), "{}", e.markdown());
    key_with(&mut e, Key::Char('z'), ctrl());
    assert_eq!(block_text(&e, 0), "Say tw now");
}

#[test]
fn a_multi_line_insert_in_code_is_literal() {
    let (c, _) = controller();
    let mut e = editor("```\nlet  x\n```\n", at(0, 4), &c);
    type_str(&mut e, "tw");
    key(&mut e, Key::Tab);
    assert_eq!(block_text(&e, 0), "let first\nsecond x");
    assert_eq!(caret(&e), at(0, 16));
}

#[test]
fn untouched_blocks_keep_their_source_bytes() {
    let markdown = "Intro _em_ and __b__\n\nSay  now\n\nTitle\n=====\n\n* star *item*\n";
    let (c, _) = controller();
    let mut e = editor(markdown, at(1, 4), &c);
    type_str(&mut e, "cu");
    key(&mut e, Key::Tab);
    assert_eq!(
        e.markdown(),
        "Intro _em_ and __b__\n\nSay 12/14/26 now\n\nTitle\n=====\n\n* star *item*\n"
    );
    let dirty: Vec<bool> = e.document().blocks.iter().map(|b| b.dirty).collect();
    assert_eq!(dirty, [false, true, false, false]);
}

// ─── Keys ────────────────────────────────────────────────────────────────────

#[test]
fn escape_closes_is_consumed_and_changes_nothing() {
    let (c, _) = controller();
    let mut e = editor("Say  now\n", at(0, 4), &c);
    type_str(&mut e, "cu");
    assert_eq!(key(&mut e, Key::Escape), EventResult::Consumed);
    assert!(!c.is_open());
    assert_eq!(block_text(&e, 0), "Say cu now");
}

#[test]
fn enter_accepts_by_default() {
    let (c, _) = controller();
    let mut e = editor("Say  now\n", at(0, 4), &c);
    type_str(&mut e, "cu");
    key(&mut e, Key::Enter);
    assert_eq!(e.markdown(), "Say 12/14/26 now\n");
}

#[test]
fn enter_without_accept_on_enter_closes_and_splits_the_block() {
    let (c, _) = controller();
    let c = c.with_accept_on_enter(false);
    let mut e = editor("Say  now\n", at(0, 4), &c);
    type_str(&mut e, "cu");
    key(&mut e, Key::Enter);
    assert!(!c.is_open());
    assert_eq!(e.document().blocks.len(), 2, "Enter split the paragraph");
    assert_eq!(block_text(&e, 0), "Say cu");
    assert!(!e.markdown().contains("12/14/26"));
}

#[test]
fn down_and_up_move_the_highlight_over_several_rows() {
    let (c, _) = controller();
    let mut e = editor("Say  now\n\nNext\n", at(0, 4), &c);
    type_str(&mut e, "ap");
    assert_eq!(key(&mut e, Key::ArrowDown), EventResult::Consumed);
    assert_eq!(c.highlight_index(), 1);
    assert_eq!(caret(&e), at(0, 6), "the caret stays");
    key(&mut e, Key::ArrowUp);
    assert_eq!(c.highlight_index(), 0);
    key(&mut e, Key::ArrowDown);
    key(&mut e, Key::Tab);
    assert_eq!(block_text(&e, 0), "Say apricot now");
}

#[test]
fn down_with_a_single_row_closes_the_list_and_moves_the_caret() {
    let (c, _) = controller();
    let mut e = editor("Say  now\n\nNext\n", at(0, 4), &c);
    type_str(&mut e, "cu");
    key(&mut e, Key::ArrowDown);
    assert!(!c.is_open());
    assert_eq!(caret(&e).block_index, 1, "the caret went down");
}

// ─── When it never opens, and what closes it ────────────────────────────────

#[test]
fn a_caret_move_a_click_a_wheel_scroll_and_focus_loss_close_the_list() {
    let (c, _) = controller();
    let long = format!("Say  now\n\n{}", "More text.\n\n".repeat(40));
    let mut e = editor(&long, at(0, 4), &c);
    type_str(&mut e, "cu");
    key(&mut e, Key::ArrowLeft);
    assert!(!c.is_open(), "a caret move");

    key(&mut e, Key::ArrowRight);
    key_with(&mut e, Key::Char(' '), ctrl());
    assert!(c.is_open());
    e.on_event(&Event::MouseDown {
        pos: agg_gui::Point::new(200.0, 20.0),
        button: agg_gui::MouseButton::Left,
        modifiers: Modifiers::default(),
    });
    assert!(!c.is_open(), "a press elsewhere");

    let mut e = editor(&long, at(0, 4), &c);
    type_str(&mut e, "cu");
    e.on_event(&Event::MouseWheel {
        pos: agg_gui::Point::new(200.0, 150.0),
        delta_x: 0.0,
        delta_y: -1.0,
        modifiers: Modifiers::default(),
    });
    assert!(e.scroll_offset_from_top() > 0.0, "the view scrolled");
    assert!(!c.is_open(), "a wheel scroll");

    let mut e = editor("Say  now\n", at(0, 4), &c);
    type_str(&mut e, "cu");
    e.on_event(&Event::FocusLost);
    assert!(!c.is_open(), "focus loss");
}

#[test]
fn a_selection_keeps_the_list_closed() {
    let (c, _) = controller();
    let mut e = editor("Say ap now\n", at(0, 6), &c);
    e.select(RichSelection::new(at(0, 4), at(0, 6)));
    key_with(&mut e, Key::Char(' '), ctrl());
    assert!(!c.is_open());
}

#[test]
fn an_input_method_composition_keeps_the_list_closed() {
    let (c, _) = controller();
    let mut e = editor("Say ap now\n", at(0, 6), &c);
    e.on_event(&Event::ImePreedit {
        text: "x".into(),
        cursor: Some((1, 1)),
    });
    key_with(&mut e, Key::Char(' '), ctrl());
    assert!(!c.is_open(), "no list over a composition");
    e.on_event(&Event::ImePreedit {
        text: String::new(),
        cursor: None,
    });
    key_with(&mut e, Key::Char(' '), ctrl());
    assert!(c.is_open());
    e.on_event(&Event::ImePreedit {
        text: "x".into(),
        cursor: Some((1, 1)),
    });
    assert!(!c.is_open(), "a composition starting closes it");
}

#[test]
fn without_a_controller_the_editor_is_unchanged() {
    let mut e = editor_with("- one\n- say cu\n", at(1, 6), None);
    assert!(e.text_suggestions().is_none());
    key_with(&mut e, Key::Char(' '), ctrl());
    assert_eq!(key(&mut e, Key::Escape), EventResult::Ignored);
    key(&mut e, Key::Tab);
    assert_eq!(
        e.document().blocks[1].list.as_ref().map(|l| l.depth),
        Some(1)
    );
    assert_eq!(block_text(&e, 1), "say cu");
}
