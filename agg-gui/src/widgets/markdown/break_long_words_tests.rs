//! Tests for [`MarkdownView::with_break_long_words`] (`flow_rows.rs`): a word
//! too wide for a row is drawn whole over several, inside the view, as plain
//! text, a link and inline code alike; every row of it keeps its look and its
//! click area; and it is selected and copied as the one word it is. Without
//! the option nothing changes.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use crate::event::{Event, Modifiers, MouseButton};
use crate::geometry::{Point, Rect, Size};
use crate::tests::paint_recorder::PaintRecorder;
use crate::text::break_cache_tests::random_text;
use crate::text::{measure_advance, shaping_count, Font};
use crate::widget::Widget;

use super::{LayoutItem, LineRun, MarkdownAlign, MarkdownView};

const TEST_FONT: &[u8] = include_bytes!("../../../../demo/assets/Arial-Regular.ttf");
const PATH: &str = "/srv/data/AVA.To/2026/some-quite-long-directory/another_one/file.tar.gz";
const WIDTH: f64 = 180.0;
const PAD: f64 = 8.0;

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(TEST_FONT).expect("test font"))
}

/// `view` laid out in `width`, without the gap after its last block, so its
/// plain text ends with its last word.
fn laid_out(view: MarkdownView, width: f64) -> MarkdownView {
    crate::widget::set_current_viewport(Size::new(800.0, 600.0));
    let mut view = view.with_end_spacing(false);
    let used = view.layout(Size::new(width, 4000.0));
    view.set_bounds(Rect::new(0.0, 0.0, used.width, used.height));
    view
}

fn view(markdown: &str) -> MarkdownView {
    let view = MarkdownView::new(markdown, font()).with_break_long_words(true);
    laid_out(view, WIDTH)
}

/// Each text run of each row: its text, left edge and width.
fn rows(view: &MarkdownView) -> Vec<Vec<(String, f64, f64)>> {
    let runs = |item: &LayoutItem| match item {
        LayoutItem::Line { runs, indent, .. } if !runs.is_empty() => Some(
            runs.iter()
                .filter_map(|run| match run {
                    LineRun::Text { text, x, width, .. } => {
                        Some((text.clone(), PAD + indent + x, *width))
                    }
                    LineRun::Image { .. } => None,
                })
                .collect(),
        ),
        _ => None,
    };
    view.items.iter().filter_map(runs).collect()
}

/// The text of each row.
fn row_texts(view: &MarkdownView) -> Vec<String> {
    let text = |row: &Vec<(String, f64, f64)>| row.iter().map(|r| r.0.as_str()).collect();
    rows(view).iter().map(text).collect()
}

fn assert_inside(view: &MarkdownView, width: f64) {
    for (text, x, w) in rows(view).into_iter().flatten() {
        assert!(x + w <= width - PAD + 1e-6, "{text:?} ends at {}", x + w);
    }
}

fn copied(view: &MarkdownView) -> (String, String) {
    view.copy_payloads(view.selection_range().expect("a selection"))
}

#[test]
fn a_long_word_goes_on_over_rows_inside_the_view() {
    for markdown in [
        format!("See {PATH} now"),
        format!("See `{PATH}` now"),
        format!("See [{PATH}](https://example.com) now"),
        format!("See **{PATH}** now"),
        format!("# See {PATH} now"),
        format!("> See {PATH} now"),
    ] {
        let v = view(&markdown);
        assert_inside(&v, WIDTH);
        let texts = row_texts(&v);
        assert!(texts.len() > 3, "{texts:?}");
        assert_eq!(texts[0], "See", "a break at a space comes first");
        let word = texts[1..].concat().replace(' ', "");
        assert_eq!(word, format!("{PATH}now"));
        // Each row is full: the first character of the next has no room.
        for pair in rows(&v)[1..].windows(2) {
            let next: String = pair[1][0].0.chars().take(2).collect();
            let more = measure_advance(&font(), &next, 14.0 * 1.9);
            assert!(
                pair[0][0].1 + pair[0][0].2 + more > WIDTH - PAD,
                "{texts:?}"
            );
        }
        // What is painted is what was laid out.
        let mut ctx = PaintRecorder::with_real_fonts();
        let mut v = v;
        v.paint(&mut ctx);
        let painted: Vec<_> = ctx.texts.iter().map(|t| t.0.clone()).collect();
        let runs: Vec<_> = rows(&v).into_iter().flatten().map(|r| r.0).collect();
        assert_eq!(painted, runs);
    }
}

#[test]
fn without_the_option_the_word_stays_in_one_run() {
    let v = laid_out(MarkdownView::new(format!("See {PATH} now"), font()), WIDTH);
    assert_eq!(row_texts(&v), ["See", PATH, "now"]);
    assert_eq!(v.plain_text(), format!("See {PATH} now"));
}

