//! The key labels' font (`on_screen_keyboard/label_font.rs`) in an app that
//! never installs a system font: the keys draw in the focused field's own
//! font instead of coming up blank, for every text widget agg-gui has, and
//! a system font still wins when there is one.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use super::on_screen_keyboard_strip::{field, frame_fb, inked, painted_keys, tapped_open};
use super::on_screen_keyboard_strip::{KeyboardOn, PHONES};
use super::on_screen_keyboard_touch::font;
use crate::font_settings::set_system_font;
use crate::widgets::markdown_editing::edit_widget::RichMarkdownEditWidget;
use crate::widgets::markdown_editing::layout_style::RichLayoutFonts;
use crate::widgets::on_screen_keyboard::{label_font, KeyCap};
use crate::widgets::rich_text::{uniform_resolver, RichDoc, RichTextEdit};
use crate::widgets::TextArea;
use crate::{App, Widget};

type MakeEditor = fn() -> Box<dyn Widget>;

/// The labelled keys whose face has no ink on it, by label.
fn blank_keys(app: &mut App) -> Vec<String> {
    let fb = frame_fb(app);
    let keys = painted_keys();
    let labelled: Vec<_> = keys
        .iter()
        .filter_map(|key| match &key.cap {
            KeyCap::Text(text) if !text.trim().is_empty() => Some((text.to_string(), key.rect)),
            _ => None,
        })
        .collect();
    assert!(labelled.len() >= 26, "the letters are laid out");
    labelled
        .into_iter()
        .filter(|(_, rect)| inked(&fb, *rect) == 0)
        .map(|(text, _)| text)
        .collect()
}

fn text_field() -> Box<dyn Widget> {
    Box::new(field(&Rc::new(RefCell::new(String::new()))))
}

fn text_area() -> Box<dyn Widget> {
    Box::new(TextArea::new(font()))
}

fn rich_text() -> Box<dyn Widget> {
    let doc = RichDoc::default();
    Box::new(RichTextEdit::new(doc, uniform_resolver(font())))
}

fn markdown() -> Box<dyn Widget> {
    let fonts = RichLayoutFonts {
        regular: font(),
        bold: None,
        mono: None,
    };
    Box::new(RichMarkdownEditWidget::new(fonts, None))
}

#[test]
fn keys_show_their_labels_in_an_app_with_no_system_font() {
    let editors: [(&str, MakeEditor); 4] = [
        ("TextField", text_field),
        ("TextArea", text_area),
        ("RichTextEdit", rich_text),
        ("RichMarkdownEditWidget", markdown),
    ];
    for profile in PHONES {
        for (name, make) in editors {
            let _on = KeyboardOn::new(profile);
            set_system_font(None);
            let mut app = tapped_open(make());
            let blank = blank_keys(&mut app);
            assert!(blank.is_empty(), "{profile:?} {name}: blank keys {blank:?}");
        }
    }
}

#[test]
fn the_system_font_wins_over_the_fields_own() {
    let _on = KeyboardOn::new(PHONES[0]);
    let system = font();
    set_system_font(Some(Arc::clone(&system)));
    let _app = tapped_open(text_area());
    let used = label_font::current().expect("a font for the labels");
    assert!(Arc::ptr_eq(&used, &system));
    set_system_font(None);
    let used = label_font::current().expect("the field's font");
    assert!(
        !Arc::ptr_eq(&used, &system),
        "falls back to the field's own"
    );
}
