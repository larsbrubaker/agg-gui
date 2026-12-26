//! When a [`MarkdownView`] reports a link as clicked: once for a click, press
//! and release both on the link, and for nothing else.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use crate::event::{begin_press, begin_release, end_release, Event, Modifiers, MouseButton};
use crate::geometry::{Point, Rect, Size};
use crate::text::Font;
use crate::widget::Widget;

use super::{LayoutItem, MarkdownView};

const TEST_FONT: &[u8] = include_bytes!("../../../../demo/assets/Arial-Regular.ttf");
const SIZE: Size = Size {
    width: 400.0,
    height: 300.0,
};

/// A view of `markdown` and the urls it reported.
struct Clicked {
    view: MarkdownView,
    urls: Rc<RefCell<Vec<String>>>,
}

impl Clicked {
    fn new(markdown: &str) -> Self {
        let font = Arc::new(Font::from_slice(TEST_FONT).expect("test font"));
        let urls = Rc::new(RefCell::new(Vec::new()));
        let log = Rc::clone(&urls);
        let view = MarkdownView::new(markdown, font)
            .on_link_click(move |url| log.borrow_mut().push(url.to_string()));
        let mut clicked = Self { view, urls };
        clicked.lay_out();
        clicked
    }

    fn lay_out(&mut self) {
        crate::widget::set_current_viewport(SIZE);
        self.view.layout(SIZE);
        self.view
            .set_bounds(Rect::new(0.0, 0.0, SIZE.width, SIZE.height));
    }

    /// The first point, from the top left, on the link to `url`.
    fn on(&self, url: &str) -> Point {
        self.all_on(url)[0]
    }

    /// Points on the link to `url`, row by row.
    fn all_on(&self, url: &str) -> Vec<Point> {
        let mut points = Vec::new();
        for y in (0..300).rev().step_by(2) {
            for x in 0..400 {
                let pos = Point::new(f64::from(x) + 0.5, f64::from(y));
                if self.view.link_at_point(pos) == Some(url) {
                    points.push(pos);
                }
            }
        }
        assert!(!points.is_empty(), "setup: no link to {url}");
        points
    }

    fn press(&mut self, pos: Point, clicks: u32) {
        // As `App` does for each press it hands on.
        crate::animation::bump_pointer_press_epoch();
        begin_press(clicks, false);
        self.view.on_event(&Event::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        });
    }

    fn release(&mut self, pos: Point) {
        begin_release();
        self.view.on_event(&Event::MouseUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        });
        end_release();
    }

    /// Press at `from` and release at `to`, a first click.
    fn click(&mut self, from: Point, to: Point) {
        self.press(from, 1);
        self.release(to);
    }

    /// Two points at `x`, 1 px apart, on either side of where the first row of
    /// text meets the second.
    fn across_rows(&self, x: f64) -> (Point, Point) {
        let row = self.view.items.iter().find_map(|item| match item {
            LayoutItem::Line { y, .. } => Some(*y),
            _ => None,
        });
        let y = row.expect("a row");
        (Point::new(x, y + 0.5), Point::new(x, y - 0.5))
    }

    fn reported(&self) -> Vec<String> {
        self.urls.borrow().clone()
    }
}

const TABLE: &str = "| a |\n|---|\n| [cell](u) and [other](v) |";

#[test]
fn a_click_on_a_link_reports_it_once() {
    for markdown in [
        "[text](u)",
        "see [some **bold** text](u) here",
        "[![picture](p.png)](u)",
        TABLE,
    ] {
        let mut c = Clicked::new(markdown);
        let points = c.all_on("u");
        for (n, &pos) in points.iter().step_by(7).enumerate() {
            c.press(pos, 1);
            assert_eq!(c.reported().len(), n, "not at the press");
            c.release(pos);
            assert_eq!(c.reported().len(), n + 1, "{markdown:?} at {pos:?}");
        }
        assert!(c.reported().iter().all(|url| url == "u"));
    }
}

