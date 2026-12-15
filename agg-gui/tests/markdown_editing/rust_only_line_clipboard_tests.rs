//! The rich editor's line clipboard (`editor_line_clipboard.rs`), Rust-only:
//! with `line_clipboard_when_empty` on and nothing selected, Copy and Cut take
//! the caret's block (its paragraph, heading, list item, quote paragraph,
//! table or Raw block; in a code block, its code line), and a block copied or
//! cut that way pastes as a block of its own above the caret's block. Driven
//! through the Ctrl chords over `RichEditorState` on a simulated clipboard.

use std::sync::Arc;

use agg_gui::clipboard;
use agg_gui::event::{Key, Modifiers};
use agg_gui::text::Font;
use agg_gui::widgets::markdown_editing::{
    DocPosition, RichBlockKind, RichEditorState, RichLayoutFonts, RichLayoutStyle, RichSelection,
};

static REGULAR: &[u8] = include_bytes!("../../../demo/assets/Nunito_Regular.ttf");

const THREE: &str = "First\n\nSecond\n\nThird\n";

fn style() -> RichLayoutStyle {
    RichLayoutStyle::new(
        RichLayoutFonts {
            regular: Arc::new(Font::from_slice(REGULAR).expect("demo font")),
            bold: None,
            mono: None,
        },
        Some(1.0),
    )
}

/// An editor over `markdown` with the line clipboard on, the caret at
/// `(block, offset)`, on a fresh simulated clipboard.
fn make(
    markdown: &str,
    block: usize,
    offset: usize,
) -> (RichEditorState, clipboard::SimulatedClipboard) {
    let simulated = clipboard::simulate();
    let mut editor = RichEditorState::new(Box::new(style));
    editor.use_mac_key_bindings = false;
    editor.line_clipboard_when_empty = true;
    editor.set_markdown(markdown).unwrap();
    editor.set_viewport(400.0, 300.0).unwrap();
    caret(&mut editor, block, offset);
    (editor, simulated)
}

fn caret(editor: &mut RichEditorState, block: usize, offset: usize) {
    editor.select(RichSelection::at(DocPosition::new(block, offset)));
}

fn ctrl(editor: &mut RichEditorState, letter: char) {
    let modifiers = Modifiers {
        ctrl: true,
        ..Modifiers::default()
    };
    editor.key_down(&Key::Char(letter), modifiers).unwrap();
}

fn text() -> Option<String> {
    clipboard::get_text()
}

// ─── Copy ────────────────────────────────────────────────────────────────────

#[test]
fn the_setting_is_off_by_default_and_then_copy_takes_nothing() {
    let _clipboard = clipboard::simulate();
    let mut editor = RichEditorState::new(Box::new(style));
    assert!(!editor.line_clipboard_when_empty);
    editor.use_mac_key_bindings = false;
    editor.set_markdown(THREE).unwrap();
    editor.set_viewport(400.0, 300.0).unwrap();
    caret(&mut editor, 1, 2);
    clipboard::set_text("SENTINEL");
    ctrl(&mut editor, 'c');
    ctrl(&mut editor, 'x');
    assert_eq!(text().as_deref(), Some("SENTINEL"));
    assert_eq!(editor.markdown(), THREE);
}

#[test]
fn copy_takes_the_caret_heading_with_its_style() {
    let (mut editor, _clipboard) = make("# Head line\n\nSome text\n", 0, 3);
    ctrl(&mut editor, 'c');
    assert_eq!(text().as_deref(), Some("Head line\n"));
    assert!(clipboard::is_line_copy("Head line\n"));
    let html = clipboard::get_html().unwrap_or_default();
    assert!(html.contains("<h1"), "{html}");
    assert_eq!(editor.markdown(), "# Head line\n\nSome text\n");
    assert_eq!(
        editor.selection(),
        RichSelection::at(DocPosition::new(0, 3)),
        "the caret stays put"
    );
}

