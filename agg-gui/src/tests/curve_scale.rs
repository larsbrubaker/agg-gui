//! A round shape drawn through a scale is as smooth as one of that size.  Circles, arcs and
//! rounded rectangles are divided into straight segments when they are added to the path, so
//! they must be divided for the size they will have on the screen, not for their own units.

use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::framebuffer::Framebuffer;
use crate::gfx_ctx::GfxCtx;
use crate::lcd_coverage::LcdBuffer;
use crate::lcd_gfx_ctx::LcdGfxCtx;

/// Round shapes in a space of 40 by 40, sized by `k`.
fn shapes(ctx: &mut dyn DrawCtx, k: f64) {
    ctx.set_fill_color(Color::black());
    ctx.set_stroke_color(Color::black());
    ctx.begin_path();
    ctx.circle(10.0 * k, 10.0 * k, 8.0 * k);
    ctx.fill();
    ctx.begin_path();
    ctx.rounded_rect(21.0 * k, 2.0 * k, 17.0 * k, 16.0 * k, 7.0 * k);
    ctx.fill();
    ctx.begin_path();
    ctx.move_to(2.0 * k, 21.0 * k);
    ctx.cubic_to(2.0 * k, 42.0 * k, 18.0 * k, 42.0 * k, 18.0 * k, 21.0 * k);
    ctx.fill();
    ctx.set_line_width(2.0 * k);
    ctx.begin_path();
    ctx.arc_to(30.0 * k, 30.0 * k, 7.0 * k, 0.0, 4.5, true);
    ctx.stroke();
}

/// The most any byte of two pictures differs.
fn difference(a: &[u8], b: &[u8]) -> u8 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0)
}

#[test]
fn a_round_shape_drawn_larger_has_no_corners() {
    let draw = |scale: f64, k: f64| {
        let mut fb = Framebuffer::new(320, 320);
        let mut ctx = GfxCtx::new(&mut fb);
        ctx.clear(Color::white());
        ctx.scale(scale, scale);
        shapes(&mut ctx, k);
        drop(ctx);
        fb.pixels().to_vec()
    };
    let (scaled, large) = (draw(8.0, 1.0), draw(1.0, 8.0));
    assert!(large.contains(&0), "something is drawn");
    assert!(
        difference(&scaled, &large) <= 2,
        "{}",
        difference(&scaled, &large)
    );
}

#[test]
fn a_round_shape_drawn_larger_has_no_corners_in_subpixels() {
    let draw = |scale: f64, k: f64| {
        let mut buffer = LcdBuffer::new(320, 320);
        let mut ctx = LcdGfxCtx::new(&mut buffer);
        ctx.clear(Color::white());
        ctx.scale(scale, scale);
        shapes(&mut ctx, k);
        drop(ctx);
        buffer.color_plane().to_vec()
    };
    let (scaled, large) = (draw(8.0, 1.0), draw(1.0, 8.0));
    assert!(large.contains(&0), "something is drawn");
    assert!(
        difference(&scaled, &large) <= 2,
        "{}",
        difference(&scaled, &large)
    );
}
