//! `Table` tests for frozen columns: what is painted where, in pixels, and
//! what clicks, hover and drags report while the table is scrolled sideways.
//!
//! The fixture is `table_fixtures.rs`. For the pixels, [`flat`] has every cell
//! of a column, header included, filled with the column's own colour, and
//! [`runs`] reads which column is seen where along one line of the window.
//! Lines and fades only shade a colour, so they do not change the reading.
//! Other hosts and scroll bars around the table are in `table_frozen_views.rs`.

use super::paint_recorder::PaintRecorder;
use super::table_fixtures::*;
use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::event::{Modifiers, MouseButton};
use crate::framebuffer::Framebuffer;
use crate::geometry::Size;
use crate::gfx_ctx::GfxCtx;
use crate::widget::App;
use crate::widgets::scroll_view::{set_scroll_style, ScrollBarStyle};
use crate::widgets::table::{Table, TableBuilder, TableColumn, MIN_COL_W};
use crate::widgets::{FlexRow, SizedBox};

/// Red, green, blue, yellow.
const COLORS: [(u8, u8, u8); 4] = [(255, 0, 0), (0, 255, 0), (0, 0, 255), (255, 255, 0)];
/// Four resizable columns, 550 px in a view of 300.
const WIDTHS: [f64; 4] = [80.0, 120.0, 200.0, 150.0];
/// Heights in the window, Y-down.
pub(super) const IN_HEADER: f64 = 11.0;
pub(super) const IN_BODY: f64 = HEADER_H + 10.0;

pub(super) fn columns(widths: &[f64]) -> Vec<TableColumn> {
    let column = |w: &f64| TableColumn::exact(*w).resizable(true);
    widths.iter().map(column).collect()
}

fn frozen(count: usize) -> TableHarness {
    TableHarness::configured(uniform(50, 20.0), columns(&WIDTHS), |b| {
        b.frozen_columns(count)
    })
}

/// Fill every cell with its column's colour, with no edge fades.
pub(super) fn flat(b: TableBuilder) -> TableBuilder {
    set_scroll_style(ScrollBarStyle {
        fade_strength: 0.0,
        ..ScrollBarStyle::default()
    });
    let fill = |col: usize, r: crate::geometry::Rect, ctx: &mut dyn DrawCtx| {
        let (red, green, blue) = COLORS[col];
        ctx.set_fill_color(Color::from_rgb8(red, green, blue));
        ctx.begin_path();
        ctx.rect(r.x, r.y, r.width, r.height);
        ctx.fill();
    };
    b.header_painter(Box::new(move |info, ctx| fill(info.col, info.rect, ctx)))
        .cell_painter(Box::new(move |info, ctx| fill(info.col, info.rect, ctx)))
}

/// The window painted at `scale`, as rows of RGB from the top.
pub(super) struct Picture {
    width: usize,
    pixels: Vec<u8>,
}

impl Picture {
    pub(super) fn of(app: &mut App, scale: f64) -> Self {
        let width = (W * scale).round() as usize;
        let height = ((HEADER_H + BODY_H) * scale).round() as usize;
        let mut fb = Framebuffer::new(width as u32, height as u32);
        app.paint(&mut GfxCtx::new(&mut fb));
        Self {
            width,
            pixels: fb.pixels_flipped(),
        }
    }

    fn at(&self, x: usize, y: usize) -> (u8, u8, u8) {
        let i = (y * self.width + x) * 4;
        (self.pixels[i], self.pixels[i + 1], self.pixels[i + 2])
    }

    /// The columns seen along the device row `y`, each with the pixel it
    /// starts at.
    pub(super) fn runs(&self, y: usize) -> Vec<(usize, usize)> {
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for x in 0..self.width {
            let (r, g, b) = self.at(x, y);
            let (low, high) = (r.min(g).min(b), r.max(g).max(b));
            let middle = low + (high - low) / 2;
            let seen = [r, g, b].map(|c| if c > middle { 255 } else { 0 });
            let col = COLORS
                .iter()
                .position(|c| [c.0, c.1, c.2] == seen)
                .unwrap_or_else(|| panic!("pixel {x},{y} is {r},{g},{b}"));
            if runs.last().map(|run| run.0) != Some(col) {
                runs.push((col, x));
            }
        }
        runs
    }
}

