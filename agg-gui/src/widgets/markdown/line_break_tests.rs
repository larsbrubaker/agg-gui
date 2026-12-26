//! Tests for `<br>` in a view that shows HTML as text
//! ([`MarkdownView::with_html_as_text`], `line_breaks.rs`): it breaks the line
//! in paragraphs, list items, quotes, headings, table cells and HTML blocks,
//! a run of it takes no more than a few rows, a link over it stays one link,
//! and selecting and copying keep the break. Without the option it does
//! nothing.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use crate::event::{Event, Modifiers, MouseButton};
use crate::geometry::{Point, Rect, Size};
use crate::tests::paint_recorder::PaintRecorder;
use crate::text::{measure_advance, measuring_count, Font};
use crate::widget::Widget;

use super::cell_images::{CELL_IMAGE_GAP, CELL_IMAGE_PAD_Y};
use super::{LayoutItem, LineRun, MarkdownView};

const TEST_FONT: &[u8] = include_bytes!("../../../../demo/assets/Arial-Regular.ttf");
const WIDTH: f64 = 400.0;
const FONT_SIZE: f64 = 14.0;

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(TEST_FONT).expect("test font"))
}

fn laid_out(view: MarkdownView, width: f64) -> MarkdownView {
    crate::widget::set_current_viewport(Size::new(800.0, 600.0));
    let mut view = view.with_end_spacing(false).with_font_size(FONT_SIZE);
    let used = view.layout(Size::new(width, 4000.0));
    view.set_bounds(Rect::new(0.0, 0.0, used.width, used.height));
    view
}

fn view(markdown: &str) -> MarkdownView {
    laid_out(
        MarkdownView::new(markdown, font()).with_html_as_text(true),
        WIDTH,
    )
}

fn shown(markdown: &str) -> String {
    view(markdown).plain_text().to_string()
}

/// Every text drawn, with where: its pen from the left and from the bottom.
fn painted(view: &mut MarkdownView) -> Vec<(String, f64, f64)> {
    let mut ctx = PaintRecorder::with_real_fonts();
    view.paint(&mut ctx);
    ctx.texts.iter().map(|t| (t.0.clone(), t.1, t.2)).collect()
}

/// The text of each row that has a paragraph's height, empty ones included.
fn rows(view: &MarkdownView) -> Vec<String> {
    let line_h = view.active_font().line_height_px(FONT_SIZE) * 1.3;
    let row = |item: &LayoutItem| match item {
        LayoutItem::Line { runs, height, .. } if (height - line_h).abs() < 1e-9 => {
            let text = |run: &LineRun| match run {
                LineRun::Text { text, .. } => text.clone(),
                LineRun::Image { .. } => "[image]".to_string(),
            };
            Some(runs.iter().map(text).collect())
        }
        _ => None,
    };
    view.items.iter().filter_map(row).collect()
}

fn width_of(text: &str) -> f64 {
    measure_advance(&font(), text, FONT_SIZE)
}

#[test]
fn a_br_tag_breaks_the_line_and_any_other_is_text() {
    for tag in ["<br>", "<br/>", "<br />", "<BR>", "<Br  />", "<br >"] {
        let mut v = view(&format!("one {tag} two"));
        assert_eq!(v.plain_text(), "one\ntwo", "{tag}");
        assert_eq!(rows(&v), ["one", "two"], "{tag}");
        let drawn = painted(&mut v);
        let step = v.active_font().line_height_px(FONT_SIZE) * 1.3;
        assert_eq!((drawn[0].1, drawn[1].1), (8.0, 8.0));
        assert!((drawn[0].2 - drawn[1].2 - step).abs() < 1e-9);
    }
    for tag in ["<br class=\"x\">", "<br/ >", "</br>", "<brx>", "<b r>"] {
        let markdown = format!("one {tag} two");
        assert_eq!(shown(&markdown), markdown);
    }
    // In code it stays as written.
    assert_eq!(shown("`a<br>b`"), "a<br>b");
    assert_eq!(shown("```\na<br>b\n```"), "a<br>b");
    assert_eq!(shown("| a |\n|---|\n| `x<br>y` |"), "a\nx<br>y");
    // As part of a picture's description it is no line.
    assert_eq!(shown("![a<br>b](p.png)"), "a<br>b");
}

