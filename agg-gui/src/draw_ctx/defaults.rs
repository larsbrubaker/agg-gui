//! Free-function bodies for [`crate::draw_ctx::DrawCtx`]'s default methods.
//!
//! The `DrawCtx` trait deliberately ships working defaults for a handful of
//! methods (elliptical arcs, pixel snapping, the clip-respecting clear, the
//! corner-quad and LCD-plane fallbacks) so every backend gets them for free.  Their *logic* lives here,
//! as plain functions, and the trait defaults are thin adapters that replay
//! the result through the backend's own primitives.
//!
//! It also holds the `PathStorage` helpers behind `arc_to` / `circle`
//! ([`append_arc`], [`append_circle`]), shared by every `PathStorage`-backed
//! context (`GfxCtx`, `LcdGfxCtx`, agg-gui-wgpu's `WgpuGfxCtx`) so their
//! subpath semantics cannot drift apart.
//!
//! Splitting them out keeps `draw_ctx.rs` — which is primarily an interface
//! definition plus its documentation — inside the project's file-length
//! budget, and makes the maths unit-testable without a rendering backend.

use agg_rust::arc::Arc as AggArc;
use agg_rust::basics::is_vertex;
use agg_rust::path_storage::PathStorage;
use agg_rust::rounded_rect::RoundedRect;
use agg_rust::trans_affine::TransAffine;

pub use crate::curve_flattening::curve_approximation_scale;

// ---------------------------------------------------------------------------
// Circular arcs on a PathStorage
// ---------------------------------------------------------------------------

/// Append a circular arc to `path` with the pen down — the body of every
/// `PathStorage`-backed [`crate::draw_ctx::DrawCtx::arc_to`].
///
/// When the path's last command is a vertex (an open subpath), the arc
/// continues that subpath: its start point is reached with a `line_to`
/// (dropped when it coincides with the pen), as HTML canvas `arc()` does.
/// On an empty path, or after `close_path`, the arc begins a new subpath
/// with a `move_to`.  agg's `join_path` alone would also turn the move into
/// a line after a close, drawing a chord from the closed contour's start, so
/// that case uses `concat_path`.
pub fn append_arc(
    path: &mut PathStorage,
    cx: f64,
    cy: f64,
    r: f64,
    start_angle: f64,
    end_angle: f64,
    ccw: bool,
) {
    append_arc_for(
        path,
        &TransAffine::new(),
        cx,
        cy,
        r,
        start_angle,
        end_angle,
        ccw,
    );
}

/// How finely an arc drawn through `transform` is divided.  An arc is laid
/// down as straight segments when it is appended, so one drawn larger than its
/// own units has to be divided further or its corners show.  One drawn smaller
/// keeps the division it has at its own size.
fn arc_scale(transform: &TransAffine) -> f64 {
    curve_approximation_scale(transform).max(1.0)
}

/// [`append_arc`] for a path that will be drawn through `transform`.
#[allow(clippy::too_many_arguments)]
pub fn append_arc_for(
    path: &mut PathStorage,
    transform: &TransAffine,
    cx: f64,
    cy: f64,
    r: f64,
    start_angle: f64,
    end_angle: f64,
    ccw: bool,
) {
    let mut arc = AggArc::new(cx, cy, r, r, start_angle, end_angle, ccw);
    arc.set_approximation_scale(arc_scale(transform));
    let (mut x, mut y) = (0.0, 0.0);
    if is_vertex(path.last_vertex_xy(&mut x, &mut y)) {
        path.join_path(&mut arc, 0);
    } else {
        path.concat_path(&mut arc, 0);
    }
}

/// Append a full circle to `path` as its own closed subpath — the body of
/// every `PathStorage`-backed [`crate::draw_ctx::DrawCtx::circle`].  Unlike
/// [`append_arc`] it never joins the current subpath.
pub fn append_circle(path: &mut PathStorage, cx: f64, cy: f64, r: f64) {
    append_circle_for(path, &TransAffine::new(), cx, cy, r);
}

/// [`append_circle`] for a path that will be drawn through `transform`.
pub fn append_circle_for(
    path: &mut PathStorage,
    transform: &TransAffine,
    cx: f64,
    cy: f64,
    r: f64,
) {
    let mut arc = AggArc::new(cx, cy, r, r, 0.0, std::f64::consts::TAU, true);
    arc.set_approximation_scale(arc_scale(transform));
    path.concat_path(&mut arc, 0);
    path.close_polygon(agg_rust::basics::PATH_FLAGS_NONE);
}