#[test]
fn text_whose_words_all_fit_is_laid_out_as_without_the_option() {
    let markdown = "# A heading that wraps over rows\n\nSome **bold**, `code` and [a link](x) \
                    in words that wrap.\n\n- one item of a list that wraps\n- two\n\n1. three";
    let plain = laid_out(MarkdownView::new(markdown, font()), WIDTH);
    let breaking = view(markdown);
    assert_eq!(rows(&plain), rows(&breaking));
    assert_eq!(plain.bounds().height, breaking.bounds().height);
}

#[test]
fn every_row_of_a_link_can_be_clicked() {
    let clicked = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&clicked);
    let mut v = laid_out(
        MarkdownView::new(format!("[{PATH}](https://example.com/a)"), font())
            .with_break_long_words(true)
            .on_link_click(move |url| log.borrow_mut().push(url.to_string())),
        WIDTH,
    );
    let mut middles = Vec::new();
    for item in &v.items {
        let LayoutItem::Line {
            runs, y, height, ..
        } = item
        else {
            continue;
        };
        for run in runs {
            if let LineRun::Text { x, width, .. } = run {
                middles.push(Point::new(PAD + x + width * 0.5, y + height * 0.5));
            }
        }
    }
    assert!(middles.len() > 2);
    for &pos in &middles {
        assert_eq!(v.link_at_point(pos), Some("https://example.com/a"));
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        v.on_event(&Event::MouseDown {
            pos,
            button,
            modifiers,
        });
        v.on_event(&Event::MouseUp {
            pos,
            button,
            modifiers,
        });
    }
    assert_eq!(clicked.borrow().len(), middles.len());
}

#[test]
fn a_broken_word_is_selected_and_copied_as_one_word() {
    for (markdown, open, close) in [
        (format!("a\n\nSee {PATH} now"), "", ""),
        (format!("a\n\nSee `{PATH}` now"), "<code", "</code>"),
        (
            format!("a\n\nSee [{PATH}](https://x.org/) now"),
            "<a ",
            "</a>",
        ),
        (format!("a\n\nSee **{PATH}** now"), "<strong", "</strong>"),
    ] {
        let mut v = view(&markdown);
        assert_eq!(v.plain_text(), format!("a\nSee {PATH} now"));
        let start = "a\nSee ".len();
        v.set_selection(start, start + PATH.len());
        let (plain, html) = copied(&v);
        assert_eq!(plain, PATH);
        assert!(html.contains(&format!("{PATH}{close}")), "{html}");
        if !open.is_empty() {
            assert_eq!(html.matches(open).count(), 1, "{html}");
        }
        // Part of it, from inside its second row to the word after it.
        let at = start + row_texts(&v)[2].len() + 9;
        v.set_selection(at, start + PATH.len() + 4);
        let (plain, html) = copied(&v);
        assert_eq!(plain, format!("{} now", &PATH[at - start..]));
        let part = format!("{}{close}", &PATH[at - start..]);
        assert!(html.contains(&part), "{html}");
    }
}

#[test]
fn a_drag_over_two_rows_selects_across_the_break() {
    let mut v = view(PATH);
    let texts = row_texts(&v);
    let row = |n: usize| {
        let lines = v.items.iter().filter_map(|item| match item {
            LayoutItem::Line {
                runs, y, height, ..
            } if !runs.is_empty() => Some(y + height * 0.5),
            _ => None,
        });
        lines.collect::<Vec<_>>()[n]
    };
    let x_of = |text: &str| PAD + measure_advance(&font(), text, 14.0) + 0.5;
    let from = Point::new(x_of(&texts[0][..5]), row(0));
    let to = Point::new(x_of(&texts[1][..3]), row(1));
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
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
    assert_eq!(v.selected_text(), &PATH[5..texts[0].len() + 3]);
}

#[test]
fn a_list_item_starts_its_long_word_beside_its_marker() {
    for (markdown, marker, tag) in [
        (format!("- `{PATH}`"), "•", "<li"),
        (format!("- {PATH}"), "•", "<li"),
        (format!("12. [{PATH}](x)"), "12.", "<li"),
    ] {
        let mut v = view(&markdown);
        assert_inside(&v, WIDTH);
        let texts = row_texts(&v);
        assert!(texts[0].starts_with(&format!("{marker} /srv")), "{texts:?}");
        assert_eq!(texts.concat(), format!("{marker} {PATH}"));
        assert_eq!(v.plain_text(), format!("{marker} {PATH}"));
        v.set_selection(0, v.plain_text().len() - 1);
        assert!(copied(&v).1.contains(tag) || markdown.contains('`') || markdown.contains('['));
    }
}