/// What is seen along the header and along the first row, at scale 1.
fn seen(t: &mut TableHarness) -> [Vec<(usize, usize)>; 2] {
    let picture = Picture::of(&mut t.app, 1.0);
    [IN_HEADER, IN_BODY].map(|y| picture.runs(y as usize))
}

// ── Painting ────────────────────────────────────────────────────────────────

#[test]
fn frozen_columns_stay_and_the_others_scroll_under_them() {
    let table = || {
        TableHarness::configured(uniform(50, 20.0), columns(&WIDTHS), |b| {
            flat(b).frozen_columns(1)
        })
    };
    for (offset, expected) in [
        (0.0, vec![(0, 0), (1, 80), (2, 200)]),
        (40.0, vec![(0, 0), (1, 80), (2, 160)]),
        (119.0, vec![(0, 0), (1, 80), (2, 81), (3, 281)]),
        (120.0, vec![(0, 0), (2, 80), (3, 280)]),
        (250.0, vec![(0, 0), (2, 80), (3, 150)]),
    ] {
        let mut t = table();
        t.scroll_right(offset);
        assert_eq!(seen(&mut t), [expected.clone(), expected], "at {offset}");
    }
    // Scrolled down as well, the rows go on the same way.
    let mut t = table();
    t.scroll_to_offset(500.0);
    t.scroll_right(40.0);
    assert_eq!(seen(&mut t)[1], [(0, 0), (1, 80), (2, 160)]);
}

/// The painters get the place a cell is painted at, in the space they always
/// had: content x, which is view x plus the offset.
#[test]
fn painters_are_told_where_the_cell_is() {
    let mut t = frozen(2);
    t.scroll_right(160.0);
    let first: Vec<_> = t.paint().into_iter().filter(|c| c.row == 0).collect();
    let places: Vec<_> = first
        .iter()
        .map(|c| (c.col, c.rect.x, c.rect.width, c.rect.y))
        .collect();
    assert_eq!(
        places,
        [
            (0, 160.0, 80.0, 980.0),
            (1, 240.0, 120.0, 980.0),
            (2, 200.0, 200.0, 980.0),
            (3, 400.0, 150.0, 980.0),
        ]
    );
    let rec = t.record();
    let at = |name: &str| {
        rec.text_clips
            .iter()
            .find(|(s, ..)| s == name)
            .unwrap()
            .1
             .0
    };
    for (header, cell, x) in [
        ("H0", "r0c0", 0.0),
        ("H1", "r0c1", 80.0),
        ("H2", "r0c2", 40.0),
        ("H3", "r0c3", 240.0),
    ] {
        assert_eq!((at(header), at(cell)), (x, x));
    }
}

#[test]
fn cells_wholly_under_the_frozen_columns_are_not_painted() {
    let mut t = frozen(1);
    let painted = |t: &mut TableHarness| -> Vec<usize> {
        let cells = t.paint();
        cells.iter().filter(|c| c.row == 0).map(|c| c.col).collect()
    };
    t.scroll_right(119.0);
    assert_eq!(painted(&mut t), [0, 1, 2, 3], "one pixel shows");
    t.scroll_right(1.0);
    assert_eq!(painted(&mut t), [0, 2, 3]);
    let rec = t.record();
    let named = |name| rec.text_clips.iter().any(|(s, ..)| s == name);
    assert!(named("H0") && !named("H1") && named("H2"));
}

