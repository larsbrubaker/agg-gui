//! Under `CompOp::Plus` both software renderers add a picture's light to
//! what is behind it, as the wgpu backend does (its half of this is in
//! agg-gui-wgpu `image_blit_readback_tests.rs`).

use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::framebuffer::Framebuffer;
use crate::gfx_ctx::GfxCtx;
use crate::lcd_coverage::LcdBuffer;
use crate::lcd_gfx_ctx::LcdGfxCtx;
use crate::CompOp;

/// Four pictures along the bottom of a blue 32x8 target: added once, added
/// twice, a clear one added, and one drawn over it.
fn paint(ctx: &mut dyn DrawCtx) {
    let red = [100u8, 60, 0, 255].repeat(16);
    let clear = [200u8, 200, 200, 0].repeat(16);
    ctx.clear(Color::rgba(0.0, 0.0, 1.0, 1.0));
    ctx.set_blend_mode(CompOp::Plus);
    ctx.draw_image_rgba(&red, 4, 4, 0.0, 0.0, 4.0, 4.0);
    ctx.draw_image_rgba(&red, 4, 4, 8.0, 0.0, 4.0, 4.0);
    ctx.draw_image_rgba(&red, 4, 4, 8.0, 0.0, 4.0, 4.0);
    ctx.draw_image_rgba(&clear, 4, 4, 16.0, 0.0, 4.0, 4.0);
    ctx.set_blend_mode(CompOp::SrcOver);
    ctx.draw_image_rgba(&red, 4, 4, 24.0, 0.0, 4.0, 4.0);
}

const WANT: [[u8; 3]; 4] = [[100, 60, 255], [200, 120, 255], [0, 0, 255], [100, 60, 0]];

#[test]
fn rust_only_plus_adds_an_image_in_the_software_renderer() {
    let mut fb = Framebuffer::new(32, 8);
    paint(&mut GfxCtx::new(&mut fb));
    for (n, want) in WANT.iter().enumerate() {
        let i = (2 * 32 + 8 * n + 2) * 4;
        assert_eq!(&fb.pixels()[i..i + 3], want, "picture {n}");
        assert_eq!(fb.pixels()[i + 3], 255, "picture {n} alpha");
    }
}

#[test]
fn rust_only_plus_adds_an_image_in_the_lcd_renderer() {
    let mut buffer = LcdBuffer::new(32, 8);
    paint(&mut LcdGfxCtx::new(&mut buffer));
    let (color, alpha) = buffer.planes_mut();
    for (n, want) in WANT.iter().enumerate() {
        let i = (2 * 32 + 8 * n + 2) * 3;
        assert_eq!(&color[i..i + 3], want, "picture {n}");
        assert_eq!(&alpha[i..i + 3], &[255; 3], "picture {n} alpha");
    }
}