#[test]
fn text_glued_to_a_long_word_stays_glued() {
    let v = view(&format!("(`{PATH}`), **{PATH}**{PATH}."));
    assert_inside(&v, WIDTH);
    assert_eq!(v.plain_text(), format!("({PATH}), {PATH}{PATH}."));
    assert!(row_texts(&v)[0].starts_with("(/srv"));

    // A short glued piece that moves to the next row is still part of the word.
    let half = "/srv/data/abcdefghijkl";
    for width in 60..200 {
        let markdown = format!("{half}**bcdef**, x");
        let v = laid_out(
            MarkdownView::new(markdown, font()).with_break_long_words(true),
            f64::from(width),
        );
        assert_inside(&v, f64::from(width));
        assert_eq!(v.plain_text(), format!("{half}bcdef, x"), "at {width}");
    }
}

#[test]
fn matching_text_inside_a_long_word_keeps_its_box_and_nothing_is_lost() {
    for needle in [
        "data",
        "/",
        "some-quite-long-directory/another_one",
        "See /srv",
    ] {
        let v = laid_out(
            MarkdownView::new(format!("See {PATH} now"), font())
                .with_break_long_words(true)
                .with_matching_text(needle),
            WIDTH,
        );
        assert_inside(&v, WIDTH);
        assert_eq!(v.plain_text(), format!("See {PATH} now"));
        let boxed: String = v
            .items
            .iter()
            .filter_map(|item| match item {
                LayoutItem::Line { runs, .. } => Some(runs),
                _ => None,
            })
            .flatten()
            .filter_map(|run| match run {
                LineRun::Text {
                    text, highlight, ..
                } if *highlight => Some(text.as_str()),
                _ => None,
            })
            .collect();
        let hits = PATH.matches(needle).count().max(1);
        let joined = boxed.replace(' ', "");
        assert_eq!(joined, needle.replace(' ', "").repeat(hits));
    }
}

#[test]
fn a_view_narrower_than_a_character_ends_with_a_character_a_row() {
    let text = "ab\u{e9}\u{301}\u{1F468}\u{200D}\u{1F469}c";
    for markdown in [text.to_string(), format!("`{text}`"), format!("- {text}")] {
        let v = laid_out(
            MarkdownView::new(markdown, font()).with_break_long_words(true),
            4.0,
        );
        let texts = row_texts(&v);
        assert!(texts.concat().ends_with(text), "{texts:?}");
        assert!(texts.contains(&"\u{e9}\u{301}".to_string()), "{texts:?}");
        assert!(v.plain_text().ends_with(text));
    }
}

#[test]
fn a_broken_heading_keeps_its_text_and_its_alignment() {
    let v = view(&format!("## {PATH}"));
    assert_eq!(v.headings()[0].text, PATH);

    let v = view(&format!("<div align=\"right\">\n\n{PATH}\n\n</div>"));
    assert_inside(&v, WIDTH);
    assert!(rows(&v).len() > 2);
    for row in rows(&v) {
        assert!((row[0].1 + row[0].2 - (WIDTH - PAD)).abs() < 1e-6);
    }
    assert!(v
        .text_blocks()
        .iter()
        .all(|b| b.align == MarkdownAlign::Right));
}

#[test]
fn a_new_width_breaks_again_and_the_option_can_be_changed() {
    let mut v = view(PATH);
    let narrow = row_texts(&v);
    v = laid_out(v, 700.0);
    assert_eq!(row_texts(&v), [PATH]);
    v = laid_out(v, WIDTH);
    assert_eq!(row_texts(&v), narrow);
    crate::animation::take_layout_request();
    v.set_break_long_words(false);
    assert!(crate::animation::take_layout_request());
    v = laid_out(v, WIDTH);
    assert_eq!(row_texts(&v), [PATH]);
}

#[test]
fn code_that_starts_with_a_hebrew_letter_breaks_in_written_order() {
    let code = format!("\u{5D0}{PATH}");
    let mut v = laid_out(
        MarkdownView::new(format!("`{code}`"), font())
            .with_break_long_words(true)
            .with_left_to_right_code(true),
        WIDTH,
    );
    assert_inside(&v, WIDTH);
    assert_eq!(row_texts(&v).concat(), code);
    let mut ctx = PaintRecorder::with_real_fonts();
    v.paint(&mut ctx);
    // Only the first row has the Hebrew letter; the others run that way anyway.
    assert_eq!(ctx.text_hints.len(), 1);
    assert_eq!(ctx.texts[0].0, row_texts(&v)[0]);
}