#[test]
fn copy_takes_the_whole_paragraph_with_its_inline_styles() {
    let (mut editor, _clipboard) = make("A **bold** word\n", 0, 1);
    ctrl(&mut editor, 'c');
    assert_eq!(text().as_deref(), Some("A bold word\n"));
    let html = clipboard::get_html().unwrap_or_default();
    assert!(html.contains("<strong"), "{html}");
}

#[test]
fn a_selection_copy_is_not_a_line_copy() {
    let (mut editor, _clipboard) = make(THREE, 1, 0);
    editor.select(RichSelection::new(
        DocPosition::new(1, 0),
        DocPosition::new(1, 3),
    ));
    ctrl(&mut editor, 'c');
    assert_eq!(text().as_deref(), Some("Sec"));
    assert!(!clipboard::is_line_copy("Sec"));
}

// ─── Cut ─────────────────────────────────────────────────────────────────────

#[test]
fn cut_takes_the_middle_block_and_the_caret_keeps_its_offset_in_the_next() {
    let (mut editor, _clipboard) = make(THREE, 1, 3);
    ctrl(&mut editor, 'x');
    assert_eq!(text().as_deref(), Some("Second\n"));
    assert!(clipboard::is_line_copy("Second\n"));
    assert_eq!(editor.markdown(), "First\n\nThird\n");
    assert_eq!(
        editor.selection(),
        RichSelection::at(DocPosition::new(1, 3))
    );
}

#[test]
fn cutting_the_last_block_puts_the_caret_in_the_one_above() {
    let (mut editor, _clipboard) = make(THREE, 2, 4);
    ctrl(&mut editor, 'x');
    assert_eq!(text().as_deref(), Some("Third\n"));
    assert_eq!(editor.markdown(), "First\n\nSecond\n");
    assert_eq!(
        editor.selection(),
        RichSelection::at(DocPosition::new(1, 4))
    );
}

#[test]
fn the_caret_offset_is_clamped_to_a_shorter_block() {
    let (mut editor, _clipboard) = make("Longer one\n\nab\n", 0, 8);
    ctrl(&mut editor, 'x');
    assert_eq!(editor.markdown(), "ab\n");
    assert_eq!(
        editor.selection(),
        RichSelection::at(DocPosition::new(0, 2))
    );
}

#[test]
fn cutting_the_only_block_leaves_an_empty_document() {
    let (mut editor, _clipboard) = make("Only\n", 0, 2);
    ctrl(&mut editor, 'x');
    assert_eq!(text().as_deref(), Some("Only\n"));
    assert_eq!(editor.markdown().trim(), "");
    assert_eq!(
        editor.selection(),
        RichSelection::at(DocPosition::new(0, 0))
    );
}

#[test]
fn a_block_cut_is_one_undo_step() {
    let (mut editor, _clipboard) = make(THREE, 1, 3);
    ctrl(&mut editor, 'x');
    ctrl(&mut editor, 'z');
    assert_eq!(editor.markdown(), THREE);
    assert_eq!(
        editor.selection(),
        RichSelection::at(DocPosition::new(1, 3))
    );
}

#[test]
fn cut_takes_one_list_item() {
    let (mut editor, _clipboard) = make("- one\n- two\n- three\n", 1, 1);
    ctrl(&mut editor, 'x');
    assert_eq!(text().as_deref(), Some("two\n"));
    assert_eq!(editor.markdown(), "- one\n- three\n");
}

#[test]
fn cut_takes_a_raw_block_whole() {
    let (mut editor, _clipboard) = make("A\n\n---\n\nB\n", 1, 0);
    assert_eq!(editor.document().blocks[1].kind, RichBlockKind::Raw);
    ctrl(&mut editor, 'x');
    assert_eq!(text().as_deref(), Some("---\n"));
    assert_eq!(editor.markdown(), "A\n\nB\n");
}

#[test]
fn a_selection_is_cut_as_before() {
    let (mut editor, _clipboard) = make(THREE, 1, 0);
    editor.select(RichSelection::new(
        DocPosition::new(1, 0),
        DocPosition::new(1, 3),
    ));
    ctrl(&mut editor, 'x');
    assert_eq!(text().as_deref(), Some("Sec"));
    assert_eq!(editor.markdown(), "First\n\nond\n\nThird\n");
}