/// At a fractional scale and with fractional widths, the frozen columns are
/// painted alike at every offset, the header has the rows' edges to the pixel,
/// and a click goes to the column seen under it.
#[test]
fn fractional_widths_and_scale_keep_everything_on_the_same_pixels() {
    const WIDTHS: [f64; 4] = [40.3, 33.0, 190.7, 171.45];
    for scale in [1.0, 1.5, 1.75] {
        // The second table starts between device pixels.
        for left in [0.0, 3.0] {
            crate::device_scale::set_device_scale(scale);
            let clicks = std::rc::Rc::new(std::cell::Cell::new(None));
            let clicked = clicks.clone();
            let table = flat(Table::builder().columns(columns(&WIDTHS)))
                .frozen_columns(2)
                .header_height(HEADER_H)
                .rows(uniform(5, 20.0))
                .sense_click(true)
                .on_row_click(Box::new(move |_, col| clicked.set(Some(col))))
                .build(font());
            let row = FlexRow::new()
                .with_gap(0.0)
                .add(Box::new(SizedBox::new().with_width(left)))
                .add_flex(Box::new(table), 1.0);
            let mut app = App::new(Box::new(row));
            let window = Size::new(W * scale, (HEADER_H + BODY_H) * scale);
            let [header_y, body_y] = [IN_HEADER, IN_BODY].map(|y| (y * scale) as usize);
            // Halves snap down.
            let first = (left * scale - 0.5).ceil() as usize;
            let mut unscrolled = None;
            for step in 0..60 {
                app.layout(window);
                let picture = Picture::of(&mut app, scale);
                let line = |y: usize| {
                    let picture = Picture {
                        width: picture.width - first,
                        pixels: (first..picture.width)
                            .flat_map(|x| {
                                let (r, g, b) = picture.at(x, y);
                                [r, g, b, 255]
                            })
                            .collect(),
                    };
                    picture.runs(0)
                };
                let (header, body) = (line(header_y), line(body_y));
                assert_eq!(header, body, "scale {scale}, left {left}, step {step}");
                let stay = [body[0], body[1], (0, body[2].1)];
                assert_eq!(*unscrolled.get_or_insert(stay), stay, "step {step}");
                for (col, x) in &body {
                    // The middle of the first pixel the column is seen in.
                    let (x, y) = ((first + x) as f64 + 0.5, body_y as f64);
                    app.on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
                    app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
                    assert_eq!(clicks.take(), Some(*col), "scale {scale} at {x}");
                }
                app.on_mouse_wheel_xy(150.0, 100.0, -3.0 / 40.0, 0.0);
            }
        }
    }
    crate::device_scale::set_device_scale(1.0);
}

/// The strokes across the header and down the rows, `(x, colour)` each.
fn lines(rec: &PaintRecorder) -> [Vec<(f64, Color)>; 2] {
    [true, false].map(|in_header| {
        rec.strokes
            .iter()
            .filter_map(|op| op.bounds.map(|b| (b, op.color)))
            .filter(|(b, _)| b.0 == b.2 && (b.1 >= BODY_H) == in_header)
            .map(|(b, color)| (b.0, color))
            .collect()
    })
}

#[test]
fn dividers_stop_at_the_frozen_edge_which_is_stronger_while_scrolled() {
    for bands in [false, true] {
        let mut t = TableHarness::configured(
            uniform(50, 20.0),
            WIDTHS.map(TableColumn::exact).to_vec(),
            |b| {
                let b = b.frozen_columns(1);
                if bands {
                    b.row_bands([Color::rgb(0.2, 0.2, 0.2); 2], 4.0, true)
                } else {
                    b
                }
            },
        );
        let at = |lines: &[(f64, Color)]| lines.iter().map(|l| l.0).collect::<Vec<_>>();
        let [header, body] = lines(&t.record());
        assert_eq!(at(&header), [80.0, 200.0, 400.0]);
        let all: &[f64] = if bands { &[] } else { &[80.0, 200.0, 400.0] };
        assert_eq!(at(&body), all);
        let resting = header[0].1;
        assert_eq!(resting, header[1].1, "like the others at rest");

        t.scroll_right(120.0);
        let [header, body] = lines(&t.record());
        assert_eq!(at(&header), [80.0, 280.0], "column 1's is hidden");
        let all: &[f64] = if bands { &[80.0] } else { &[80.0, 280.0] };
        assert_eq!(at(&body), all);
        assert!(header[0].1.a > resting.a);
        assert_eq!(header[0].1, body[0].1);
        if !bands {
            assert!(body[0].1.a > body[1].1.a);
        }
    }
}

