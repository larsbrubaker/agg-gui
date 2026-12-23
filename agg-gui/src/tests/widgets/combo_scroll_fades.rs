//! The fading ends of a long `ComboBox` list (`combo_box/popup_paint.rs`).
//!
//! Each test paints a real open list twice, with the scroll style's fade on
//! and at zero strength, and compares the two pictures: the pixels that differ
//! are the fade.

use super::*;
use crate::text::Font;
use crate::theme::{current_visuals, set_visuals, Visuals};
use crate::widgets::combo_box::ComboBoxStateStyle;
use crate::widgets::menu::{current_menu_style, set_menu_style, MenuStyle};
use crate::widgets::scroll_view::{current_scroll_style, current_scroll_visibility};
use crate::widgets::{ScrollBarStyle, ScrollBarVisibility};
use crate::{ComboBox, Key};
use std::sync::Arc;

const W: f64 = 160.0;
/// Room for eight rows and the closed box, so a centred opening can leave a
/// part row at each end.
const H: f64 = 206.0;
const CLOSED_H: f64 = 24.0;
const ROW_H: f64 = 22.0;
const ROWS: usize = 30;
const VISIBLE: usize = 8;
/// Where the scroll bar's gutter starts.
const GUTTER_X: usize = W as usize - 10;

/// Puts the thread's scroll, menu and theme settings back.
struct Restore(ScrollBarStyle, ScrollBarVisibility, MenuStyle, Visuals);

impl Restore {
    fn new() -> Self {
        let saved = Self(
            current_scroll_style(),
            current_scroll_visibility(),
            current_menu_style(),
            current_visuals(),
        );
        crate::set_scroll_visibility(ScrollBarVisibility::AlwaysVisible);
        saved
    }
}

impl Drop for Restore {
    fn drop(&mut self) {
        crate::set_scroll_style(self.0);
        crate::set_scroll_visibility(self.1);
        set_menu_style(self.2);
        set_visuals(self.3.clone());
    }
}

fn combo(selected: usize) -> ComboBox {
    let font = Arc::new(Font::from_slice(TEST_FONT).unwrap());
    let rows = (0..ROWS).map(|i| format!("Setting {i}")).collect();
    ComboBox::new(rows, selected, font)
}

/// An app with `combo`'s list open in a fade of `size` and `strength`. The
/// box is at the window's bottom, the list above it, or the other way round.
fn open(combo: ComboBox, opens_up: bool, size: f64, strength: f64) -> App {
    crate::set_scroll_style(ScrollBarStyle {
        fade_size: size,
        fade_strength: strength,
        ..ScrollBarStyle::solid()
    });
    let mut app = if opens_up {
        App::new(Box::new(combo))
    } else {
        App::new(Box::new(
            FlexColumn::new()
                .add(Box::new(combo))
                .add_flex(Box::new(SizedBox::new()), 1.0),
        ))
    };
    app.layout(Size::new(W, H));
    let y = if opens_up { H - 12.0 } else { 12.0 };
    app.on_mouse_down(12.0, y, MouseButton::Left, Modifiers::default());
    app.on_mouse_up(12.0, y, MouseButton::Left, Modifiers::default());
    app
}

fn picture(app: &mut App) -> Framebuffer {
    let mut fb = Framebuffer::new(W as u32, H as u32);
    let mut ctx = GfxCtx::new(&mut fb);
    ctx.clear(Color::rgb(1.0, 0.0, 1.0));
    app.paint(&mut ctx);
    fb
}

/// The picture of `combo`'s list as it opens (see [`open`]).
fn paint(combo: ComboBox, opens_up: bool, size: f64, strength: f64) -> Framebuffer {
    picture(&mut open(combo, opens_up, size, strength))
}

/// The pixels (Y-up) that `faded` and `plain` paint more than rounding apart.
fn changed(faded: &Framebuffer, plain: &Framebuffer) -> Vec<(usize, usize)> {
    let pixels = faded.pixels().chunks(4).zip(plain.pixels().chunks(4));
    pixels
        .enumerate()
        .filter(|(_, (a, b))| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 2))
        .map(|(i, _)| (i % W as usize, i / W as usize))
        .collect()
}