/// Append a rounded rectangle (bottom-left `(x, y)`, corner radius `r`, no
/// larger than fits) to a `path` that will be drawn through `transform` — the
/// body of every `PathStorage`-backed
/// [`crate::draw_ctx::DrawCtx::rounded_rect`].
pub fn append_rounded_rect_for(
    path: &mut PathStorage,
    transform: &TransAffine,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    r: f64,
) {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    let mut rr = RoundedRect::new(x, y, x + w, y + h, r);
    rr.normalize_radius();
    rr.set_approximation_scale(arc_scale(transform));
    path.concat_path(&mut rr, 0);
}

// ---------------------------------------------------------------------------
// Elliptical arcs
// ---------------------------------------------------------------------------

/// [`DrawCtx::ellipse`](crate::draw_ctx::DrawCtx::ellipse)'s default: the
/// operations of [`ellipse_ops`] replayed on `ctx`.
#[allow(clippy::too_many_arguments)]
pub fn ellipse<C: crate::draw_ctx::DrawCtx + ?Sized>(
    ctx: &mut C,
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
    rotation: f64,
    start_angle: f64,
    end_angle: f64,
    ccw: bool,
) {
    for op in ellipse_ops(cx, cy, rx, ry, rotation, start_angle, end_angle, ccw) {
        match op {
            EllipseOp::MoveTo(x, y) => ctx.move_to(x, y),
            EllipseOp::CubicTo(c1x, c1y, c2x, c2y, x, y) => ctx.cubic_to(c1x, c1y, c2x, c2y, x, y),
            EllipseOp::ClosePath => ctx.close_path(),
        }
    }
}

/// One path operation emitted by [`ellipse_ops`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EllipseOp {
    MoveTo(f64, f64),
    CubicTo(f64, f64, f64, f64, f64, f64),
    ClosePath,
}

/// Lower a canvas-2D `ellipse(...)` call to a `move_to` + cubic Bézier chain.
///
/// Direction handling follows the canvas spec: the arc is a **full turn** only
/// when the sweep runs at least a whole revolution *in the requested
/// direction* (`end - start >= 2π` clockwise-in-angle, i.e. `!ccw`; or
/// `start - end >= 2π` for `ccw`).  Otherwise the sweep is normalised into the
/// half-open range `[0, 2π)` (`!ccw`) or `(-2π, 0]` (`ccw`), so e.g.
/// `ellipse(.., 0.0, -TAU, false)` degenerates to a zero-length arc rather
/// than silently drawing a full ellipse the wrong way round.
#[allow(clippy::too_many_arguments)]
pub fn ellipse_ops(
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
    rotation: f64,
    start_angle: f64,
    end_angle: f64,
    ccw: bool,
) -> Vec<EllipseOp> {
    use std::f64::consts::{FRAC_PI_2, TAU};

    let (sin_r, cos_r) = rotation.sin_cos();
    // Point on the rotated, translated ellipse at parameter `t`.
    let point = |t: f64| {
        let (st, ct) = t.sin_cos();
        let (ex, ey) = (rx * ct, ry * st);
        (cx + cos_r * ex - sin_r * ey, cy + sin_r * ex + cos_r * ey)
    };
    // Derivative d/dt of the same, rotated but not translated.
    let deriv = |t: f64| {
        let (st, ct) = t.sin_cos();
        let (ex, ey) = (-rx * st, ry * ct);
        (cos_r * ex - sin_r * ey, sin_r * ex + cos_r * ey)
    };

    let full = if ccw {
        start_angle - end_angle >= TAU
    } else {
        end_angle - start_angle >= TAU
    };
    let sweep = if full {
        if ccw {
            -TAU
        } else {
            TAU
        }
    } else if ccw {
        // Normalise into (-2π, 0]: sweep towards decreasing angle.
        -((start_angle - end_angle).rem_euclid(TAU))
    } else {
        // Normalise into [0, 2π): sweep towards increasing angle.
        (end_angle - start_angle).rem_euclid(TAU)
    };

    let (sx, sy) = point(start_angle);
    let mut ops = vec![EllipseOp::MoveTo(sx, sy)];
    if sweep.abs() < 1e-12 {
        return ops;
    }

    let segments = (sweep.abs() / FRAC_PI_2).ceil().max(1.0) as usize;
    let step = sweep / segments as f64;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    for i in 0..segments {
        let a = start_angle + step * i as f64;
        let b = a + step;
        let (p0x, p0y) = point(a);
        let (d0x, d0y) = deriv(a);
        let (p3x, p3y) = point(b);
        let (d3x, d3y) = deriv(b);
        ops.push(EllipseOp::CubicTo(
            p0x + k * d0x,
            p0y + k * d0y,
            p3x - k * d3x,
            p3y - k * d3y,
            p3x,
            p3y,
        ));
    }
    if full {
        ops.push(EllipseOp::ClosePath);
    }
    ops
}