#[test]
fn it_breaks_the_line_in_every_kind_of_text() {
    for (markdown, text) in [
        ("- one<br>two\n- three", "\u{2022} one\ntwo\n\u{2022} three"),
        ("1. one<br>two", "1. one\ntwo"),
        ("> one<br>two\n\nthree", "one\ntwo\nthree"),
        ("**one<br>two** three", "one\ntwo three"),
        ("==one==<br>++two++", "one\ntwo"),
        ("[one<br>two](u)", "one\ntwo"),
        ("one<br>\ntwo", "one\ntwo"),
        ("<br>one", "\none"),
        ("one<br>`two`<br>![three](p)", "one\ntwo\nthree"),
    ] {
        assert_eq!(shown(markdown), text, "{markdown:?}");
    }
    let v = view("## one<br>two\n\nthree");
    let headings = v.headings();
    assert_eq!(headings.len(), 1);
    assert_eq!(headings[0].text, "one two");
    assert_eq!(v.plain_text(), "one\ntwo\nthree");
    let blocks = view("zero\n\n<br>one<br>two").text_blocks();
    let words =
        |n: usize| -> Vec<String> { blocks[n].words.iter().map(|w| w.text.clone()).collect() };
    assert_eq!(
        (words(0), words(1)),
        (vec!["zero".into()], vec!["one".into(), "two".into()])
    );
    assert_eq!(blocks.len(), 2);
}

#[test]
fn without_the_option_nothing_changes() {
    for (markdown, bare) in [
        ("one<br>two **a<br>b**", "onetwo **ab**"),
        ("one\n\n<br>\n\ntwo", "one\n\ntwo"),
        ("| a |\n|---|\n| x<br>y |", "| a |\n|---|\n| xy |"),
        ("| a |\n|---|\n| x&#10;y |", "| a |\n|---|\n| x&#10;y |"),
    ] {
        let mut views = [markdown, bare].map(|m| laid_out(MarkdownView::new(m, font()), WIDTH));
        assert_eq!(views[0].plain_text(), views[1].plain_text());
        assert_eq!(views[0].bounds().height, views[1].bounds().height);
        let texts = views.each_mut().map(|view| {
            let drawn = painted(view).into_iter().map(|(text, _, _)| text);
            drawn.collect::<String>()
        });
        assert_eq!(texts[0], texts[1], "{markdown:?}");
    }
}

#[test]
fn breaks_in_a_row_leave_empty_rows_but_no_more_than_a_few() {
    assert_eq!(rows(&view("one<br><br>two")), ["one", "", "two"]);
    assert_eq!(shown("one<br> <br>two"), "one\n\ntwo");
    let most = ["one", "", "", "two"];
    assert_eq!(rows(&view("one<br><br><br>two")), most);
    assert_eq!(rows(&view("<br>two")), ["", "two"]);
    // A break at the end of a paragraph ends its last row and adds none.
    assert_eq!(rows(&view("one<br>\n\ntwo")), ["one", "two"]);
    assert_eq!(shown("one<br>"), "one");

    let run = "<br>".repeat(500);
    for markdown in [
        format!("one{run}two"),
        // Characters that draw nothing do not start a new run.
        format!("one{}two", "<br>&nbsp;&#8203;&#x202e;".repeat(500)),
        format!("**one{run}**{run}[{run}two](u)"),
        // Nor does a braille cell with no dots, though it takes room in a row.
        format!("one{}two", "<br>&#x2800;".repeat(20)),
        // Nor do blocks with nothing in them.
        format!("one\n\n{}two", "<br>\n\n".repeat(500)),
        format!("one\n\n{}two", format!("{run}\n\n").repeat(20)),
        format!("one\n\n{}two", format!("&#8203;{run}\n\n").repeat(3)),
        format!("one\n\n<div align=\"center\">\n\n{run}\n\n</div>\n\n{run}\n\ntwo"),
    ] {
        let v = view(&markdown);
        let label = &markdown[..60];
        let texts = rows(&v);
        let draws = |row: &&String| row.chars().any(char::is_alphanumeric);
        assert_eq!(texts.iter().filter(draws).count(), 2, "{label}");
        assert!(texts.len() <= 2 + 3 + 3, "{label}: {} rows", texts.len());
        let height = v.active_font().line_height_px(FONT_SIZE) * 1.3;
        assert!(v.bounds().height < height * 12.0, "{label}");
        let (plain, html) = copied(&v, 0, v.plain_text().len());
        assert!(plain.matches('\n').count() <= 8, "{label}");
        assert!(html.matches("<br").count() <= 3, "{label}: {html}");
    }
    let cell = view(&format!("| a |\n|---|\n| one{run}two |"));
    assert_eq!(cell.plain_text(), "a\none\n\n\ntwo");
    // Text or a picture between them starts a new run, in a copy too.
    for middle in ["one", "![one](p)", "`one`"] {
        let many = format!("{middle}<br><br>").repeat(5);
        let expected = ["one"; 5].join("\n\n");
        for (before, after) in [("", ""), ("| a |\n|---|\n| ", " |")] {
            let v = view(&format!("{before}{many}{after}"));
            assert!(v.plain_text().trim_end().ends_with(&expected), "{many}");
            let (_, html) = copied(&v, 0, v.plain_text().len());
            assert_eq!(html.matches("<br").count(), 10, "{html}");
        }
    }
}

