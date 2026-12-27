//! `Table` with frozen columns in other surroundings than a plain window at
//! scale 1: a header clicked at a fractional scale, a solid scroll bar that
//! takes some of the view, a parent that scales or keeps its pixels, and a
//! drag that leaves no room for the edge fades. Reading pixels as columns is
//! `table_frozen.rs`'s; the fixture is `table_fixtures.rs`.

use std::cell::RefCell;
use std::rc::Rc;

use super::table_fixtures::*;
use super::table_frozen::{columns, flat, Picture, IN_BODY, IN_HEADER};
use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult, Modifiers, MouseButton};
use crate::geometry::{Rect, Size};
use crate::widget::{App, BackbufferCache, Widget};
use crate::widgets::scroll_view::{set_scroll_style, ScrollBarKind, ScrollBarStyle};
use crate::widgets::table::Table;
use crate::TransAffine;

/// Holds one widget, drawn `scale` times its size, from kept pixels when it
/// has a cache.
struct Host {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    scale: f64,
    cache: Option<BackbufferCache>,
}

impl Widget for Host {
    fn type_name(&self) -> &'static str {
        "Host"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, b: Rect) {
        self.bounds = b;
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }
    fn layout(&mut self, available: Size) -> Size {
        let inner = Size::new(available.width / self.scale, available.height / self.scale);
        self.children[0].layout(inner);
        self.children[0].set_bounds(Rect::new(0.0, 0.0, inner.width, inner.height));
        available
    }
    fn paint(&mut self, _: &mut dyn DrawCtx) {}
    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }
    fn child_transform(&self) -> Option<TransAffine> {
        (self.scale != 1.0).then(|| TransAffine::new_scaling_uniform(self.scale))
    }
    fn backbuffer_cache_mut(&mut self) -> Option<&mut BackbufferCache> {
        self.cache.as_mut()
    }
    fn mark_dirty(&mut self) {
        if let Some(cache) = &mut self.cache {
            cache.invalidate();
        }
    }
}

/// The column clicked and how far into it, in the header; 0 in the rows.
type Clicks = Rc<RefCell<Vec<(usize, f64)>>>;

/// Four coloured columns of fractional widths, two of them frozen, and the
/// clicks in its header and in its rows.
fn table() -> (Table, Clicks, Clicks) {
    let (header, body) = (Clicks::default(), Clicks::default());
    let (in_header, in_body) = (Rc::clone(&header), Rc::clone(&body));
    let table = flat(Table::builder().columns(columns(&[40.3, 33.0, 190.7, 171.45])))
        .frozen_columns(2)
        .header_height(HEADER_H)
        .rows(uniform(5, 20.0))
        .header_click(Box::new(move |col, x, _| {
            in_header.borrow_mut().push((col, x));
            EventResult::Consumed
        }))
        .sense_click(true)
        .on_row_click(Box::new(move |_, col| {
            in_body.borrow_mut().push((col, 0.0))
        }))
        .build(font());
    (table, header, body)
}

fn click(app: &mut App, x: f64, y: f64) {
    app.on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
    app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
}

/// Scroll the table of `app`, drawn at `scale`, sideways in small steps.
/// Header and rows must show the same columns, the frozen ones stay, and a
/// click go to what is seen. Header clicks keep off the edges, which resize.
fn check_while_scrolling(app: &mut App, scale: f64, header: &Clicks, body: &Clicks) {
    let window = Size::new(W * scale, (HEADER_H + BODY_H) * scale);
    let [header_y, body_y] = [IN_HEADER, IN_BODY].map(|y| (y * scale) as usize);
    let mut unscrolled = None;
    for step in 0..40 {
        app.layout(window);
        let picture = Picture::of(app, scale);
        let seen = picture.runs(body_y);
        assert_eq!(picture.runs(header_y), seen, "scale {scale}, step {step}");
        let stay = [seen[0], seen[1], (0, seen[2].1)];
        assert_eq!(*unscrolled.get_or_insert(stay), stay, "step {step}");
        for (i, &(col, from)) in seen.iter().enumerate() {
            let from = from as f64;
            click(app, from + 0.5, body_y as f64);
            assert_eq!(body.take(), [(col, 0.0)], "scale {scale} at {from}");
            let end = seen.get(i + 1).map_or(window.width, |next| next.1 as f64);
            let middle = (from + end) / 2.0;
            if (end - middle) / scale <= 6.0 {
                continue;
            }
            click(app, middle, header_y as f64);
            let clicked = header.take();
            let cols: Vec<_> = clicked.iter().map(|c| c.0).collect();
            assert_eq!(cols, [col], "scale {scale} at {middle}");
            // A frozen column is seen from its left edge on.
            if col < 2 {
                let into = (middle - from) / scale;
                assert!((clicked[0].1 - into).abs() < 1e-3, "scale {scale}");
            }
        }
        app.on_mouse_wheel_xy(window.width / 2.0, body_y as f64, -4.0 / 40.0, 0.0);
    }
}

