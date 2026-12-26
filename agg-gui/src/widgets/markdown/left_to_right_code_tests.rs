//! Tests for [`MarkdownView::with_left_to_right_code`]: a line of code that
//! starts with a Hebrew letter is drawn, measured and selected in the order it
//! is written, in a code block and in an inline code span, and without the
//! option nothing is drawn under hints.

use std::sync::Arc;

use crate::event::{Event, Modifiers, MouseButton};
use crate::geometry::{Point, Rect, Size};
use crate::tests::paint_recorder::PaintRecorder;
use crate::text::{measure_advance_with, Font, TextShapeHints};
use crate::widget::Widget;

use super::MarkdownView;

const TEST_FONT: &[u8] = include_bytes!("../../../../demo/assets/Arial-Regular.ttf");
const LINE: &str = "\u{5D0} rm -rf abc";

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(TEST_FONT).expect("test font"))
}

fn view(markdown: &str, on: bool) -> MarkdownView {
    let size = Size::new(500.0, 400.0);
    crate::widget::set_current_viewport(size);
    let mut view = MarkdownView::new(markdown, font()).with_left_to_right_code(on);
    let used = view.layout(size);
    view.set_bounds(Rect::new(0.0, 0.0, used.width, used.height));
    view
}

fn painted(view: &mut MarkdownView) -> PaintRecorder {
    let mut ctx = PaintRecorder::with_real_fonts();
    view.paint(&mut ctx);
    ctx
}

#[test]
fn code_is_drawn_under_left_to_right_hints_and_other_text_is_not() {
    let block = format!("{LINE}\n\nplain\n\n```\n{LINE}\nls {LINE}\n```\n\nrun `{LINE}` now");
    let hints = TextShapeHints::left_to_right(LINE);
    assert!(!hints.is_default());
    let ctx = painted(&mut view(&block, true));
    let line = LINE.to_string();
    // The block's first line and the span. The paragraph that starts the same
    // way is not code, and "ls ..." runs left to right anyway.
    let hinted: Vec<_> = ctx.text_hints.iter().map(|(t, _)| t.trim()).collect();
    assert_eq!(hinted, [line.as_str(), line.as_str()]);
    assert!(ctx.text_hints.iter().all(|(_, h)| *h == hints));

    let plain = painted(&mut view(&block, false));
    assert!(plain.text_hints.is_empty());
    assert_eq!(plain.texts, ctx.texts, "same runs in the same places");
}

#[test]
fn a_press_in_a_code_block_lands_on_the_character_drawn_there() {
    let mut v = view(&format!("```\n{LINE}\n```"), true);
    let (_, x, y) = painted(&mut v).texts[0].clone();
    let size = 14.0 * 0.9;
    let hints = TextShapeHints::left_to_right(LINE);
    let at = LINE.find("-rf").expect("in the line");
    let x_of = |byte: usize| x + measure_advance_with(&font(), &LINE[..byte], size, &hints);
    for (event_x, down) in [(x_of(at) + 0.5, true), (x_of(at + 3) + 0.5, false)] {
        let pos = Point::new(event_x, y + 3.0);
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        if down {
            v.on_event(&Event::MouseDown {
                pos,
                button,
                modifiers,
            });
        } else {
            v.on_event(&Event::MouseMove { pos });
            v.on_event(&Event::MouseUp {
                pos,
                button,
                modifiers,
            });
        }
    }
    assert_eq!(v.selected_text(), "-rf");
}

#[test]
fn turning_it_on_lays_the_view_out_again() {
    let mut v = view(&format!("```\n{LINE}\n```"), false);
    crate::animation::take_layout_request();
    v.set_left_to_right_code(true);
    assert!(crate::animation::take_layout_request());
    v.layout(Size::new(500.0, 400.0));
    assert_eq!(painted(&mut v).text_hints.len(), 1);
}

#[test]
fn a_selection_is_measured_as_the_code_is_drawn() {
    // Arabic letters are wider standing alone, as they do left to right.
    let word = "\u{628}\u{633}\u{644}\u{645}".repeat(6);
    let line = format!("{word} rm -rf abc");
    let hints = TextShapeHints::left_to_right(&line);
    for markdown in [format!("```\n{line}\n```"), format!("`{line}`")] {
        let mut v = view(&markdown, true);
        let (_, x, y) = painted(&mut v).texts[0].clone();
        let size = if markdown.contains('\n') {
            14.0 * 0.9
        } else {
            14.0
        };
        let x_of = |byte: usize| x + measure_advance_with(&font(), &line[..byte], size, &hints);
        let at = line.find("-rf").expect("in the line");
        let joined = measure_advance_with(&font(), &line[..at], size, &TextShapeHints::default());
        assert!((x + joined - x_of(at)).abs() > 20.0, "setup");
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        let (from, to) = (
            Point::new(x_of(at) + 0.5, y + 3.0),
            Point::new(x_of(at + 3) + 0.5, y + 3.0),
        );
        v.on_event(&Event::MouseDown {
            pos: from,
            button,
            modifiers,
        });
        v.on_event(&Event::MouseMove { pos: to });
        v.on_event(&Event::MouseUp {
            pos: to,
            button,
            modifiers,
        });
        assert_eq!(v.selected_text(), "-rf", "{markdown:?}");
    }
}
