//! Unit tests for [`AnchorPicker`](super::AnchorPicker), split out of
//! `anchor_picker.rs` (pulled in via `#[path]` as a child module so the
//! tests can reach private state). The App-level tooltip test is
//! `crate::tests::anchor_picker_tooltip`.

use super::*;
use crate::event::Modifiers;
use crate::tests::paint_recorder::PaintRecorder;
use crate::theme::current_visuals;
use std::cell::RefCell;

use AnchorSide::{Center as C, End as E, Start as S};

/// The picker under test, its selection cell, and every value `on_change` got.
type Harness = (
    AnchorPicker,
    Rc<Cell<AnchorChoice>>,
    Rc<RefCell<Vec<AnchorChoice>>>,
);

fn picker(start: AnchorChoice) -> Harness {
    let cell = Rc::new(Cell::new(start));
    let fired = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&fired);
    let mut p = AnchorPicker::new(Rc::clone(&cell)).on_change(move |c| log.borrow_mut().push(c));
    p.layout(Size::new(200.0, 200.0));
    (p, cell, fired)
}

fn center(r: Rect) -> Point {
    Point::new(r.x + r.width * 0.5, r.y + r.height * 0.5)
}

fn click(p: &mut AnchorPicker, pos: Point) -> EventResult {
    let m = Modifiers::default();
    let _ = p.on_event(&Event::MouseDown {
        pos,
        button: MouseButton::Left,
        modifiers: m,
    });
    p.on_event(&Event::MouseUp {
        pos,
        button: MouseButton::Left,
        modifiers: m,
    })
}

fn key(p: &mut AnchorPicker, k: Key) -> EventResult {
    p.on_event(&Event::KeyDown {
        key: k,
        modifiers: Modifiers::default(),
    })
}

#[test]
fn fits_a_property_row_and_cells_do_not_overlap() {
    let (mut p, _, _) = picker(AnchorChoice::CENTER);
    let size = p.layout(Size::new(300.0, 300.0));
    assert_eq!(size, Size::new(24.0, 24.0));
    assert_eq!(p.measure_min_height(300.0), 24.0);
    let rects: Vec<Rect> = AnchorChoice::ALL.iter().map(|c| p.cell_rect(*c)).collect();
    for r in &rects {
        assert!(r.x >= 0.0 && r.y >= 0.0 && r.x + r.width <= 24.0 && r.y + r.height <= 24.0);
        assert!(r.width >= 5.0, "cells stay big enough to see: {r:?}");
    }
    for (i, a) in rects.iter().enumerate() {
        for b in &rects[i + 1..] {
            let apart = a.x + a.width <= b.x
                || b.x + b.width <= a.x
                || a.y + a.height <= b.y
                || b.y + b.height <= a.y;
            assert!(apart, "{a:?} overlaps {b:?}");
        }
    }
}

#[test]
fn top_row_is_v_end_and_left_column_is_h_start() {
    let (p, _, _) = picker(AnchorChoice::CENTER);
    let top_left = p.cell_rect(AnchorChoice::new(S, E));
    let bottom_right = p.cell_rect(AnchorChoice::new(E, S));
    assert!(top_left.y > bottom_right.y, "v End is above v Start (Y-up)");
    assert!(top_left.x < bottom_right.x, "h Start is left of h End");
    assert_eq!(
        AnchorChoice::ALL[0],
        AnchorChoice::new(S, E),
        "reading order starts top left"
    );
    assert_eq!(AnchorChoice::ALL[8], AnchorChoice::new(E, S));
}

#[test]
fn clicking_each_cell_selects_it_and_fires_once() {
    let (mut p, cell, fired) = picker(AnchorChoice::CENTER);
    for c in AnchorChoice::ALL {
        let r = p.cell_rect(c);
        assert_eq!(click(&mut p, center(r)), EventResult::Consumed);
        assert_eq!(cell.get(), c);
    }
    // Reading order never repeats a cell, so every click is a change.
    assert_eq!(*fired.borrow(), AnchorChoice::ALL.to_vec());
    let r = p.cell_rect(AnchorChoice::new(E, S));
    click(&mut p, center(r));
    assert_eq!(
        fired.borrow().len(),
        9,
        "re-picking the selected cell fires nothing"
    );
}