// ─── Paste ───────────────────────────────────────────────────────────────────

#[test]
fn a_copied_block_pastes_above_the_caret_block_and_the_caret_stays_in_its_block() {
    let (mut editor, _clipboard) = make(THREE, 0, 1);
    ctrl(&mut editor, 'c');
    caret(&mut editor, 2, 3);
    ctrl(&mut editor, 'v');
    assert_eq!(editor.markdown(), "First\n\nSecond\n\nFirst\n\nThird\n");
    assert_eq!(
        editor.selection(),
        RichSelection::at(DocPosition::new(3, 3))
    );
}

#[test]
fn repeated_block_pastes_stack_above() {
    let (mut editor, _clipboard) = make(THREE, 0, 1);
    ctrl(&mut editor, 'c');
    caret(&mut editor, 2, 3);
    ctrl(&mut editor, 'v');
    ctrl(&mut editor, 'v');
    assert_eq!(
        editor.markdown(),
        "First\n\nSecond\n\nFirst\n\nFirst\n\nThird\n"
    );
    assert_eq!(
        editor.selection(),
        RichSelection::at(DocPosition::new(4, 3))
    );
}

#[test]
fn a_copied_heading_pastes_above_as_a_heading() {
    let (mut editor, _clipboard) = make("# Head\n\nBody\n", 0, 1);
    ctrl(&mut editor, 'c');
    caret(&mut editor, 1, 2);
    ctrl(&mut editor, 'v');
    assert_eq!(editor.markdown(), "# Head\n\n# Head\n\nBody\n");
    assert_eq!(
        editor.selection(),
        RichSelection::at(DocPosition::new(2, 2))
    );
}

#[test]
fn a_cut_block_pastes_back_where_it_was() {
    let (mut editor, _clipboard) = make(THREE, 1, 3);
    ctrl(&mut editor, 'x');
    ctrl(&mut editor, 'v');
    assert_eq!(editor.markdown(), THREE);
    assert_eq!(
        editor.selection(),
        RichSelection::at(DocPosition::new(2, 3))
    );
}

#[test]
fn a_cut_list_item_pastes_back_into_the_list() {
    let (mut editor, _clipboard) = make("- one\n- two\n- three\n", 1, 1);
    ctrl(&mut editor, 'x');
    ctrl(&mut editor, 'v');
    assert_eq!(editor.markdown(), "- one\n- two\n- three\n");
}

#[test]
fn a_block_paste_is_one_undo_step() {
    let (mut editor, _clipboard) = make(THREE, 0, 1);
    ctrl(&mut editor, 'c');
    caret(&mut editor, 2, 3);
    ctrl(&mut editor, 'v');
    ctrl(&mut editor, 'z');
    assert_eq!(editor.markdown(), THREE);
}

#[test]
fn a_block_paste_over_a_selection_replaces_the_selection() {
    let (mut editor, _clipboard) = make("First\n\nSecond\n", 0, 1);
    ctrl(&mut editor, 'c');
    editor.select(RichSelection::new(
        DocPosition::new(1, 0),
        DocPosition::new(1, 6),
    ));
    ctrl(&mut editor, 'v');
    assert_eq!(editor.markdown(), "First\n\nFirst\n");
}

#[test]
fn a_selection_copy_after_a_block_copy_pastes_at_the_caret() {
    let (mut editor, _clipboard) = make(THREE, 0, 1);
    ctrl(&mut editor, 'c');
    editor.select(RichSelection::new(
        DocPosition::new(1, 0),
        DocPosition::new(1, 3),
    ));
    ctrl(&mut editor, 'c');
    caret(&mut editor, 0, 1);
    ctrl(&mut editor, 'v');
    assert_eq!(editor.markdown(), "FSecirst\n\nSecond\n\nThird\n");
}