#[test]
fn it_breaks_the_line_in_an_html_block() {
    for (markdown, expected) in [
        ("one\n\n<br>\n\ntwo", "one\n\ntwo"),
        ("one\n\n<br>\ntwo\n\nthree", "one\n\ntwo\nthree"),
        (
            "<div>\none<br>two<br/>\nthree\n</div>",
            "<div>\none\ntwo\nthree\n</div>",
        ),
        ("<p>one<br>two</p>", "<p>one\ntwo</p>"),
        // As written: a comment, a tag's attribute, and code.
        ("<!-- a<br>b -->", "<!-- a<br>b -->"),
        (
            "<div title=\"a<br>b\">x</div>",
            "<div title=\"a<br>b\">x</div>",
        ),
        ("<pre>a<br>b</pre>", "<pre>a<br>b</pre>"),
        (
            "<div>\n<SCRIPT>a<br>b</script>c<br>d\n</div>",
            "<div>\n<SCRIPT>a<br>b</script>c\nd\n</div>",
        ),
        (
            "- <div>a<br>b</div>\n- two",
            "\u{2022} <div>a\nb</div>\n\u{2022} two",
        ),
    ] {
        assert_eq!(shown(markdown), expected, "{markdown:?}");
    }
    assert_eq!(rows(&view("one\n\n<br>\n\ntwo")), ["one", "", "two"]);

    // An aligned element with nothing else in it is drawn, not shown as text.
    let mut v = view("<p align=\"center\">one &amp; two<br>three</p>\n\nfour");
    assert_eq!(v.plain_text(), "one & two\nthree\nfour");
    let drawn = painted(&mut v);
    for (text, x, _) in &drawn[..2] {
        let middle = x + width_of(text) * 0.5;
        assert!((middle - WIDTH * 0.5).abs() < 1e-6, "{text} at {middle}");
    }
}

fn click(view: &mut MarkdownView, from: Point, to: Point) {
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    view.on_event(&Event::MouseDown {
        pos: from,
        button,
        modifiers,
    });
    view.on_event(&Event::MouseUp {
        pos: to,
        button,
        modifiers,
    });
}