#[test]
fn a_release_on_a_link_the_press_was_not_on_reports_nothing() {
    for markdown in ["[text](u)", "[![picture](p.png)](u)", TABLE] {
        let mut c = Clicked::new(markdown);
        let on = c.on("u");
        // Below all text, and beside the link within a drag's threshold.
        for from in [Point::new(on.x, 2.0), Point::new(on.x - 1.5, on.y)] {
            assert_eq!(c.view.link_at_point(from), None, "setup");
            c.press(from, 1);
            c.release(on);
        }
        assert!(c.reported().is_empty(), "{markdown:?}");
    }
}

#[test]
fn a_press_on_one_link_and_a_release_on_the_next_reports_neither() {
    let mut c = Clicked::new("[one](u)[two](v)");
    let last = *c.all_on("u").last().expect("a point");
    let row = |p: &&Point| p.y == last.y;
    let next = *c.all_on("v").iter().find(row).expect("a point");
    assert!(next.x - last.x < 3.0, "setup: closer than a drag");
    c.press(last, 1);
    c.release(next);
    c.press(next, 1);
    c.release(last);
    assert!(c.reported().is_empty());

    // Two links to one address are two links.
    let mut c = Clicked::new("[one](u) [two](u)\n\n[three](u)");
    let points = c.all_on("u");
    let (first, last) = (points[0], points[points.len() - 1]);
    c.press(first, 1);
    c.release(last);
    assert!(c.reported().is_empty());
}

#[test]
fn a_link_that_appears_or_changes_under_a_press_is_not_reported() {
    let mut c = Clicked::new("plain words");
    c.press(Point::new(20.0, 290.0), 1);
    c.view.set_markdown("[plain words](u)");
    c.lay_out();
    let on = c.on("u");
    let on = Point::new(20.0, on.y);
    assert_eq!(c.view.link_at_point(on), Some("u"), "setup");
    c.release(on);
    assert!(c.reported().is_empty());

    c.press(on, 1);
    c.view.set_markdown("[plain words](v)");
    c.lay_out();
    c.release(on);
    assert!(c.reported().is_empty());

    // Text added before or after the link meanwhile does not lose the click.
    c.press(on, 1);
    c.view.set_markdown("new\n\n[plain words](v) and\n\nmore");
    c.lay_out();
    let on = *c.all_on("v").iter().find(|p| p.x > 20.0).expect("a point");
    c.release(on);
    assert_eq!(c.reported(), ["v"]);
}

#[test]
fn a_double_click_reports_a_link_once() {
    let mut c = Clicked::new("[text](u)");
    let on = c.on("u");
    for clicks in [1, 2, 3] {
        c.press(on, clicks);
        c.release(on);
    }
    assert_eq!(c.reported(), ["u"]);
    c.press(on, 1);
    c.release(on);
    assert_eq!(c.reported(), ["u", "u"]);
}

/// The last point of the link to `u` and the first of the link to `v` beside
/// it in `markdown`.
fn where_links_meet(markdown: &str) -> (Point, Point) {
    let c = Clicked::new(markdown);
    let first = *c.all_on("u").last().expect("a point");
    let next = |p: &&Point| p.y == first.y;
    (first, *c.all_on("v").iter().find(next).expect("a point"))
}

#[test]
fn fast_clicks_on_different_links_are_all_reported() {
    for table in ["", "| a |\n|---|\n"] {
        let markdown = |second| format!("{table}|[one](u)[two]({second})|");
        let (one, two) = where_links_meet(&markdown("v"));
        for second in ["v", "u"] {
            let mut c = Clicked::new(&markdown(second));
            for (pos, clicks) in [(one, 1), (two, 2), (two, 3), (one, 4)] {
                c.press(pos, clicks);
                c.release(pos);
            }
            assert_eq!(c.reported(), ["u", second, "u"], "{table:?}");
        }
    }
}