#[test]
fn the_same_text_copied_from_elsewhere_pastes_at_the_caret() {
    let (mut editor, _clipboard) = make(THREE, 0, 1);
    ctrl(&mut editor, 'c');
    clipboard::set_text("First\n");
    caret(&mut editor, 1, 3);
    ctrl(&mut editor, 'v');
    assert!(
        editor.markdown().contains("SecFirst"),
        "{}",
        editor.markdown()
    );
    assert_eq!(editor.document().blocks.len(), 3, "no block was added");
}

#[test]
fn with_the_setting_off_a_block_copy_pastes_at_the_caret() {
    let (mut editor, _clipboard) = make(THREE, 0, 1);
    ctrl(&mut editor, 'c');
    editor.line_clipboard_when_empty = false;
    caret(&mut editor, 1, 3);
    ctrl(&mut editor, 'v');
    assert_eq!(editor.markdown(), "First\n\nSecFirstond\n\nThird\n");
}

#[test]
fn a_text_area_line_copy_pastes_above_as_a_paragraph() {
    let (mut editor, _clipboard) = make(THREE, 1, 2);
    clipboard::set_line_text("from code\n");
    ctrl(&mut editor, 'v');
    assert_eq!(editor.markdown(), "First\n\nfrom code\n\nSecond\n\nThird\n");
    assert_eq!(
        editor.selection(),
        RichSelection::at(DocPosition::new(2, 2))
    );
}

// ─── Code blocks and tables ──────────────────────────────────────────────────

#[test]
fn in_a_code_block_the_unit_is_the_code_line() {
    // Code text "a\nbb\nc": offset 3 is "b|b".
    let (mut editor, _clipboard) = make("```\na\nbb\nc\n```\n", 0, 3);
    ctrl(&mut editor, 'c');
    assert_eq!(text().as_deref(), Some("bb\n"));
    assert!(clipboard::is_line_copy("bb\n"));

    ctrl(&mut editor, 'x');
    assert_eq!(editor.markdown(), "```\na\nc\n```\n");
    assert_eq!(
        editor.selection(),
        RichSelection::at(DocPosition::new(0, 3)),
        "\"c|\": the next code line, the column clamped"
    );

    ctrl(&mut editor, 'v');
    assert_eq!(editor.markdown(), "```\na\nbb\nc\n```\n");
    assert_eq!(
        editor.selection(),
        RichSelection::at(DocPosition::new(0, 6))
    );

    ctrl(&mut editor, 'z');
    assert_eq!(editor.markdown(), "```\na\nc\n```\n");
}

#[test]
fn cutting_the_last_code_line_takes_the_newline_before_it() {
    let (mut editor, _clipboard) = make("```\na\nbb\n```\n", 0, 3);
    ctrl(&mut editor, 'x');
    assert_eq!(text().as_deref(), Some("bb\n"));
    assert_eq!(editor.markdown(), "```\na\n```\n");
    assert_eq!(
        editor.selection(),
        RichSelection::at(DocPosition::new(0, 1))
    );
}

#[test]
fn a_code_line_pastes_above_a_paragraph_as_its_text() {
    let (mut editor, _clipboard) = make("```\n**x**\n```\n\nAfter\n", 0, 1);
    ctrl(&mut editor, 'c');
    caret(&mut editor, 1, 2);
    ctrl(&mut editor, 'v');
    let blocks = &editor.document().blocks;
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[1].kind, RichBlockKind::Paragraph);
    assert!(
        editor.markdown().contains("\\*\\*x\\*\\*"),
        "the code stays literal: {}",
        editor.markdown()
    );
}

#[test]
fn a_block_copy_pastes_into_a_code_block_as_a_code_line_above() {
    let (mut editor, _clipboard) = make("Para\n\n```\nx\ny\n```\n", 0, 1);
    ctrl(&mut editor, 'c');
    caret(&mut editor, 1, 3); // "y|"
    ctrl(&mut editor, 'v');
    assert_eq!(editor.markdown(), "Para\n\n```\nx\nPara\ny\n```\n");
    assert_eq!(
        editor.selection(),
        RichSelection::at(DocPosition::new(1, 8))
    );
}