#[test]
fn a_click_in_the_gap_picks_the_nearest_third() {
    let (mut p, cell, _) = picker(AnchorChoice::CENTER);
    // Just right of the top-left cell, inside the first third.
    let r = p.cell_rect(AnchorChoice::new(S, E));
    click(&mut p, Point::new(r.x + r.width + 0.5, r.y + 1.0));
    assert_eq!(cell.get(), AnchorChoice::new(S, E));
    // The corner pixel of the widget belongs to the corner cell.
    click(&mut p, Point::new(0.0, 0.0));
    assert_eq!(cell.get(), AnchorChoice::new(S, S));
}

#[test]
fn releasing_on_another_cell_cancels_the_pick() {
    let (mut p, cell, fired) = picker(AnchorChoice::CENTER);
    let m = Modifiers::default();
    let from = center(p.cell_rect(AnchorChoice::new(S, S)));
    let to = center(p.cell_rect(AnchorChoice::new(E, E)));
    p.on_event(&Event::MouseDown {
        pos: from,
        button: MouseButton::Left,
        modifiers: m,
    });
    p.on_event(&Event::MouseUp {
        pos: to,
        button: MouseButton::Left,
        modifiers: m,
    });
    assert_eq!(cell.get(), AnchorChoice::CENTER);
    assert!(fired.borrow().is_empty());
}

#[test]
fn arrows_move_the_selection_and_clamp_at_the_edges() {
    let (mut p, cell, fired) = picker(AnchorChoice::CENTER);
    assert_eq!(key(&mut p, Key::ArrowUp), EventResult::Consumed);
    assert_eq!(
        cell.get(),
        AnchorChoice::new(C, E),
        "Up moves toward the top row"
    );
    assert_eq!(
        key(&mut p, Key::ArrowUp),
        EventResult::Consumed,
        "edge arrow is consumed"
    );
    assert_eq!(cell.get(), AnchorChoice::new(C, E), "no wrap past the top");
    key(&mut p, Key::ArrowLeft);
    key(&mut p, Key::ArrowLeft);
    assert_eq!(cell.get(), AnchorChoice::new(S, E), "no wrap past the left");
    key(&mut p, Key::ArrowDown);
    key(&mut p, Key::ArrowDown);
    key(&mut p, Key::ArrowDown);
    assert_eq!(
        cell.get(),
        AnchorChoice::new(S, S),
        "no wrap past the bottom"
    );
    key(&mut p, Key::ArrowRight);
    key(&mut p, Key::ArrowRight);
    key(&mut p, Key::ArrowRight);
    assert_eq!(
        cell.get(),
        AnchorChoice::new(E, S),
        "no wrap past the right"
    );
    assert_eq!(
        *fired.borrow(),
        vec![
            AnchorChoice::new(C, E),
            AnchorChoice::new(S, E),
            AnchorChoice::new(S, C),
            AnchorChoice::new(S, S),
            AnchorChoice::new(C, S),
            AnchorChoice::new(E, S),
        ],
        "one callback per actual change, none for clamped presses"
    );
    assert_eq!(key(&mut p, Key::Enter), EventResult::Ignored);
    assert!(p.is_focusable());
}

#[test]
fn external_writes_show_without_firing() {
    let (mut p, cell, fired) = picker(AnchorChoice::CENTER);
    cell.set(AnchorChoice::new(E, E));
    assert_eq!(p.selected(), AnchorChoice::new(E, E));
    p.set_selected(AnchorChoice::new(S, S));
    assert_eq!(cell.get(), AnchorChoice::new(S, S));
    assert!(fired.borrow().is_empty());
}