#[test]
fn header_clicks_go_to_the_column_seen_at_a_fractional_scale() {
    for scale in [1.0, 1.5, 1.75] {
        crate::device_scale::set_device_scale(scale);
        let (table, header, body) = table();
        let mut app = App::new(Box::new(table));
        check_while_scrolling(&mut app, scale, &header, &body);
    }
    crate::device_scale::set_device_scale(1.0);
}

#[test]
fn a_host_that_scales_or_keeps_its_pixels_changes_nothing() {
    for (scale, kept) in [(1.5, false), (0.75, false), (1.0, true), (1.5, true)] {
        let (table, header, body) = table();
        let mut app = App::new(Box::new(Host {
            bounds: Rect::default(),
            children: vec![Box::new(table)],
            scale,
            cache: kept.then(BackbufferCache::new),
        }));
        check_while_scrolling(&mut app, scale, &header, &body);
    }
}

fn solid_bars(width: f64) {
    set_scroll_style(ScrollBarStyle {
        bar_width: width,
        floating_width: width,
        outer_margin: 0.0,
        inner_margin: 0.0,
        kind: ScrollBarKind::Solid,
        edge_guard: 0.0,
        fade_strength: 1.0,
        ..ScrollBarStyle::default()
    });
}

/// The room left for the scrolled columns is counted without the bar.
#[test]
fn a_solid_scroll_bar_takes_from_the_room_for_the_others() {
    const BAR: f64 = 15.0;
    solid_bars(BAR);
    for (room, stays) in [(48.0, true), (47.0, false)] {
        let widths = columns(&[W - BAR - room, 200.0, 100.0]);
        let mut t = TableHarness::configured(uniform(50, 20.0), widths, |b| b.frozen_columns(1));
        t.scroll_right(80.0);
        let texts = t.record().text_clips;
        for name in ["H0", "r0c0"] {
            let x = texts.iter().find(|c| c.0 == name).unwrap().1 .0;
            assert_eq!(x == 0.0, stays, "{name} with {room} left");
        }
    }
}

/// Without room between the frozen columns and the end of the view, nothing
/// is painted for the fades there.
#[test]
fn fades_without_room_are_not_painted() {
    solid_bars(15.0);
    let fade = Color::rgb(0.25, 0.5, 0.75);
    let widths = columns(&[80.0, 300.0, 300.0]);
    let mut t = TableHarness::configured(uniform(50, 20.0), widths, |b| {
        b.frozen_columns(1).fade_color(fade)
    });
    t.scroll_right(100.0);
    // The fades at the sides are painted as upright strips.
    let strips = |t: &mut TableHarness| {
        let fills = t.record().fills;
        let of_fade = |c: &Color| (c.r, c.g, c.b) == (fade.r, fade.g, fade.b);
        let upright = |b: (f64, f64, f64, f64)| b.2 - b.0 < 2.0;
        let is_strip = |op: &&_| {
            let op: &super::paint_recorder::PaintOp = op;
            of_fade(&op.color) && op.bounds.is_some_and(upright)
        };
        fills.iter().filter(is_strip).count()
    };
    assert!(strips(&mut t) > 0);
    t.press(80.0, IN_HEADER);
    t.move_to(290.0, IN_HEADER);
    t.layout();
    assert_eq!(strips(&mut t), 0);
}