#[test]
fn in_a_table_the_unit_is_the_whole_table() {
    let table = "| a | b |\n|---|---|\n| 1 | 2 |\n\nAfter\n";
    let (mut editor, _clipboard) = make(table, 0, 0);
    editor.select(RichSelection::at(DocPosition::in_cell(0, 1, 1, 1)));
    ctrl(&mut editor, 'c');
    assert_eq!(text().as_deref(), Some("a\tb\n1\t2\n"));
    ctrl(&mut editor, 'x');
    assert_eq!(editor.markdown(), "After\n");
    caret(&mut editor, 0, 2);
    ctrl(&mut editor, 'v');
    assert_eq!(editor.document().blocks[0].kind, RichBlockKind::Table);
    assert_eq!(editor.document().blocks.len(), 2);
    assert_eq!(
        editor.selection(),
        RichSelection::at(DocPosition::new(1, 2))
    );
}

#[test]
fn a_paragraph_pasted_above_a_list_item_joins_the_list_as_a_paste_there_would() {
    let (mut editor, _clipboard) = make("Para\n\n- one\n- two\n", 0, 1);
    ctrl(&mut editor, 'c');
    caret(&mut editor, 2, 1);
    ctrl(&mut editor, 'v');
    assert_eq!(editor.markdown(), "Para\n\n- one\n- Para\n- two\n");
    assert_eq!(
        editor.selection(),
        RichSelection::at(DocPosition::new(3, 1))
    );
}

// ─── Untouched blocks keep their bytes ───────────────────────────────────────

/// A paragraph whose emphasis is written in the less usual `_`/`__` form,
/// which a rewrite from the model would turn into `*`/`**`.
const UNDERSCORES: &str = "Some _em_ and __b__ text";

#[test]
fn a_block_pasted_above_a_paragraph_keeps_that_paragraphs_source() {
    let markdown = format!("Copied\n\n{UNDERSCORES}\n");
    let (mut editor, _clipboard) = make(&markdown, 0, 1);
    ctrl(&mut editor, 'c');
    caret(&mut editor, 1, 3);
    ctrl(&mut editor, 'v');
    assert_eq!(
        editor.markdown(),
        format!("Copied\n\nCopied\n\n{UNDERSCORES}\n")
    );
}

#[test]
fn a_block_pasted_above_a_setext_heading_keeps_its_underline() {
    let markdown = "Copied\n\nTitle _em_\n=====\n\nBody\n";
    let (mut editor, _clipboard) = make(markdown, 0, 1);
    ctrl(&mut editor, 'c');
    caret(&mut editor, 1, 2);
    ctrl(&mut editor, 'v');
    assert_eq!(
        editor.markdown(),
        "Copied\n\nCopied\n\nTitle _em_\n=====\n\nBody\n"
    );
}

#[test]
fn a_heading_pasted_above_a_plus_list_keeps_the_lists_markers() {
    let markdown = "# Head\n\n+ one __b__\n+ two\n";
    let (mut editor, _clipboard) = make(markdown, 0, 1);
    ctrl(&mut editor, 'c');
    caret(&mut editor, 1, 2);
    ctrl(&mut editor, 'v');
    assert_eq!(
        editor.markdown(),
        "# Head\n\n# Head\n\n+ one __b__\n+ two\n"
    );
}

#[test]
fn a_block_cut_leaves_its_neighbours_source_alone() {
    let markdown = format!("{UNDERSCORES}\n\nCut me\n\nAfter _em_\n");
    let (mut editor, _clipboard) = make(&markdown, 1, 2);
    ctrl(&mut editor, 'x');
    assert_eq!(editor.markdown(), format!("{UNDERSCORES}\n\nAfter _em_\n"));
}

#[test]
fn a_block_copy_changes_no_source() {
    let markdown = format!("{UNDERSCORES}\n\nAfter _em_\n");
    let (mut editor, _clipboard) = make(&markdown, 0, 2);
    ctrl(&mut editor, 'c');
    assert_eq!(editor.markdown(), markdown);
}