#[test]
fn hovered_cell_supplies_its_tooltip_key_and_name() {
    let cell = Rc::new(Cell::new(AnchorChoice::CENTER));
    let mut p = AnchorPicker::new(cell)
        .with_cell_tooltip(AnchorChoice::new(S, S), "Front Left")
        .with_cell_tooltip(AnchorChoice::new(E, E), "Back Right")
        .with_cell_name(AnchorChoice::new(E, E), "grow-back-right")
        .with_tooltip("Grow From");
    p.layout(Size::new(100.0, 100.0));
    assert_eq!(
        p.tooltip_text(),
        Some("Grow From"),
        "not hovering: the picker's own tip"
    );
    assert_eq!(p.tooltip_key(), None);

    let front_left = p.cell_rect(AnchorChoice::new(S, S));
    p.on_event(&Event::MouseMove {
        pos: center(front_left),
    });
    assert_eq!(p.tooltip_text(), Some("Front Left"));
    let k1 = p.tooltip_key();
    let back_right = p.cell_rect(AnchorChoice::new(E, E));
    p.on_event(&Event::MouseMove {
        pos: center(back_right),
    });
    assert_eq!(p.tooltip_text(), Some("Back Right"));
    assert!(k1.is_some() && p.tooltip_key().is_some() && k1 != p.tooltip_key());

    // A cell with no tip of its own falls back to the picker's.
    p.on_event(&Event::MouseMove {
        pos: center(p.cell_rect(AnchorChoice::CENTER)),
    });
    assert_eq!(p.tooltip_text(), Some("Grow From"));
    assert_eq!(p.tooltip_key(), None);

    let mut out = Vec::new();
    p.find_named_targets("Front Left", &mut out);
    assert_eq!(out.len(), 1, "a cell without a name answers to its tooltip");
    assert_eq!(out[0].rect_local, front_left);
    assert_eq!(
        out[0].object_as::<AnchorChoice>(),
        Some(&AnchorChoice::new(S, S))
    );
    out.clear();
    p.find_named_targets("Back Right", &mut out);
    assert!(
        out.is_empty(),
        "a named cell answers to its name, not its tooltip"
    );
    p.find_named_targets("grow-back-right", &mut out);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].rect_local, back_right);
}

#[test]
fn paint_fills_only_the_selected_cell_with_the_accent() {
    let (mut p, cell, _) = picker(AnchorChoice::new(E, E));
    let v = current_visuals();
    let mut rec = PaintRecorder::new();
    p.paint(&mut rec);
    let accent_fills = rec.fills.iter().filter(|f| f.color == v.accent).count();
    assert_eq!(accent_fills, 1, "exactly one cell filled with the accent");
    assert_eq!(rec.fills.len(), 9, "one fill per cell");
    // The accent fill is the top-right cell: cells paint in reading order.
    assert_eq!(rec.fills[2].color, v.accent);

    cell.set(AnchorChoice::new(S, S));
    let mut rec = PaintRecorder::new();
    p.paint(&mut rec);
    assert_eq!(
        rec.fills[6].color, v.accent,
        "the bottom-left cell follows the cell"
    );
    assert_ne!(rec.fills[2].color, v.accent);
}

#[test]
fn hover_and_focus_and_disabled_change_the_paint() {
    let (mut p, _, _) = picker(AnchorChoice::CENTER);
    let v = current_visuals();
    p.on_event(&Event::MouseMove {
        pos: center(p.cell_rect(AnchorChoice::CENTER)),
    });
    let mut rec = PaintRecorder::new();
    p.paint(&mut rec);
    assert_eq!(
        rec.fills[4].color, v.accent_hovered,
        "hovered selected cell"
    );

    p.on_event(&Event::MouseMove {
        pos: center(p.cell_rect(AnchorChoice::new(S, E))),
    });
    let mut rec = PaintRecorder::new();
    p.paint(&mut rec);
    assert_eq!(
        rec.fills[0].color, v.widget_bg_hovered,
        "hovered unselected cell"
    );
    assert_eq!(rec.fills[4].color, v.accent);

    p.on_event(&Event::FocusGained);
    let mut rec = PaintRecorder::new();
    p.paint(&mut rec);
    assert!(
        rec.strokes.iter().any(|s| s.color == v.accent_focus),
        "focus ring"
    );

    let mut p = p.with_enabled_fn(|| false);
    let mut rec = PaintRecorder::new();
    p.paint(&mut rec);
    assert!(
        rec.fills.iter().all(|f| f.color != v.accent),
        "disabled: no accent"
    );
    assert!(!p.is_focusable());
    let pos = center(p.cell_rect(AnchorChoice::new(S, S)));
    assert_eq!(click(&mut p, pos), EventResult::Ignored);
    assert_eq!(p.selected(), AnchorChoice::CENTER);
}