/// Row backgrounds go on across all columns, under the frozen ones too.
#[test]
fn bands_span_the_whole_row() {
    let bands = [Color::rgb(1.0, 0.0, 0.0), Color::rgb(0.0, 1.0, 0.0)];
    let mut t = TableHarness::configured(uniform(2, 50.0), columns(&WIDTHS), |b| {
        flat(b)
            .cell_painter(Box::new(|_, _| {}))
            .row_bands(bands, 0.0, true)
            .frozen_columns(1)
    });
    t.scroll_right(120.0);
    let picture = Picture::of(&mut t.app, 1.0);
    for (y, col) in [(30, 0), (80, 1), (130, 0), (180, 1)] {
        assert_eq!(picture.runs(HEADER_H as usize + y), [(col, 0)]);
    }
    let rec = t.record();
    let sides: Vec<_> = rec
        .fills
        .iter()
        .filter(|op| bands.contains(&op.color))
        .filter_map(|op| op.bounds)
        .filter(|b| b.3 <= BODY_H)
        .map(|b| (b.0, b.2))
        .collect();
    assert_eq!(sides, [(-120.0, 430.0); 4], "two empty, two rows");
}

#[test]
fn the_left_fade_starts_at_the_frozen_edge() {
    let picture = |offset: f64| {
        let mut t = TableHarness::configured(uniform(50, 20.0), columns(&WIDTHS), |b| {
            flat(b)
                .frozen_columns(1)
                .fade_color(Color::rgb(1.0, 1.0, 1.0))
        });
        set_scroll_style(ScrollBarStyle {
            fade_strength: 1.0,
            ..ScrollBarStyle::default()
        });
        t.layout();
        t.scroll_right(offset);
        Picture::of(&mut t.app, 1.0)
    };
    let (rest, scrolled) = (picture(0.0), picture(40.0));
    // Between the top and bottom fades. The edge's own line is at 80.
    let y = HEADER_H as usize + 90;
    for x in 0..79 {
        assert_eq!(scrolled.at(x, y), rest.at(x, y), "at {x}");
        assert_eq!(scrolled.at(x, y), (255, 0, 0), "at {x}");
    }
    let faded = |x: usize| scrolled.at(x, y).0;
    assert!(faded(82) > 200 && faded(90) > 80 && faded(102) == 0);
    assert_eq!(rest.at(82, y), (0, 255, 0), "nothing hidden on the left");
}

// ── Pointer ─────────────────────────────────────────────────────────────────

#[test]
fn clicks_and_hover_go_to_the_cell_seen() {
    let mut t = frozen(1);
    t.scroll_right(160.0);
    // Column 1 is wholly hidden: content x is 160 more than the pointer's.
    for (x, col) in [(5.0, 0), (79.0, 0), (80.0, 2), (239.0, 2), (240.0, 3)] {
        assert_eq!(t.click_in_body(x, 30.0), [(1, col)], "at {x}");
        t.move_in_body(x, 50.0);
        assert_eq!(t.hovered_row(), Some(2), "at {x}");
        t.move_in_body(x, 10.0);
        assert_eq!(t.hovered_row(), Some(0), "at {x}");
    }
}

#[test]
fn header_clicks_report_the_column_seen_and_the_place_in_it() {
    let mut t = frozen(1);
    t.scroll_right(160.0);
    for x in [30.0, 90.0, 250.0] {
        t.click(x, IN_HEADER);
    }
    let clicks: Vec<_> = t.header_clicks.borrow().clone();
    let expected = [(0, 30.0), (2, 50.0), (3, 10.0)];
    for ((col, x, y), (want, at)) in clicks.iter().zip(expected) {
        assert_eq!((*col, *y), (want, IN_HEADER));
        assert!((x - at).abs() < 1e-3, "{x} for {at}");
    }
    assert_eq!(clicks.len(), 3);
}

/// Where the right edge of `col` is painted, in view x.
fn edge(t: &mut TableHarness, col: usize) -> f64 {
    let rec = t.record();
    let name = format!("H{col}");
    let left = rec.text_clips.iter().find(|(s, ..)| *s == name).unwrap().1;
    let cells = t.paint();
    left.0 + cells.iter().find(|c| c.col == col).unwrap().rect.width
}