#[test]
fn a_word_held_together_by_joining_characters_goes_on_over_rows_too() {
    for joiner in ["\u{200D}", "\u{1F3FD}", "\u{20DD}", "\u{FF9E}", "\u{903}"] {
        let word: String = PATH
            .chars()
            .flat_map(|c| [c.to_string(), joiner.to_string()])
            .collect();
        for (markdown, before) in [
            (word.clone(), ""),
            (format!("`{word}`"), ""),
            (format!("See `{word}`"), "See "),
            (format!("- [{word}](x)"), "• "),
            (format!("(`{word}`"), "("),
        ] {
            let v = view(&markdown);
            assert_inside(&v, WIDTH);
            // The rows are filled, not cut short at each joiner.
            let needs = measure_advance(&font(), &word, 14.0) / (WIDTH - 2.0 * PAD);
            let count = row_texts(&v).len() as f64;
            assert!(
                count >= needs && count < needs * 1.4 + 2.0,
                "{count}, {needs}"
            );
            assert_eq!(v.plain_text(), format!("{before}{word}"));
        }
        // More of them on one letter than a row holds.
        let marked = format!("a{}/b", joiner.repeat(80));
        for markdown in [marked.clone(), format!("`{marked}`")] {
            let v = view(&markdown);
            assert_inside(&v, WIDTH);
            assert_eq!(v.plain_text(), marked);
        }
    }
}

#[test]
fn an_emoji_is_not_broken_where_a_row_of_its_own_has_room_for_it() {
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
    let needs = measure_advance(&font(), family, 14.0);
    for more in 0..80 {
        let width = needs + 2.0 * PAD + 0.1 + f64::from(more);
        for markdown in [
            format!("- {family}{PATH}"),
            format!("abc**{family}{PATH}**"),
            format!("{PATH}{family}"),
        ] {
            let v = MarkdownView::new(&markdown, font()).with_break_long_words(true);
            let v = laid_out(v, width);
            assert_inside(&v, width);
            let indents = v.items.iter().filter_map(|item| match item {
                LayoutItem::Line { indent, .. } => Some(*indent),
                _ => None,
            });
            if indents.fold(0.0, f64::max) + needs + 2.0 * PAD <= width {
                let texts = row_texts(&v);
                assert!(texts.iter().any(|row| row.contains(family)), "{texts:?}");
            }
        }
    }
}

/// A document of long words in every place a row can have one.
fn document(state: &mut u64) -> String {
    let mut text = || {
        let text = random_text(state);
        text.trim().replace('`', "")
    };
    format!(
        "# {} {PATH}\n\n{} [{}{PATH}](u) `{PATH}{}` {}\n\n- {PATH}{} **{}{PATH}**\n\n> {}\n",
        text(),
        text(),
        text(),
        text(),
        text(),
        text(),
        text(),
        text(),
    )
}

#[test]
fn remembered_words_lay_out_as_new_ones() {
    let mut state = 11;
    let mut v = MarkdownView::new("", font())
        .with_break_long_words(true)
        .with_left_to_right_code(true);
    let mut text = String::new();
    for round in 0..60 {
        match round % 5 {
            0 => text = document(&mut state),
            1 => text.push_str(&document(&mut state)),
            2 => v = v.with_font_size([12.0, 14.0][round / 5 % 2]),
            3 => crate::font_settings::set_interval([0.0, 0.05][round / 5 % 2]),
            _ => v.set_matching_text([None, Some("data")][round / 5 % 2]),
        }
        v.set_markdown(&text);
        let width = [140.0, 180.0, 180.5][round % 3];
        let remembered = laid_out_again(&mut v, width);
        crate::text::clear_break_cache();
        assert_eq!(remembered, laid_out_again(&mut v, width), "round {round}");
    }
    crate::font_settings::set_interval(0.0);
}

/// The rows of `view` laid out in `width`, and its height.
fn laid_out_again(view: &mut MarkdownView, width: f64) -> String {
    let height = view.layout(Size::new(width, 4000.0)).height;
    format!("{height:?} {:?}", rows(view))
}

#[test]
fn only_new_words_are_shaped() {
    let path = |n: usize| format!("see /srv/data/{n}/some-quite-long-directory/{n}/file.txt\n\n");
    let text: String = (0..50).map(path).collect();
    let shaped = |v: &mut MarkdownView| {
        let before = shaping_count();
        v.layout(Size::new(WIDTH, 4000.0));
        shaping_count() - before
    };
    let mut v = view(&text);
    assert_eq!(shaped(&mut v), 0, "nothing changed");
    // A view made anew knows them too.
    let mut v = MarkdownView::new(&text, v.active_font()).with_break_long_words(true);
    assert_eq!(shaped(&mut v), 0);
    let one = {
        let mut v = MarkdownView::new(path(50), v.active_font()).with_break_long_words(true);
        shaped(&mut v)
    };
    v.set_markdown(&(text + &path(51)));
    assert!(shaped(&mut v) <= one, "{one}");
}