/// Whether the list opened with `selected` centred fades at its top and at
/// its bottom, having checked that nothing else changed.
fn faded_ends(selected: usize, opens_up: bool) -> (bool, bool) {
    let changed = changed(
        &paint(combo(selected), opens_up, 20.0, 0.5),
        &paint(combo(selected), opens_up, 20.0, 0.0),
    );
    let bottom = if opens_up {
        CLOSED_H
    } else {
        H - CLOSED_H - VISIBLE as f64 * ROW_H
    };
    let top = bottom + VISIBLE as f64 * ROW_H;
    let in_top = |y: usize| y as f64 >= top - 21.0 && (y as f64) < top;
    let in_bottom = |y: usize| y as f64 >= bottom && (y as f64) < bottom + 21.0;
    for &(x, y) in &changed {
        assert!(x < GUTTER_X, "the scroll bar does not fade: {x},{y}");
        assert!(in_top(y) || in_bottom(y), "only the ends fade: {x},{y}");
    }
    (
        changed.iter().any(|&(_, y)| in_top(y)),
        changed.iter().any(|&(_, y)| in_bottom(y)),
    )
}

#[test]
fn a_long_list_fades_only_at_an_end_with_more_rows_past_it() {
    let _restore = Restore::new();
    for opens_up in [true, false] {
        assert_eq!(faded_ends(0, opens_up), (false, true), "at the first row");
        assert_eq!(faded_ends(15, opens_up), (true, true), "in the middle");
        assert_eq!(faded_ends(ROWS - 1, opens_up), (true, false), "at the last");
    }
}

/// Centring a row can leave half a row past either end.
#[test]
fn half_a_row_past_an_end_still_fades_it() {
    let _restore = Restore::new();
    let half = VISIBLE / 2;
    assert_eq!(
        faded_ends(half, true),
        (true, true),
        "half of the first row"
    );
    let last = ROWS - 1 - half;
    assert_eq!(faded_ends(last, true), (true, true), "half of the last row");
}

/// The fade is the panel's own colour, so where a row is empty it leaves no
/// mark, in both themes and through a see-through list fill.
#[test]
fn the_fade_leaves_no_mark_on_the_panel_itself() {
    let _restore = Restore::new();
    let see_through = ComboBoxStateStyle {
        popup_fill: Some(Color::rgba(0.0, 0.4, 1.0, 0.25)),
        ..Default::default()
    };
    for visuals in [Visuals::light(), Visuals::dark()] {
        set_visuals(visuals);
        for style in [ComboBoxStateStyle::default(), see_through] {
            let list = || combo(15).with_state_style(style);
            let faded = paint(list(), true, 20.0, 1.0);
            let plain = paint(list(), true, 20.0, 0.0);
            assert!(!changed(&faded, &plain).is_empty(), "the row names fade");
            // Past the names, short of the gutter.
            let pixels = faded.pixels().chunks(4).zip(plain.pixels().chunks(4));
            let mark = pixels
                .enumerate()
                .filter(|(i, _)| (100..GUTTER_X).contains(&(i % W as usize)))
                .flat_map(|(_, (a, b))| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)))
                .max();
            // The fade is many thin coats, each rounded to 8 bits.
            assert!(mark <= Some(4), "{mark:?} over {:?}", style.popup_fill);
        }
    }
}

#[test]
fn the_fade_stays_inside_the_panels_rounded_corners() {
    let _restore = Restore::new();
    // Round enough for the right corners to reach the rows beside the gutter.
    let radius = 30.0;
    set_menu_style(MenuStyle {
        radius,
        ..current_menu_style()
    });
    let changed = changed(
        &paint(combo(15), true, 20.0, 1.0),
        &paint(combo(15), true, 20.0, 0.0),
    );
    let top = CLOSED_H + VISIBLE as f64 * ROW_H;
    let middle = (CLOSED_H + top) * 0.5;
    for upper in [true, false] {
        let at_end = |&&(_, y): &&(usize, usize)| (y as f64 > middle) == upper;
        assert!(changed.iter().any(|p| at_end(&p)), "both ends fade");
    }
    // How far a pixel is past the corner's round, for the nearest corner.
    let past = |x: usize, y: usize| {
        let (x, y) = (x as f64 + 0.5, y as f64 + 0.5);
        let dx = radius - x.min(W - x);
        let dy = radius - (y - CLOSED_H).min(top - y);
        if dx > 0.0 && dy > 0.0 {
            dx.hypot(dy) - radius
        } else {
            0.0
        }
    };
    let outside: Vec<_> = changed.iter().filter(|&&(x, y)| past(x, y) > 1.0).collect();
    let corners =
        [(true, true), (true, false), (false, true), (false, false)].map(|(left, upper)| {
            let there = |&&&(x, y): &&&(usize, usize)| {
                (x < W as usize / 2) == left && (y as f64 > middle) == upper
            };
            outside.iter().filter(there).count()
        });
    assert_eq!(
        corners, [0; 4],
        "outside: top left, bottom left, top right, bottom right"
    );
}