/// Drag along `path` from its first place, checking after every step that the
/// edge of `col` is under the pointer.
fn drag_edge(t: &mut TableHarness, col: usize, path: &[f64]) {
    t.press(path[0], IN_HEADER);
    for x in path {
        // Twice in place, for what one layout does to the next move.
        for _ in 0..2 {
            t.move_to(*x, IN_HEADER);
            t.layout();
            assert_eq!(edge(t, col), *x, "column {col}'s edge");
        }
    }
    let end = *path.last().unwrap();
    t.release(end, IN_HEADER);
    t.layout();
}

fn widths(t: &TableHarness) -> Vec<f64> {
    t.overrides.borrow().iter().map(|w| w.unwrap()).collect()
}

#[test]
fn both_kinds_of_column_resize_while_scrolled() {
    let mut t = frozen(1);
    t.scroll_right(160.0);
    drag_edge(&mut t, 0, &[80.0, 90.0, 110.0]);
    assert_eq!(widths(&t), [110.0, 120.0, 200.0, 150.0]);
    // Column 2 now ends at 430 of the content.
    drag_edge(&mut t, 2, &[270.0, 240.0, 290.0]);
    assert_eq!(widths(&t), [110.0, 120.0, 220.0, 150.0]);
    assert!(t.header_clicks.borrow().is_empty());
}

#[test]
fn an_edge_under_the_frozen_columns_cannot_be_grabbed() {
    let mut t = frozen(1);
    // Column 1 ends at 200 of the content: at 40, over frozen column 0.
    t.scroll_right(160.0);
    t.press(40.0, IN_HEADER);
    t.move_to(60.0, IN_HEADER);
    t.release(60.0, IN_HEADER);
    assert_eq!(*t.overrides.borrow(), [None; 4]);
    assert_eq!(t.header_clicks.borrow().len(), 1);
}

/// With both edges in reach the nearer one is grabbed, but from over the
/// frozen column only its own.
#[test]
fn beside_the_frozen_edge_the_nearer_edge_is_grabbed() {
    // Column 1 ends at 200 of the content, painted at 83.
    for (x, col) in [(79.0, 0), (80.0, 0), (81.0, 0), (82.0, 1), (85.0, 1)] {
        let mut t = frozen(1);
        t.scroll_right(117.0);
        t.press(x, IN_HEADER);
        t.move_to(x + 30.0, IN_HEADER);
        let mut expected = WIDTHS;
        expected[col] += 30.0;
        assert_eq!(widths(&t), expected, "from {x}");
    }
    // Coming exactly under the frozen edge, it is hidden.
    let mut t = frozen(1);
    t.scroll_right(120.0);
    t.press(82.0, IN_HEADER);
    t.move_to(112.0, IN_HEADER);
    assert_eq!(widths(&t), [110.0, 120.0, 200.0, 150.0]);
}

/// From over a frozen column that does not resize, the scrolled edge just
/// beside it is not grabbed either.
#[test]
fn a_scrolled_edge_is_not_grabbed_from_over_a_frozen_column() {
    for (x, grabbed) in [(79.0, false), (80.0, true)] {
        let mut columns = columns(&WIDTHS);
        columns[0].resizable = false;
        let mut t = TableHarness::configured(uniform(50, 20.0), columns, |b| b.frozen_columns(1));
        // Column 1's edge shows at 83.
        t.scroll_right(117.0);
        t.click(x, IN_HEADER);
        assert_eq!(t.overrides.borrow()[1].is_some(), grabbed, "from {x}");
    }
}

/// Scrolling during a drag moves the scrolled columns, not the frozen one
/// whose edge is held.
#[test]
fn scrolling_during_a_drag_leaves_a_frozen_edge_at_the_pointer() {
    let mut t = frozen(1);
    t.scroll_right(40.0);
    t.press(80.0, IN_HEADER);
    t.scroll_right(80.0);
    t.move_to(100.0, IN_HEADER);
    t.layout();
    assert_eq!(edge(&mut t, 0), 100.0);
    assert_eq!(widths(&t), [100.0, 120.0, 200.0, 150.0]);
}