#[test]
fn a_link_over_a_break_is_one_link_reported_once() {
    for markdown in [
        "[one **x**<br>**two**](u)",
        "| a |\n|---|\n| [one **x**<br>**two**](u) |",
    ] {
        let clicked = Rc::new(RefCell::new(Vec::new()));
        let log = Rc::clone(&clicked);
        let view = MarkdownView::new(markdown, font())
            .with_html_as_text(true)
            .on_link_click(move |url| log.borrow_mut().push(url.to_string()));
        let mut v = laid_out(view, WIDTH);
        let place = |v: &mut MarkdownView, text: &str| {
            let drawn = painted(v);
            let (_, x, y) = drawn.iter().find(|t| t.0.trim() == text).expect("drawn");
            Point::new(x + 4.0, y + 3.0)
        };
        let (one, two) = (place(&mut v, "one"), place(&mut v, "two"));
        assert!(one.y > two.y + FONT_SIZE, "{markdown:?}");
        for pos in [one, two] {
            assert_eq!(v.link_at_point(pos), Some("u"), "{markdown:?}");
            click(&mut v, pos, pos);
        }
        click(&mut v, one, two);
        assert_eq!(*clicked.borrow(), ["u", "u", "u"], "{markdown:?}");
    }
    let table = view("| a |\n|---|\n| [one<br>two](u) |").table_cells();
    assert_eq!(table[0][1].links, ["u"]);
    // Each line of a cell has its own.
    let mut v = view("| a |\n|---|\n| [one](u)<br>x [two](w) |");
    let drawn = painted(&mut v);
    for (text, url) in [("one", "u"), ("two", "w")] {
        let (_, x, y) = drawn.iter().find(|t| t.0 == text).expect("drawn");
        assert_eq!(v.link_at_point(Point::new(x + 4.0, y + 3.0)), Some(url));
    }
    // The spaces a link ends in go with its line, so it ends there too.
    let mut v = view("| a |\n|---|\n| [one&nbsp;&nbsp;](u)<br>x two |");
    let drawn = painted(&mut v);
    for (text, url) in [("one", Some("u")), ("x two", None)] {
        let (_, x, y) = drawn.iter().find(|t| t.0 == text).expect("drawn");
        assert_eq!(v.link_at_point(Point::new(x + 2.0, y + 3.0)), url, "{text}");
    }
}

#[test]
fn finding_the_link_in_a_cell_measures_each_piece_a_few_times() {
    let pieces = 300;
    let cell = "**b** ".repeat(pieces);
    let v = view(&format!("| a |\n|---|\n| {cell}[one](u) |"));
    let bounds = v.table_cells()[0][1].bounds;
    let start = Point::new(bounds.x + 4.0, bounds.y + bounds.height * 0.5);
    let before = measuring_count();
    assert_eq!(v.link_at_point(start), None);
    let measured = measuring_count() - before;
    assert!(measured > 0);
    // Pieces and the spaces between them; one link's place is measured, not
    // that of each piece, which would take every piece before it again.
    let most = 10 * pieces as u64;
    assert!(measured < most, "{measured} for {pieces} pieces");
}

#[test]
fn a_table_cell_is_as_tall_as_its_lines_and_as_wide_as_the_widest() {
    let long = "the widest line";
    let table = |cell: &str, align: &str| format!("| h | k |\n|{align}|---|\n| {cell} | mid |");
    let one = view(&table(long, "---"));
    let three = view(&table(&format!("a<br>{long}<br>b"), "---"));
    let (one_row, three_rows) = (&one.table_cells()[0][2], &three.table_cells()[0][2]);
    assert_eq!(one_row.content_width, three_rows.content_width);
    assert_eq!(one_row.width, three_rows.width);
    assert_eq!(three_rows.text, format!("a\n{long}\nb"));
    let step = three.active_font().line_height_px(FONT_SIZE) * 1.3;
    let taller = three_rows.bounds.height - one_row.bounds.height;
    assert!((taller - step * 2.0).abs() <= 1.0, "{taller} {step}");

    for (align, factor) in [("---", 0.0), (":---:", 0.5), ("---:", 1.0)] {
        let mut v = view(&table(&format!("a<br>{long}<br>b"), align));
        let bounds = v.table_cells()[0][2].bounds;
        let drawn = painted(&mut v);
        let find = |text: &str| drawn.iter().find(|t| t.0 == text).expect("drawn");
        let (a, widest, b, mid) = (find("a"), find(long), find("b"), find("mid"));
        let slack = |text: &str| (width_of(long) - width_of(text)) * factor;
        assert!((a.1 - widest.1 - slack("a")).abs() < 1e-6, "{align}");
        assert!((b.1 - widest.1 - slack("b")).abs() < 1e-6, "{align}");
        assert!((a.2 - widest.2 - step).abs() < 1e-6);
        assert!((widest.2 - b.2 - step).abs() < 1e-6);
        // The lines sit in the middle of the row, as a cell with one does.
        assert!((widest.2 - mid.2).abs() < 1e-6, "{align}");
        assert!(b.2 > bounds.y && a.2 + FONT_SIZE < bounds.y + bounds.height);
    }
}