/// The lines of pixels (Y-up) the highlight of the open list's whole row
/// `row` from its top covers.
fn row_lines(row: usize) -> std::ops::Range<usize> {
    let bottom = CLOSED_H as usize + (VISIBLE - 1 - row) * ROW_H as usize;
    bottom + 1..bottom + ROW_H as usize - 1
}

/// Whether any of `changed` is in the highlight of the row on `lines`, which
/// is inset from the panel's edge and the gutter.
fn in_row(changed: &[(usize, usize)], lines: &std::ops::Range<usize>) -> bool {
    let across = 2..GUTTER_X - 2;
    changed
        .iter()
        .any(|(x, y)| across.contains(x) && lines.contains(y))
}

/// Paints the list opened on row 15 and put through `steps`, faded and not:
/// the pixels that differ, in both themes.
fn faded_after(steps: impl Fn(&mut App)) -> [Vec<(usize, usize)>; 2] {
    [Visuals::light(), Visuals::dark()].map(|visuals| {
        set_visuals(visuals);
        let [faded, plain] = [1.0, 0.0].map(|strength| {
            let mut app = open(combo(15), true, 20.0, strength);
            // The first paint knows the list's room, which scrolling needs.
            picture(&mut app);
            steps(&mut app);
            picture(&mut app)
        });
        changed(&faded, &plain)
    })
}

fn press(app: &mut App, key: Key, times: usize) {
    for _ in 0..times {
        app.on_key_down(key.clone(), Modifiers::default());
    }
}

/// The arrow keys keep the highlighted row at the list's edge: the row Enter
/// would pick looks as it does with no fade, while the other end still fades.
#[test]
fn a_row_the_arrow_keys_highlight_at_an_edge_does_not_fade() {
    let _restore = Restore::new();
    for (key, edge, other) in [
        (Key::ArrowDown, VISIBLE - 1, 0),
        (Key::ArrowUp, 0, VISIBLE - 1),
    ] {
        for changed in faded_after(|app| press(app, key.clone(), 5)) {
            let fades = |row| in_row(&changed, &row_lines(row));
            assert!(!fades(edge), "{key:?}: the highlighted row");
            assert!(fades(other), "{key:?}: the row at the other end");
        }
    }
}

/// Seven steps from the selected row leave it at one edge and the highlighted
/// row at the other, so neither end has a row to fade.
#[test]
fn the_selected_row_at_an_edge_does_not_fade() {
    let _restore = Restore::new();
    for key in [Key::ArrowDown, Key::ArrowUp] {
        for changed in faded_after(|app| press(app, key.clone(), VISIBLE - 1)) {
            for row in [0, VISIBLE - 1] {
                assert!(!in_row(&changed, &row_lines(row)), "{key:?}: row {row}");
            }
        }
    }
}

/// The list opens half a row off its edges; the pointer rests on such a half.
#[test]
fn a_row_the_pointer_is_on_at_an_edge_does_not_fade() {
    let _restore = Restore::new();
    let half = ROW_H as usize / 2;
    let panel_top = CLOSED_H as usize + VISIBLE * ROW_H as usize;
    let top = panel_top - half + 1..panel_top;
    let bottom = CLOSED_H as usize..CLOSED_H as usize + half - 1;
    for (edge, other) in [(top.clone(), bottom.clone()), (bottom, top)] {
        let y = H - (edge.start + half / 2) as f64;
        for changed in faded_after(|app| app.on_mouse_move(30.0, y)) {
            assert!(
                !in_row(&changed, &edge),
                "the row under the pointer at {edge:?}"
            );
            assert!(in_row(&changed, &other), "the row at the other end");
        }
    }
}

/// A fade would cover most of a list showing one or two rows.
#[test]
fn a_list_with_fewer_than_three_rows_in_view_does_not_fade() {
    let _restore = Restore::new();
    for (rows, fades) in [(1, false), (2, false), (3, true)] {
        let list = || combo(15).with_max_height(rows as f64 * ROW_H);
        let changed = changed(
            &paint(list(), true, 20.0, 1.0),
            &paint(list(), true, 20.0, 0.0),
        );
        assert_eq!(!changed.is_empty(), fades, "{rows} rows in view");
    }
}

#[test]
fn no_fade_size_or_strength_and_an_auto_hiding_bar_paint_no_fade() {
    let _restore = Restore::new();
    let plain = paint(combo(15), true, 20.0, 0.0);
    assert!(changed(&paint(combo(15), true, 0.0, 1.0), &plain).is_empty());
    crate::set_scroll_visibility(ScrollBarVisibility::VisibleWhenNeeded);
    let plain = paint(combo(15), true, 20.0, 0.0);
    assert!(changed(&paint(combo(15), true, 20.0, 1.0), &plain).is_empty());
}
