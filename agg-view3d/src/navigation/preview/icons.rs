//! Preview defaults for the shared camera ring. The more opaque fill
//! keeps the glyphs readable over both shaded meshes and dark backgrounds.
use super::{Element, BUTTONS, BUTTON_SIZE};
use crate::navigation::ring::*;
use agg_gui::{Color, DrawCtx, Point, SvgTree};

thread_local! {
    static ICONS: [SvgTree;BUTTONS.len()] = BUTTONS.map(|item|{
        let svg=icon_svg(item).expect("button has artwork").replace("#000\"", "#333333\"");
        agg_gui::parse_svg(svg.as_bytes(), &Default::default()).expect("embedded navigation SVG")
    });
}

pub(super) fn bands(ctx: &mut dyn DrawCtx, c: Point) {
    let margin = crate::navigation::cube_center_from_right_top();
    let view = (c.x + margin.x, c.y + margin.y);
    ctx.save();
    ctx.set_fill_color(Color::from_rgba8(235, 235, 235, 218));
    ctx.set_stroke_color(Color::from_rgba8(51, 51, 51, 120));
    ctx.set_line_width(1.);
    for group in HUD_GROUP_ARCS {
        let mut outline = ring_group_band_outline(view, group);
        // An arc and its round cap meet in two points that should be one but can
        // lie a cosine's last bit apart, which bit depending on the place and on
        // the platform's math library. The stroker joins such a pair as a segment
        // of its own, a dark nick at the joint. Rounding to a grid far finer than
        // a pixel makes the two one point, except a pair that straddles a rounding
        // boundary; their gap is about a billionth of a grid step, so that is rare.
        for point in &mut outline {
            point.x = (point.x * 65536.).round() / 65536.;
            point.y = (point.y * 65536.).round() / 65536.;
        }
        ctx.begin_path();
        ctx.move_to(outline[0].x, outline[0].y);
        for p in &outline[1..] {
            ctx.line_to(p.x, p.y)
        }
        ctx.close_path();
        ctx.fill_and_stroke();
    }
    ctx.restore();
}
pub(super) fn button(ctx: &mut dyn DrawCtx, c: Point, item: Element, active: bool, hover: bool) {
    let Some(idx) = BUTTONS.iter().position(|&button| item == button) else {
        return;
    };
    ctx.save();
    let r = BUTTON_SIZE / 2.;
    if active || hover {
        ctx.begin_path();
        ctx.circle(c.x, c.y, r);
        ctx.set_fill_color(Color::from_rgba8(0, 0, 0, if hover { 30 } else { 12 }));
        ctx.fill();
    }
    ctx.translate(c.x - r, c.y - r);
    if active {
        paint_checked_ring(
            ctx,
            (BUTTON_SIZE, BUTTON_SIZE),
            Color::from_rgb8(0, 150, 136),
        );
    }
    ctx.translate(r - 8., r - 8.);
    ICONS.with(|trees| {
        agg_gui::render_svg_tree_at_size(&trees[idx], ctx, 16, 16).expect("navigation icon")
    });
    ctx.restore();
}