#[test]
fn fast_clicks_on_a_link_that_each_click_changes_are_all_reported() {
    let table = |link: &str| format!("| a |\n|---|\n| {link} |");
    // Its address changes, then its text or its picture.
    for links in [
        ["[next](1)", "[next](2)", "[last](2)"].map(str::to_string),
        ["[next](1)", "[next](2)", "[last](2)"].map(table),
        ["[![a](p)](1)", "[![a](p)](2)", "[![a](q)](2)"].map(str::to_string),
    ] {
        let mut c = Clicked::new("");
        for (markdown, (url, clicks)) in links.iter().zip([("1", 1), ("2", 2), ("2", 3)]) {
            c.view.set_markdown(markdown);
            c.lay_out();
            let on = c.on(url);
            c.press(on, clicks);
            c.release(on);
        }
        assert_eq!(c.reported(), ["1", "2", "2"], "{links:?}");
    }
}

#[test]
fn a_double_click_reports_a_link_once_while_the_text_around_it_changes() {
    let link = "[some words that take two rows of a narrow view](u)";
    let mut c = Clicked::new(link);
    let on = c.on("u");
    c.press(on, 1);
    c.release(on);
    // Text comes in below it, and the view gets narrower, so the link wraps.
    c.view.set_markdown(&format!("{link}\n\nmore"));
    c.view.layout(Size::new(200.0, SIZE.height));
    let points = c.all_on("u");
    for (pos, clicks) in [(points[0], 2), (points[points.len() - 1], 3)] {
        c.press(pos, clicks);
        c.release(pos);
    }
    assert_eq!(c.reported(), ["u"]);
}

#[test]
fn a_double_click_that_began_on_another_widget_reports_a_link() {
    let mut c = Clicked::new("[text](u)");
    let on = c.on("u");
    c.press(on, 1);
    c.release(on);
    // The first press of the next double click goes to the widget beside.
    crate::animation::bump_pointer_press_epoch();
    for clicks in [2, 3] {
        c.press(on, clicks);
        c.release(on);
    }
    assert_eq!(c.reported(), ["u", "u"]);
}

#[test]
fn a_click_that_follows_one_that_reported_nothing_is_reported() {
    // Beside the link, then at once on it.
    let mut c = Clicked::new("[text](u)");
    let on = c.on("u");
    let beside = Point::new(on.x - 1.5, on.y);
    assert_eq!(c.view.link_at_point(beside), None, "setup");
    c.click(beside, beside);
    for clicks in [2, 3] {
        c.press(on, clicks);
        c.release(on);
    }
    assert_eq!(c.reported(), ["u"], "once for the clicks on the link");

    // Another link took its place in the order under the first click.
    let mut c = Clicked::new("[text](u)");
    let on = c.on("u");
    c.press(on, 1);
    c.view.set_markdown("[new](v)\n\n[text](u)");
    c.lay_out();
    c.release(on);
    assert!(c.reported().is_empty(), "setup: the first click is dropped");
    let on = c.on("u");
    c.press(on, 2);
    c.release(on);
    assert_eq!(c.reported(), ["u"]);
}

#[test]
fn a_link_that_wraps_is_one_link() {
    let words = "some words of a **link in two** styles ".repeat(4);
    let word = "word/".repeat(40);
    for (text, break_long_words) in [(&words, false), (&word, true)] {
        let mut c = Clicked::new(&format!("[{}](u)", text.trim()));
        c.view.set_break_long_words(break_long_words);
        c.lay_out();
        let (above, below) = c.across_rows(30.0);
        for pos in [above, below] {
            assert_eq!(c.view.link_at_point(pos), Some("u"), "setup");
        }
        c.click(above, below);
        c.click(below, above);
        assert_eq!(c.reported(), ["u", "u"], "{text:?}");
    }
}