// ---------------------------------------------------------------------------
// Pixel snapping
// ---------------------------------------------------------------------------

/// How far `t`'s translation lies from the NEAREST whole device pixel (each
/// component in `(-0.5, 0.5]`: an exact half pixel goes down, as flooring
/// put it, so the common centred-at-a-half layouts keep their pixels), or
/// `None` when it is already pixel-aligned.  Callers translate by the negated
/// pair to snap.
///
/// Nearest, not floor: a snapped widget is drawn within half a device pixel
/// of where layout (and so hit testing, automation rects and the popups it
/// anchors) puts it. Flooring moved it up to a whole pixel left and down,
/// which at fractional zooms (a node editor's canvas) showed as a control
/// drawn off its own drop-down list.
pub fn pixel_snap_offset(t: &TransAffine) -> Option<(f64, f64)> {
    let fx = t.tx - (t.tx - 0.5).ceil();
    let fy = t.ty - (t.ty - 0.5).ceil();
    if fx != 0.0 || fy != 0.0 {
        Some((fx, fy))
    } else {
        None
    }
}

/// The local `translate` step that moves `t`'s origin back onto a whole device
/// pixel.  `translate` steps in local units, which the scale stretches (a step
/// of `d` moves the origin by `d * scale`), so under a 1.5x scale the plain
/// `-fraction` landed 0.5 px off; dividing by the scale moves exactly
/// `-fraction` device pixels.  A rotated or sheared transform keeps the plain
/// step.
pub fn pixel_snap_step(t: &TransAffine) -> Option<(f64, f64)> {
    let (fx, fy) = pixel_snap_offset(t)?;
    if t.shx == 0.0 && t.shy == 0.0 && t.sx != 0.0 && t.sy != 0.0 {
        Some((-fx / t.sx, -fy / t.sy))
    } else {
        Some((-fx, -fy))
    }
}

// ---------------------------------------------------------------------------
// Corner-quad fallback
// ---------------------------------------------------------------------------

/// Axis-aligned bounding rect `(x, y, w, h)` of four quad corners — the
/// fallback destination for backends that cannot draw a distorted quad.
pub fn corners_bounding_rect(corners: [(f64, f64); 4]) -> (f64, f64, f64, f64) {
    let (min_x, min_y, max_x, max_y) = corners
        .iter()
        .fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |a, c| {
            (a.0.min(c.0), a.1.min(c.1), a.2.max(c.0), a.3.max(c.1))
        });
    (
        min_x,
        min_y,
        (max_x - min_x).max(0.0),
        (max_y - min_y).max(0.0),
    )
}

// ---------------------------------------------------------------------------
// LCD backbuffer collapse
// ---------------------------------------------------------------------------

/// Collapse a two-plane LCD-coverage backbuffer (premultiplied per-channel
/// colour + per-channel alpha, both 3 bytes per pixel, top-row-first) into
/// straight-alpha RGBA8, or `None` when either plane is too short.
///
/// Uses the same per-pixel rule as `LcdBuffer::to_rgba8_top_down_collapsed`
/// via [`crate::lcd_coverage::collapse_lcd_pixel`] — keeping the maths in one
/// place is deliberate: this site kept an independent `max` collapse after the
/// other was fixed, which is how the "LCD text is bolder" bug stayed alive on
/// the nested-backbuffer path.
pub fn collapse_lcd_planes(color: &[u8], alpha: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    let w_u = w as usize;
    let h_u = h as usize;
    if color.len() < w_u * h_u * 3 || alpha.len() < w_u * h_u * 3 {
        return None;
    }
    let mut rgba = vec![0u8; w_u * h_u * 4];
    for i in 0..(w_u * h_u) {
        let ci = i * 3;
        let di = i * 4;
        let px = crate::lcd_coverage::collapse_lcd_pixel(
            [color[ci], color[ci + 1], color[ci + 2]],
            [alpha[ci], alpha[ci + 1], alpha[ci + 2]],
        );
        rgba[di..di + 4].copy_from_slice(&px);
    }
    Some(rgba)
}

