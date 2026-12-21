//! Reusable geometry and artwork for editor and preview cameras. Hosts can
//! insert their own controls at rotated_margin positions or add rows with
//! capsule_outline. Paint in button-local coordinates for checked rings.
//! Derived from MatterCAD's hud_regions and hud_round_button. See ../../../LICENSE-MatterCAD.
use super::{cube_center_from_right_top, HudElement, NavigationMode, TUMBLE_CUBE_SIZE};
use agg_gui::{Color, DrawCtx, LineCap, Point};

/// The three bands' span and start, as fractions of a turn: the
/// view-mode buttons' arc across the top, Home and Zoom to Selection's at the lower left, and the
/// turntable and perspective toggles' at the lower right.
pub const HUD_GROUP_ARCS: [(f64, f64); 3] = [(0.3, 0.25), (0.1, 0.5 + 0.1), (0.1, 1.0 - 0.1)];

/// Half the band's thickness.
pub const GROUP_BAND_HALF_WIDTH: f64 = 17.0;

/// The band's centre line runs this far outside the cube's half-size plus
/// half the band's width.
pub const GROUP_BAND_GAP: f64 = 12.0;

/// How far the grouping bands reach from the tumble cube's centre: their centre line's radius plus
/// half their thickness.
pub fn group_band_outer_radius() -> f64 {
    TUMBLE_CUBE_SIZE / 2.0 + GROUP_BAND_GAP + GROUP_BAND_HALF_WIDTH / 2.0 + GROUP_BAND_HALF_WIDTH
}
/// The outline of the band `(span, start)` (one of `HUD_GROUP_ARCS`) at its place on the ring
/// around the tumble cube, in a `(w, h)` view: the shape the fixed arcs are drawn with.
pub fn ring_group_band_outline((w, h): (f64, f64), (span, start): (f64, f64)) -> Vec<Point> {
    let from_right_top = cube_center_from_right_top();
    let center = Point::new(w - from_right_top.x, h - from_right_top.y);
    let tau = std::f64::consts::TAU;
    let angle = tau * span;
    let a0 = tau * start - angle / 2.0;
    let a1 = tau * start + angle / 2.0;
    let r = group_band_center_radius();
    arc_band_outline(center, r, a0, a1, GROUP_BAND_HALF_WIDTH)
}

/// The radius of the grouping bands' centre line about the tumble cube's centre.
pub fn group_band_center_radius() -> f64 {
    TUMBLE_CUBE_SIZE / 2.0 + GROUP_BAND_GAP + GROUP_BAND_HALF_WIDTH / 2.0
}
/// Points along a circular arc about `c` of radius `r` from `a0` to `a1` (radians, either way).
fn arc_points(out: &mut Vec<Point>, c: Point, r: f64, a0: f64, a1: f64) {
    // About one segment per 2 px of arc, as agg's `Arc` approximation scale gives at this size.
    let steps = (((a1 - a0).abs() * r) / 2.0).ceil().max(4.0) as usize;
    for i in 0..=steps {
        let a = a0 + (a1 - a0) * i as f64 / steps as f64;
        out.push(Point::new(c.x + r * a.cos(), c.y + r * a.sin()));
    }
}

/// The outline of a round-capped band `half_width` either side of the arc about `c` of radius
/// `r` from `a0` to `a1` (counter-clockwise): agg's `Stroke(Arc, 2 * half_width)` with round caps.
pub fn arc_band_outline(c: Point, r: f64, a0: f64, a1: f64, half_width: f64) -> Vec<Point> {
    use std::f64::consts::PI;
    let mut out = Vec::new();
    arc_points(&mut out, c, r + half_width, a0, a1);
    // the end cap sweeps from the outer edge through the direction of travel to the inner edge
    let end = Point::new(c.x + r * a1.cos(), c.y + r * a1.sin());
    arc_points(&mut out, end, half_width, a1, a1 + PI);
    arc_points(&mut out, c, r - half_width, a1, a0);
    let start = Point::new(c.x + r * a0.cos(), c.y + r * a0.sin());
    arc_points(&mut out, start, half_width, a0 + PI, a0 + 2.0 * PI);
    out
}

/// The outline of a round-capped band of radius `r` along the horizontal segment `a`-`b`
/// (`a` left of `b`): a capsule, or a circle when the two meet.
pub fn capsule_outline(a: Point, b: Point, r: f64) -> Vec<Point> {
    use std::f64::consts::PI;
    let mut out = Vec::new();
    arc_points(&mut out, b, r, -PI / 2.0, PI / 2.0);
    arc_points(&mut out, a, r, PI / 2.0, 1.5 * PI);
    out
}

/// The turns (fractions of a full turn) at which the checked ring centres its three arcs: a
/// third of a turn apart, all offset by three quarters of a turn.
pub const CHECKED_RING_TURNS: [f64; 3] = [1.0 / 3.0 + 0.75, 2.0 / 3.0 + 0.75, 1.0 + 0.75];

/// The checked ring of a round button: three quarter-turn arcs, 4 px wide,
/// on a circle half a stroke in from the edge, in the accent colour at alpha 100.
pub fn paint_checked_ring(ctx: &mut dyn DrawCtx, (w, h): (f64, f64), accent: Color) {
    let tau = std::f64::consts::TAU;
    let stroke = 4.0;
    let angle = tau / 4.0;
    let center = Point::new(w / 2.0, h / 2.0);
    let (rx, ry) = (w / 2.0 - stroke / 2.0, h / 2.0 - stroke / 2.0);
    ctx.set_stroke_color(accent.with_alpha(100. / 255.));
    ctx.set_line_width(stroke);
    // agg's `Stroke` defaults to butt caps.
    ctx.set_line_cap(LineCap::Butt);
    for turns in CHECKED_RING_TURNS {
        let start = tau * turns - angle / 2.0;
        ctx.begin_path();
        // agg's `Arc` approximates with segments; sixteen per quarter turn is finer than a 32 px
        // button can show.
        const STEPS: usize = 16;
        for i in 0..=STEPS {
            let a = start + angle * i as f64 / STEPS as f64;
            let (x, y) = (center.x + rx * a.cos(), center.y + ry * a.sin());
            if i == 0 {
                ctx.move_to(x, y);
            } else {
                ctx.line_to(x, y);
            }
        }
        ctx.stroke();
    }
}

/// Hosts may recolor these sources using their own theme and disabled states.
pub fn icon_svg(item: HudElement) -> Option<&'static str> {
    use HudElement::*;
    use NavigationMode::*;
    Some(match item {
        Mode(PartSelect) => include_str!("preview/icons/partSelect.svg"),
        Mode(Rotate) => include_str!("preview/icons/rotate.svg"),
        Mode(Translate) => include_str!("preview/icons/move_view.svg"),
        Mode(Scale) => include_str!("preview/icons/scale.svg"),
        Home => include_str!("preview/icons/home.svg"),
        ZoomToSelection => include_str!("preview/icons/zoom_to_selection.svg"),
        Projection => include_str!("preview/icons/perspective.svg"),
        Turntable => include_str!("preview/icons/spin.svg"),
        TumbleCube => return None,
    })
}
