//! Logical-pixel navigation icons. All strokes are relative to the button centre.
use super::{Element, Mode, BUTTON_SIZE};
use agg_gui::{DrawCtx, Point};
use std::f64::consts::TAU;

pub(super) fn button(
    ctx: &mut dyn DrawCtx,
    center: Point,
    item: Element,
    active: bool,
    hover: bool,
) {
    let v = ctx.visuals();
    ctx.save();
    ctx.translate(center.x, center.y);
    ctx.set_fill_color(if hover {
        v.widget_bg_hovered
    } else {
        v.panel_fill.with_alpha(0.94)
    });
    ctx.set_stroke_color(if active || hover {
        v.accent
    } else {
        v.widget_stroke
    });
    ctx.set_line_width(if active { 2. } else { 1. });
    ctx.begin_path();
    ctx.circle(0., 0., BUTTON_SIZE / 2. - 1.);
    ctx.fill_and_stroke();
    ctx.set_line_width(1.65);
    ctx.set_stroke_color(if active { v.accent } else { v.text_color });
    ctx.begin_path();
    match item {
        Element::Home => {
            line(ctx, &[(-8., 0.), (0., 7.), (8., 0.)]);
            line(
                ctx,
                &[
                    (-5.5, 1.5),
                    (-5.5, -6.),
                    (-1.5, -6.),
                    (-1.5, -2.),
                    (1.5, -2.),
                    (1.5, -6.),
                    (5.5, -6.),
                    (5.5, 1.5),
                ],
            );
        }
        Element::Mode(Mode::Rotate) => {
            ctx.arc_to(0., 0., 6.5, 0.25, TAU - 0.65, true);
            line(ctx, &[(1., -4.), (5.5, -3.5), (5., -8.)]);
        }
        Element::Mode(Mode::Translate) => {
            line(ctx, &[(0., -8.), (0., 8.)]);
            line(ctx, &[(-8., 0.), (8., 0.)]);
            for sign in [-1., 1.] {
                let (tip, base) = (8. * sign, 5. * sign);
                line(ctx, &[(-3., base), (0., tip), (3., base)]);
                line(ctx, &[(base, -3.), (tip, 0.), (base, 3.)]);
            }
        }
        Element::Mode(Mode::Scale) => {
            ctx.circle(-1.5, 1.5, 5.5);
            line(ctx, &[(2.5, -2.5), (7.5, -7.5)]);
            line(ctx, &[(-4., 1.5), (1., 1.5)]);
            line(ctx, &[(-1.5, -1.), (-1.5, 4.)]);
        }
        Element::Projection => {
            line(
                ctx,
                &[
                    (-7., 4.),
                    (0., 8.),
                    (7., 4.),
                    (7., -4.),
                    (0., -8.),
                    (-7., -4.),
                    (-7., 4.),
                    (0., 0.),
                    (7., 4.),
                ],
            );
            line(ctx, &[(0., 0.), (0., -8.)]);
        }
        Element::Turntable => {
            line(ctx, &[(0., -7.), (0., 8.)]);
            line(ctx, &[(-3., 5.), (0., 8.), (3., 5.)]);
            line(
                ctx,
                &[
                    (-3., 1.),
                    (-7., 0.),
                    (-8., -2.),
                    (-6., -4.),
                    (0., -5.),
                    (6., -4.),
                    (8., -2.),
                    (7., 0.),
                    (4., 1.),
                ],
            );
            line(ctx, &[(5., -2.), (3., 1.), (6., 3.)]);
        }
        _ => {}
    }
    ctx.stroke();
    ctx.restore();
}

fn line(ctx: &mut dyn DrawCtx, points: &[(f64, f64)]) {
    ctx.move_to(points[0].0, points[0].1);
    for &(x, y) in &points[1..] {
        ctx.line_to(x, y);
    }
}