/// Body of [`crate::draw_ctx::DrawCtx::clear_clip`]: under an identity
/// transform, a rectangle far past any render target is filled in
/// `CompOp::Src` (copy) at full alpha, and the clip trims it to exactly its
/// own pixels.
pub fn clear_clip<C: crate::draw_ctx::DrawCtx + ?Sized>(ctx: &mut C, color: crate::color::Color) {
    // Far past any render target, and inside AGG's 24.8 fixed-point range
    // (|x| * 256 < 2^31) so the software rasterizer stays exact.
    const FAR: f64 = 1_000_000.0;
    ctx.save();
    ctx.reset_transform();
    ctx.set_blend_mode(agg_rust::comp_op::CompOp::Src);
    ctx.set_global_alpha(1.0);
    ctx.set_fill_color(color);
    ctx.begin_path();
    ctx.rect(-FAR, -FAR, 2.0 * FAR, 2.0 * FAR);
    ctx.fill();
    ctx.begin_path();
    ctx.restore();
}

/// [`DrawCtx::clear_rect`](crate::draw_ctx::DrawCtx::clear_rect)'s default: the
/// rectangle becomes the clip, in the target's own pixels, and is cleared.
pub fn clear_rect<C: crate::draw_ctx::DrawCtx + ?Sized>(
    ctx: &mut C,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    color: crate::color::Color,
) {
    ctx.save();
    ctx.reset_transform();
    ctx.clip_rect(x, y, w, h);
    ctx.clear_clip(color);
    ctx.restore();
}

/// [`DrawCtx::snap_to_pixel`](crate::draw_ctx::DrawCtx::snap_to_pixel)'s
/// default: translate by [`pixel_snap_step`] when the transform has one.
pub fn snap_to_pixel<C: crate::draw_ctx::DrawCtx + ?Sized>(ctx: &mut C) {
    if let Some((dx, dy)) = pixel_snap_step(&ctx.transform()) {
        ctx.translate(dx, dy);
    }
}

/// Compound-path implementation for the circle batch in [`crate::DrawCtx`].
pub fn fill_disjoint_circles<C: crate::DrawCtx + ?Sized>(
    ctx: &mut C,
    centers: &[(f64, f64)],
    radius: f64,
) {
    ctx.begin_path();
    if centers.is_empty() || !radius.is_finite() || radius <= 0. {
        return;
    }
    for &(x, y) in centers {
        ctx.circle(x, y, radius);
    }
    ctx.fill();
    ctx.begin_path();
}

#[cfg(test)]
mod circle_batch_tests {
    use crate::{Color, DrawCtx, Framebuffer, GfxCtx};

    #[test]
    fn dot_matrix_has_the_same_coverage_as_a_compound_path() {
        let render = |batch: bool| {
            let mut fb = Framebuffer::new(128, 48);
            let mut ctx = GfxCtx::new(&mut fb);
            ctx.scale(2., 2.);
            let points: Vec<_> = (0..30)
                .flat_map(|i| (0..7).map(move |j| (3. + 1.85 * i as f64, 4. + 1.85 * j as f64)))
                .collect();
            ctx.set_fill_color(Color::white());
            ctx.begin_path();
            ctx.rect(0., 0., 64., 24.);
            if batch {
                ctx.fill_disjoint_circles(&points, 0.76);
                // The batch must not leave a path for a later fill.
                ctx.set_fill_color(Color::black());
                ctx.fill();
            } else {
                ctx.begin_path();
                for (x, y) in points {
                    ctx.circle(x, y, 0.76);
                }
                ctx.fill();
            }
            fb.pixels_flipped()
        };
        let expected = render(false);
        assert!(expected.chunks_exact(4).filter(|p| p[3] > 100).count() > 300);
        assert!(render(true) == expected);
    }
}