#[test]
fn a_cell_is_searched_and_selected_line_by_line() {
    let mut v = view("| a |\n|---|\n| one<br>two one<br>six |");
    v.set_matching_text(Some("one"));
    v.layout(Size::new(WIDTH, 4000.0));
    let mut ctx = PaintRecorder::with_real_fonts();
    v.paint(&mut ctx);
    let place = |text: &str| {
        let drawn = ctx.texts.iter().find(|t| t.0 == text).expect("drawn");
        (drawn.1, drawn.2)
    };
    let ((one_x, one_y), (two_x, two_y)) = (place("one"), place("two one"));
    let boxed = |x: f64, y: f64| {
        let around = |(left, bottom, right, top): (f64, f64, f64, f64)| {
            let middle = y + FONT_SIZE * 0.3;
            left < x
                && x + width_of("one") < right
                && bottom < middle
                && middle < top
                && right - left < width_of("one") + 10.0
        };
        ctx.fills
            .iter()
            .filter_map(|fill| fill.bounds)
            .filter(|b| around(*b))
            .count()
    };
    assert_eq!(boxed(one_x, one_y), 1);
    assert_eq!(boxed(two_x + width_of("two "), two_y), 1);

    // A drag from the first line into the second has the break in it.
    let end = Point::new(two_x + width_of("two"), two_y + 3.0);
    let from = v.text_pos_at(Point::new(one_x, one_y + 3.0)).expect("text");
    let to = v.text_pos_at(end).expect("text");
    assert_eq!(&v.plain_text()[from..to], "one\ntwo");
}

#[test]
fn a_cell_keeps_its_pictures_on_their_lines() {
    let mut v = view("| a |\n|---|\n| ![p](1)<br>two ![q](2)<br>![r](3) |");
    assert_eq!(v.plain_text(), "a\np\ntwo q\nr");
    let drawn = painted(&mut v);
    let find = |text: &str| drawn.iter().find(|t| t.0.trim() == text).expect("drawn");
    let (p, two, q, r) = (find("p"), find("two"), find("q"), find("r"));
    assert!(p.2 > two.2 && q.2 > r.2 && two.2 > r.2);
    assert_eq!(p.1, r.1, "each starts its line");
    let shift = v.table_cells()[0][1].image_widths[0] + CELL_IMAGE_GAP;
    assert!((q.1 - p.1 - width_of("two ")).abs() < shift, "{drawn:?}");
    // Between the words it is written between, as in a cell of one line.
    let gaps = [
        "| a |\n|---|\n| one<br>x ![q](2) yz |",
        "| a |\n|---|\n| x ![q](2) yz |",
    ];
    let [second, only] = gaps.map(|markdown| {
        let drawn = painted(&mut view(markdown));
        let x = |text: &str| drawn.iter().find(|t| t.0.trim() == text).expect("drawn").1;
        (x("q") - x("x"), x("yz") - x("x"))
    });
    assert!((second.0 - only.0).abs() < 1e-6, "{second:?} {only:?}");
    assert!((second.1 - only.1).abs() < 1e-6, "{second:?} {only:?}");
    assert!(only.0 > 0.0 && only.1 > only.0, "{only:?}");
    let images: f64 = 3.0 * (FONT_SIZE * 1.45 + CELL_IMAGE_PAD_Y * 2.0);
    assert!(v.table_cells()[0][1].bounds.height >= images);
    // A break before nothing is none, one before text is.
    assert_eq!(shown("| a |\n|---|\n| x<br> |\n| y |"), "a\nx\ny");
    assert_eq!(shown("| a |\n|---|\n| <br>x |\n| y |"), "a\n\nx\ny");
    // Any other newline in a cell is a space.
    assert_eq!(shown("| a |\n|---|\n| x&#10;y |"), "a\nx y");
}

