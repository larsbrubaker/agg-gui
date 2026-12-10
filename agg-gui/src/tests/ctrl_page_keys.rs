//! Ctrl/Meta+PageUp and Ctrl/Meta+PageDown (with or without Shift) are the
//! app's, not the focused text widget's: every editor (`TextField`,
//! `TextArea`, `RichTextEdit`, `RichMarkdownEditWidget`) ignores them, so they
//! reach the unconsumed-key path and the app's global key handler (a tabbed
//! app switching documents, as browsers and code editors do). Plain and
//! Shift+PageUp / PageDown stay the editor's: they move the caret or scroll.
//! Driven through the real `App`, as the platform shells deliver keys.

use super::*;
use crate::widget::TextSelection;
use crate::widgets::markdown_editing::edit_widget::RichMarkdownEditWidget;
use crate::widgets::markdown_editing::layout_style::RichLayoutFonts;
use crate::widgets::rich_text::{uniform_resolver, Block, RichDoc, RichTextEdit};
use crate::widgets::TextArea;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use crate::text::Font;

#[derive(Debug, Clone, Copy)]
enum Editor {
    Field,
    Area,
    Rich,
    Markdown,
}

const EDITORS: [Editor; 4] = [Editor::Field, Editor::Area, Editor::Rich, Editor::Markdown];

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(TEST_FONT).expect("test font loads"))
}

/// Forty numbered lines (one line for the single-line field), so a page key
/// has somewhere to go.
fn lines() -> String {
    (1..=40)
        .map(|n| format!("line {n}"))
        .collect::<Vec<_>>()
        .join("\n")
}

impl Editor {
    fn build(self) -> Box<dyn Widget> {
        match self {
            Editor::Field => Box::new(TextField::new(font()).with_text("one line")),
            Editor::Area => Box::new(TextArea::new(font()).with_text(lines())),
            Editor::Rich => {
                let blocks = (1..=40)
                    .map(|n| Block::plain(format!("line {n}")))
                    .collect();
                let doc = RichDoc::from_blocks(blocks);
                Box::new(RichTextEdit::new(doc, uniform_resolver(font())))
            }
            Editor::Markdown => {
                let fonts = RichLayoutFonts {
                    regular: font(),
                    bold: None,
                    mono: None,
                };
                let mut editor = RichMarkdownEditWidget::new(fonts, None);
                editor
                    .set_markdown(&lines().replace('\n', "\n\n"))
                    .expect("markdown loads");
                Box::new(editor)
            }
        }
    }
}

/// Every key the app's global handler was offered, with its modifiers.
type Heard = Rc<RefCell<Vec<(Key, Modifiers)>>>;

/// The editor alone in an `App`, focused, with a global key handler that
/// records every key it is offered (and claims none).
fn focused_app(editor: Editor) -> (App, Heard) {
    let mut app = App::new(editor.build());
    app.layout(Size::new(300.0, 120.0));
    app.focus_first();
    app.layout(Size::new(300.0, 120.0));
    assert!(
        app.focused_widget_type_name().is_some(),
        "{editor:?}: the editor takes focus"
    );
    let heard = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&heard);
    app.set_global_key_handler(move |key, mods| {
        sink.borrow_mut().push((key, mods));
        false
    });
    (app, heard)
}

fn mods(ctrl: bool, meta: bool, shift: bool) -> Modifiers {
    Modifiers {
        ctrl,
        meta,
        shift,
        ..Modifiers::default()
    }
}

fn selection(app: &App) -> Option<TextSelection> {
    app.root().text_selection()
}

#[test]
fn ctrl_and_meta_page_keys_reach_the_app_from_every_editor() {
    let chords = [
        mods(true, false, false),
        mods(true, false, true),
        mods(false, true, false),
        mods(false, true, true),
    ];
    for editor in EDITORS {
        let (mut app, heard) = focused_app(editor);
        let before = selection(&app);
        for m in chords {
            for key in [Key::PageDown, Key::PageUp] {
                app.on_key_down(key.clone(), m);
                app.layout(Size::new(300.0, 120.0));
                let last = heard.borrow().last().cloned();
                assert_eq!(
                    last,
                    Some((key.clone(), m)),
                    "{editor:?}: {key:?} with {m:?} reaches the app's handler"
                );
            }
        }
        assert_eq!(heard.borrow().len(), 8, "{editor:?}: each chord once");
        assert_eq!(
            selection(&app),
            before,
            "{editor:?}: the chords leave the caret where it was"
        );
    }
}

#[test]
fn plain_and_shift_page_keys_stay_the_editors() {
    for editor in EDITORS {
        let (mut app, heard) = focused_app(editor);
        for m in [Modifiers::default(), mods(false, false, true)] {
            app.on_key_down(Key::PageDown, m);
            app.on_key_down(Key::PageUp, m);
        }
        assert!(
            heard.borrow().is_empty(),
            "{editor:?}: plain / Shift page keys are the editor's"
        );
    }
}