/// Narrowing a column shortens the scroll range. At its end the offset would
/// give way and take the edge from the pointer.
#[test]
fn narrowing_at_the_end_of_the_scroll_range_keeps_the_edge_at_the_pointer() {
    for (col, path) in [
        (2, [150.0, 140.0, 110.0, 130.0]),
        (0, [80.0, 70.0, 30.0, 40.0]),
    ] {
        let mut t = frozen(1);
        t.scroll_right(1000.0);
        assert_eq!(edge(&mut t, 3), W, "at the end");
        drag_edge(&mut t, col, &path);
        assert_eq!(edge(&mut t, 3), W, "and again after the release");
        let mut expected = WIDTHS;
        expected[col] += path[3] - path[0];
        assert_eq!(widths(&t), expected);
    }
}

/// Scrolling during a drag moves the end of the range the edge is held at,
/// also when the table was not scrolled at the press.
#[test]
fn narrowing_after_scrolling_during_a_drag_keeps_the_edge_at_the_pointer() {
    for count in [0, 1] {
        for before in [0.0, 40.0] {
            let mut t =
                TableHarness::configured(uniform(50, 20.0), columns(&[80.0, 120.0, 200.0]), |b| {
                    b.frozen_columns(count)
                });
            t.scroll_right(before);
            t.press(200.0 - before, IN_HEADER);
            t.scroll_right(1000.0);
            for x in [90.0, 90.0, 85.0, 85.0, 95.0, 90.0] {
                t.move_to(x, IN_HEADER);
                t.layout();
                assert_eq!(edge(&mut t, 1), x, "{count} frozen, from {before}");
            }
            t.release(90.0, IN_HEADER);
            t.layout();
            assert_eq!(widths(&t), [80.0, 110.0, 200.0]);
            assert_eq!(edge(&mut t, 2), W, "at the new end");
        }
    }
}

/// A window that loses the pointer in the middle of a drag gets no release.
#[test]
fn a_cancelled_drag_ends_as_a_release_does() {
    let mut t = frozen(1);
    t.scroll_right(160.0);
    t.press(80.0, IN_HEADER);
    t.move_to(270.0, IN_HEADER);
    t.layout();
    t.app.on_window_deactivated();
    t.layout();
    assert_eq!(edge(&mut t, 0), 270.0, "still there");
    t.move_to(100.0, IN_HEADER);
    t.layout();
    assert_eq!(widths(&t)[0], 270.0, "no button is down");
    t.scroll_right(100.0);
    assert!(!stays(&mut t), "no longer frozen, for want of room");
}

#[test]
fn a_frozen_column_stops_at_the_minimum_width() {
    let mut t = frozen(1);
    t.scroll_right(100.0);
    t.press(80.0, IN_HEADER);
    t.move_to(5.0, IN_HEADER);
    t.layout();
    assert_eq!(widths(&t)[0], MIN_COL_W);
    t.move_to(40.0, IN_HEADER);
    assert_eq!(widths(&t)[0], 40.0);
}

// ── Too little room ─────────────────────────────────────────────────────────

/// Whether column 0 stays in place when the table is scrolled sideways.
fn stays(t: &mut TableHarness) -> bool {
    let rec = t.record();
    let find = |s: &str| rec.text_clips.iter().find(|c| c.0 == s).unwrap().1 .0;
    assert_eq!(find("H0"), find("r0c0"));
    find("H0") == 0.0
}

#[test]
fn nothing_is_frozen_without_room_for_the_others() {
    for (width, kept) in [(252.0, true), (253.0, false), (400.0, false)] {
        let mut t =
            TableHarness::configured(uniform(50, 20.0), columns(&[width, 200.0, 100.0]), |b| {
                b.frozen_columns(1)
            });
        t.scroll_right(80.0);
        assert_eq!(stays(&mut t), kept, "{width} wide");
        let seen = if kept { 0 } else { usize::from(width < 380.0) };
        assert_eq!(t.click_in_body(251.0, 10.0), [(0, seen)], "{width} wide");
    }
    // A wider window has room again.
    let mut t = TableHarness::configured(uniform(50, 20.0), columns(&[260.0, 200.0, 100.0]), |b| {
        b.frozen_columns(1)
    });
    t.scroll_right(80.0);
    assert!(!stays(&mut t));
    t.app.layout(Size::new(310.0, HEADER_H + BODY_H));
    assert!(stays(&mut t));
}

