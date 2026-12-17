//! The rich Markdown editor's caret suggestion list against a document that
//! changed without the list being asked again (`editor_suggestions.rs`),
//! Rust-only: a document loaded with `set_markdown` (through the widget or
//! straight through its state), an edit or a caret placed through the
//! editor's state while it keeps focus. The list's span no longer describes
//! the caret's text, so it closes rather than rewrite those characters, and
//! Tab does what it does with no list. Also redo of an accept, and text that
//! arrives as `Event::TextInput` (a soft keyboard, an input-method commit),
//! which asks the provider as a typed character does. The list's paint and a
//! click on a row over a changed document are in
//! `rust_only_text_suggestions_placement_tests.rs`.

use agg_gui::event::{Event, Key, Modifiers};
use agg_gui::widgets::markdown_editing::{DocPosition, RichMarkdownEditWidget, RichSelection};
use agg_gui::widgets::TextSuggestionController;
use agg_gui::{Rect, Size, Widget};

use super::rich_markdown_edit_widget_tests::fonts;
use super::rust_only_text_suggestions_tests::controller;

/// A focused 400×300 editor over `markdown` with `controller` attached and
/// the caret at `caret`, on Windows key bindings.
fn editor(
    markdown: &str,
    caret: DocPosition,
    controller: &TextSuggestionController,
) -> RichMarkdownEditWidget {
    agg_gui::widget::set_current_viewport(Size::new(400.0, 300.0));
    let mut editor =
        RichMarkdownEditWidget::new(fonts(), None).with_text_suggestions(controller.clone());
    editor.set_use_mac_key_bindings(false);
    editor.set_markdown(markdown).unwrap();
    editor.layout(Size::new(400.0, 300.0));
    editor.set_bounds(Rect::new(0.0, 0.0, 400.0, 300.0));
    editor.on_event(&Event::FocusGained);
    editor.select(RichSelection::at(caret));
    editor
}

fn at(block: usize, offset: usize) -> DocPosition {
    DocPosition::new(block, offset)
}

fn key_with(editor: &mut RichMarkdownEditWidget, key: Key, modifiers: Modifiers) {
    editor.on_event(&Event::KeyDown { key, modifiers });
}

fn key(editor: &mut RichMarkdownEditWidget, key: Key) {
    key_with(editor, key, Modifiers::default());
}

fn type_str(editor: &mut RichMarkdownEditWidget, text: &str) {
    for c in text.chars() {
        key(editor, Key::Char(c));
    }
}

fn ctrl() -> Modifiers {
    Modifiers {
        ctrl: true,
        ..Modifiers::default()
    }
}

#[test]
fn set_markdown_closes_the_list() {
    let (c, _) = controller();
    let mut e = editor("Say  now\n", at(0, 4), &c);
    type_str(&mut e, "cu");
    assert!(c.is_open());
    e.set_markdown("zzzzzz world\n").unwrap();
    assert!(!c.is_open(), "a loaded document closes the list");
    key(&mut e, Key::Tab);
    assert!(
        !e.markdown().contains("12/14/26"),
        "Tab accepted nothing: {:?}",
        e.markdown()
    );
}

#[test]
fn a_document_loaded_through_the_state_keeps_tab_from_accepting() {
    let (c, _) = controller();
    let mut e = editor("Say  now\n", at(0, 4), &c);
    type_str(&mut e, "cu");
    assert!(c.is_open());
    // Past the widget, so nothing tells the list.
    e.state_mut().set_markdown("zzzzzz world\n").unwrap();
    e.select(RichSelection::at(at(0, 6)));
    key(&mut e, Key::Tab);
    let markdown = e.markdown();
    assert!(!markdown.contains("12/14/26"), "{markdown:?}");
    assert!(markdown.starts_with("zzzzzz"), "{markdown:?}");
    assert!(!c.is_open());
}

#[test]
fn an_edit_through_the_state_under_an_unmoved_caret_keeps_tab_from_accepting() {
    let (c, _) = controller();
    let mut e = editor("Say  now\n", at(0, 4), &c);
    type_str(&mut e, "cu");
    assert!(c.is_open());
    // "zz" before the word, then the caret put back where the list was
    // asked: the list's span (4..6) now covers "y ".
    e.select(RichSelection::at(at(0, 0)));
    e.state_mut().type_text("zz").unwrap();
    e.select(RichSelection::at(at(0, 6)));
    key(&mut e, Key::Tab);
    let markdown = e.markdown();
    assert!(!markdown.contains("12/14/26"), "{markdown:?}");
    assert!(markdown.starts_with("zzSay cu"), "{markdown:?}");
    assert!(!c.is_open());
}

#[test]
fn a_caret_placed_from_outside_keeps_tab_from_accepting() {
    let (c, _) = controller();
    let mut e = editor("Say  now\n\nOther text\n", at(0, 4), &c);
    type_str(&mut e, "cu");
    assert!(c.is_open());
    e.select(RichSelection::at(at(1, 5)));
    key(&mut e, Key::Tab);
    let markdown = e.markdown();
    assert!(!markdown.contains("12/14/26"), "{markdown:?}");
    assert!(markdown.starts_with("Say cu now\n\n"), "{markdown:?}");
}

/// Block 0's text as the user sees it.
fn text(editor: &RichMarkdownEditWidget) -> String {
    editor.document().blocks[0]
        .inlines
        .iter()
        .filter_map(|i| i.text())
        .collect()
}

#[test]
fn redo_after_an_accept_restores_the_insert_and_its_caret() {
    let (c, _) = controller();
    let mut e = editor("Say  now\n", at(0, 4), &c);
    type_str(&mut e, "br");
    key(&mut e, Key::Tab);
    let accepted = e.markdown();
    assert_eq!(text(&e), "Say [] now");
    assert_eq!(e.selection().caret, at(0, 5), "between the brackets");
    key_with(&mut e, Key::Char('z'), ctrl());
    assert_eq!(e.markdown(), "Say br now\n");
    assert_eq!(e.selection().caret, at(0, 6));
    key_with(&mut e, Key::Char('y'), ctrl());
    assert_eq!(text(&e), "Say [] now", "redo puts the insert back");
    assert_eq!(e.markdown(), accepted);
    assert_eq!(e.selection().caret, at(0, 5), "and the caret inside it");
    assert!(!c.is_open(), "redo opens no list");
}

#[test]
fn text_input_without_a_composition_opens_the_list_like_typing() {
    let (c, _) = controller();
    let mut e = editor("Say  now\n", at(0, 4), &c);
    // A browser's soft keyboard delivers each character as text input.
    e.on_event(&Event::TextInput { text: "a".into() });
    e.on_event(&Event::TextInput { text: "p".into() });
    assert!(c.is_open(), "text input asks the provider");
    assert_eq!(c.labels(), ["apple", "apricot"]);
    e.on_event(&Event::TextInput { text: "r".into() });
    assert_eq!(c.labels(), ["apricot"], "and refilters");
    key(&mut e, Key::Tab);
    assert_eq!(e.markdown(), "Say apricot now\n");
}

#[test]
fn an_input_method_commit_may_open_the_list() {
    let (c, _) = controller();
    let mut e = editor("Say  now\n", at(0, 4), &c);
    e.on_event(&Event::ImePreedit {
        text: "cu".into(),
        cursor: Some((2, 2)),
    });
    assert!(!c.is_open(), "never over a composition");
    e.on_event(&Event::TextInput { text: "cu".into() });
    assert!(c.is_open(), "the committed word asks the provider");
    assert_eq!(c.labels(), ["curdate"]);
}