#[test]
fn two_links_to_one_address_are_two_links() {
    // On two rows: the first is wider than the view.
    let mut c = Clicked::new(&format!("[{}](u) [two](u)", "w".repeat(80)));
    let (above, below) = c.across_rows(14.0);
    for pos in [above, below] {
        assert_eq!(c.view.link_at_point(pos), Some("u"), "setup");
    }
    c.click(above, below);
    c.click(below, above);
    assert!(c.reported().is_empty(), "on two rows");

    // Side by side: where they meet is where links to two addresses do.
    for between in ["", " "] {
        for table in ["", "| a |\n|---|\n"] {
            let markdown = |second| format!("{table}|[one](u){between}[two]({second})|");
            let (first, second) = where_links_meet(&markdown("v"));
            let mut c = Clicked::new(&markdown("u"));
            c.click(first, second);
            c.click(second, first);
            assert!(c.reported().is_empty(), "{:?}", markdown("u"));
            c.click(second, second);
            assert_eq!(c.reported(), ["u"], "setup");
        }
    }

    // In two cells of a row, and of a column.
    let mut c = Clicked::new("| a | b |\n|---|---|\n| [x](u) | [x](u) |\n| [x](u) | c |");
    let points = c.all_on("u");
    let first = points[0];
    // Points come row by row, so the last ones are in the last row they can be.
    let beside = points.iter().rfind(|p| p.y == first.y);
    let below = points.iter().rfind(|p| p.x == first.x);
    for other in [beside, below] {
        c.click(first, *other.expect("a link in another cell"));
    }
    assert!(c.reported().is_empty(), "in two cells");
}

#[test]
fn the_pieces_of_one_link_are_one_link() {
    let link = "[a **bold *and* slant** `code` ==mark== ++ins++ x^up^ word](u)";
    for markdown in [link.to_string(), format!("| a |\n|---|\n| {link} |")] {
        let mut c = Clicked::new(&markdown);
        let points = c.all_on("u");
        let row: Vec<Point> = points
            .iter()
            .filter(|p| p.y == points[0].y)
            .copied()
            .collect();
        // Every neighbouring pair, so also each pair on two pieces.
        for (n, pair) in row.windows(2).enumerate() {
            c.click(pair[0], pair[1]);
            assert_eq!(c.reported().len(), n + 1, "{markdown:?} at {pair:?}");
        }
        c.click(row[0], row[row.len() - 1]);
        assert_eq!(c.reported().len(), row.len(), "{markdown:?}");
    }
}

#[test]
fn a_press_that_ends_without_a_release_is_forgotten() {
    let mut c = Clicked::new("[text](u)");
    let on = c.on("u");
    c.press(on, 1);
    c.view.on_event(&Event::MouseCaptureLost);
    c.release(on);
    assert!(c.reported().is_empty());
}

#[test]
fn a_click_during_which_the_view_loses_the_keyboard_is_reported() {
    let mut c = Clicked::new("[a link of some words](u)");
    let on = c.on("u");
    c.press(on, 1);
    c.view.on_event(&Event::FocusLost);
    c.release(on);
    assert_eq!(c.reported(), ["u"]);

    // What was a drag before stays one.
    c.press(on, 1);
    let pos = Point::new(on.x + 30.0, on.y);
    c.view.on_event(&Event::MouseMove { pos });
    c.view.on_event(&Event::FocusLost);
    c.release(pos);
    assert_eq!(c.reported(), ["u"], "a drag is no click");
}

#[test]
fn a_drag_from_a_link_back_to_it_selects_and_reports_nothing() {
    let mut c = Clicked::new("[a link of some words](u)");
    let on = c.on("u");
    c.press(on, 1);
    for x in [30.0, 12.0] {
        let pos = Point::new(on.x + x, on.y);
        c.view.on_event(&Event::MouseMove { pos });
    }
    c.release(Point::new(on.x + 12.0, on.y));
    assert!(c.reported().is_empty());
    assert!(!c.view.selected_text().is_empty());
}