fn copied(view: &MarkdownView, start: usize, end: usize) -> (String, String) {
    view.copy_payloads(start..end)
}

#[test]
fn a_copy_has_the_break() {
    let markdown =
        "One<br>two <b>x</b>\n\n<div>a<br>b</div>\n\n<h2 align=\"right\">c<br>d</h2>\n\n\
                    | t |\n|---|\n| e<br>f |";
    let v = view(markdown);
    let plain = "One\ntwo x\n<div>a\nb</div>\nc\nd\nt\ne\nf";
    assert_eq!(v.plain_text(), plain);
    let (all, html) = copied(&v, 0, plain.len());
    assert_eq!(all, plain);
    for part in ["One<br", "&lt;div&gt;a<br", "c<br", "e<br"] {
        assert!(html.contains(part), "{part} in {html}");
    }
    assert_eq!(html.matches("<br").count(), 4, "{html}");
    assert!(!html.contains("&lt;br"), "{html}");

    // Part of it: from inside the first word to inside the last cell.
    let (part, html) = copied(&v, 1, plain.len() - 1);
    assert_eq!(part, plain[1..plain.len() - 1]);
    for part in ["ne<br", "a<br", "c<br", "e<br"] {
        assert!(html.contains(part), "{part} in {html}");
    }
    assert_eq!(html.matches("<br").count(), 4, "{html}");

    // The breaks of a cell are counted on their own, as they are drawn.
    let cells = view("| t | u |\n|---|---|\n| e<br><br><br> | <br>f |");
    let plain = cells.plain_text();
    assert!(plain.ends_with("\nf"), "{plain:?}");
    let (_, html) = copied(&cells, 0, plain.len());
    let last = &html[html.rfind("<td").expect("a cell")..];
    assert!(last.contains("<br"), "{html}");

    let blank = view("one<br><br>two");
    let (part, html) = copied(&blank, 1, 7);
    assert_eq!(part, "ne\n\ntw");
    assert_eq!(html.matches("<br").count(), 2, "{html}");
}

#[test]
fn a_break_starts_a_row_as_a_new_paragraph_does() {
    // Each side of the break is laid out as it is on its own, whatever the
    // width, with a long word broken and with the search text highlighted.
    let sides = [
        (
            "see /srv/data/2026/a-long-directory/file.txt now",
            "**data** in the /srv/data/x",
        ),
        (
            "some words that wrap over rows",
            "`/usr/share/some/long/path/of/code`",
        ),
        ("data", "[/srv/data/linked/words/that/go/on](u) data"),
    ];
    for (above, below) in sides {
        for width in [60.0, 95.0, 140.0, 400.0] {
            for (breaks, needle) in [(false, ""), (true, ""), (false, "data"), (true, "data")] {
                let runs = |markdown: &str| -> Vec<(String, f64, f64, bool)> {
                    let mut view = MarkdownView::new(markdown, font())
                        .with_html_as_text(true)
                        .with_break_long_words(breaks);
                    view.set_matching_text(Some(needle));
                    let run = |run: &LineRun| match run {
                        LineRun::Text {
                            text,
                            x,
                            width,
                            highlight,
                            ..
                        } => (text.clone(), *x, *width, *highlight),
                        LineRun::Image { .. } => unreachable!("no pictures"),
                    };
                    let row = |item: &LayoutItem| match item {
                        LayoutItem::Line { runs, .. } => runs.iter().map(run).collect::<Vec<_>>(),
                        _ => Vec::new(),
                    };
                    laid_out(view, width).items.iter().flat_map(row).collect()
                };
                let both = runs(&format!("{above}<br>{below}"));
                let mut each = runs(above);
                each.extend(runs(below));
                assert_eq!(both, each, "{width} {breaks} {needle:?}");
            }
        }
    }
}
