//! Headless GPU readback: a round shape drawn through a scale is as smooth as one of that size.
//! Skips when no GPU adapter is available.

use std::sync::Arc;

use agg_gui::color::Color;
use agg_gui::draw_ctx::DrawCtx;

use crate::layer_text_readback_tests::{try_device, Target};
use crate::WgpuGfxCtx;

const SIZE: u32 = 320;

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

fn render(scale: f64, k: f64, paint: fn(&mut dyn DrawCtx, f64)) -> Option<Vec<u8>> {
    let (device, queue) = try_device()?;
    let target = Target::new(Arc::clone(&device), Arc::clone(&queue), SIZE, SIZE);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut ctx = WgpuGfxCtx::new(device, queue, format, SIZE as f32, SIZE as f32);
    ctx.reset(SIZE as f32, SIZE as f32);
    ctx.clear(Color::white());
    ctx.scale(scale, scale);
    paint(&mut ctx, k);
    ctx.flush_to_surface(&target.view);
    Some(target.read())
}

fn assert_same(paint: fn(&mut dyn DrawCtx, f64)) {
    let (Some(scaled), Some(large)) = (render(8.0, 1.0, paint), render(1.0, 8.0, paint)) else {
        eprintln!("SKIP: no GPU adapter");
        return;
    };
    assert!(large.contains(&0), "something is drawn");
    let differs = scaled.iter().zip(&large).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(differs <= Some(2), "{differs:?}");
}

#[test]
fn a_round_shape_drawn_larger_has_no_corners() {
    assert_same(shapes);
}

#[test]
fn a_clip_drawn_larger_has_no_corners() {
    assert_same(|ctx, k| {
        ctx.save();
        ctx.begin_path();
        ctx.move_to(2.0 * k, 2.0 * k);
        ctx.cubic_to(2.0 * k, 50.0 * k, 38.0 * k, 50.0 * k, 38.0 * k, 2.0 * k);
        ctx.clip_path();
        ctx.set_fill_color(Color::black());
        ctx.begin_path();
        ctx.rect(0.0, 0.0, 40.0 * k, 40.0 * k);
        ctx.fill();
        ctx.restore();
    });
}

#[test]
fn a_batch_of_circles_drawn_larger_has_no_corners() {
    assert_same(|ctx, k| {
        ctx.set_fill_color(Color::black());
        ctx.fill_disjoint_circles(&[(10.0 * k, 10.0 * k), (29.0 * k, 29.0 * k)], 8.0 * k);
    });
}