/// Dragging a frozen column until the others have no room does not unfreeze
/// it under the pointer. On the release the table goes to its left end, where
/// that column is painted at the same place.
#[test]
fn a_drag_that_takes_the_room_does_not_jump() {
    let mut t = frozen(1);
    t.scroll_right(160.0);
    drag_edge(&mut t, 0, &[80.0, 240.0, 252.0, 260.0, 290.0, 270.0]);
    assert_eq!(widths(&t)[0], 270.0);
    assert_eq!(edge(&mut t, 0), 270.0, "still there");
    t.scroll_right(100.0);
    assert!(!stays(&mut t), "but no longer frozen");
}

/// Nor does a drag that makes room freeze the columns before its release.
#[test]
fn a_drag_that_makes_room_does_not_jump() {
    let mut t = TableHarness::configured(uniform(50, 20.0), columns(&[280.0, 200.0, 200.0]), |b| {
        b.frozen_columns(1)
    });
    t.scroll_right(40.0);
    drag_edge(&mut t, 0, &[240.0, 200.0, 100.0, 120.0]);
    assert_eq!(widths(&t)[0], 160.0);
    assert!(stays(&mut t), "frozen from the release on");
    t.scroll_right(40.0);
    assert!(stays(&mut t));
}

// ── Counts at the limits ────────────────────────────────────────────────────

/// All columns frozen is the same as none: there is nothing to scroll under
/// them, and when they do not fit they have to scroll.
#[test]
fn freezing_all_columns_or_more() {
    for count in [4, 9] {
        let mut t = frozen(count);
        assert_eq!(t.click_in_body(100.0, 10.0), [(0, 1)]);
        t.scroll_right(160.0);
        assert!(!stays(&mut t), "too wide to stay");
        assert_eq!(t.click_in_body(100.0, 10.0), [(0, 2)]);
    }
    let mut t =
        TableHarness::configured(uniform(50, 20.0), fitted_columns(), |b| b.frozen_columns(3));
    t.scroll_right(160.0);
    assert!(stays(&mut t));
    assert_eq!(t.click_in_body(100.0, 10.0), [(0, 1)]);
}

#[test]
fn freezing_none_paints_the_same_as_not_asking() {
    let paint = |ask: bool| {
        let mut t =
            TableHarness::configured(uniform(50, 20.0), columns(&[90.3, 200.7, 300.0]), |b| {
                if ask {
                    b.frozen_columns(0)
                } else {
                    b
                }
            });
        t.scroll_right(120.0);
        let cells = t.paint();
        let first: Vec<_> = cells[..3]
            .iter()
            .map(|c| (c.rect.x, c.rect.width))
            .collect();
        assert_eq!(first, [(0.0, 90.3), (90.3, 200.7), (291.0, 300.0)]);
        (cells, Picture::of(&mut t.app, 1.0).pixels)
    };
    assert!(paint(true) == paint(false));
}

/// A press on the sideways bar's track goes a page of what scrolls, so no
/// column is passed over unseen.
#[test]
fn paging_sideways_goes_by_the_scrolled_part_of_the_view() {
    for (count, page) in [(0, W - 16.0), (1, W - 80.0 - 16.0)] {
        let mut t = TableHarness::configured(
            uniform(3, 20.0),
            columns(&[80.0, 400.0, 400.0, 400.0]),
            |b| b.frozen_columns(count),
        );
        t.paint();
        t.click(250.0, HEADER_H + BODY_H - 8.0);
        t.layout();
        let clipped = t.record().text_clips;
        let x = clipped.iter().find(|c| c.0 == "r0c2").unwrap().1 .0;
        assert_eq!(x, 480.0 - page, "{count} frozen");
    }
}
