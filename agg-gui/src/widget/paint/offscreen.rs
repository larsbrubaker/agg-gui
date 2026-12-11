//! Offscreen paint variants: the subtree paint paths that render into an
//! intermediate target instead of straight onto the caller's `DrawCtx`.
//!
//! Split out of [`super`] (`widget/paint.rs`), which keeps the traversal and
//! dispatch logic; this module holds the three ways a subtree can be rendered
//! offscreen and then composited back:
//!
//! - [`paint_subtree_unified_backbuffer`] — dispatch on
//!   [`Widget::backbuffer_spec`](crate::widget::Widget::backbuffer_spec),
//!   routing to the GL or software path (the migration point between the
//!   unified [`BackbufferSpec`] and the older `backbuffer_cache_mut` API).
//! - [`paint_subtree_gl_backbuffer`] — retained GL FBO layers, composited by
//!   the backend and skipped entirely when the cached layer is still valid.
//! - [`paint_subtree_layer`] — transient compositing layers used for group
//!   opacity (see [`CompositingLayer`](crate::widget::CompositingLayer)).
//! - [`paint_subtree_backbuffered`] — CPU raster into a [`Framebuffer`] or an
//!   [`LcdBuffer`], cached as `Arc` byte planes on the widget and blitted via
//!   [`DrawCtx::draw_image_rgba_arc`] / `draw_lcd_backbuffer_arc`.
//!
//! Cache bookkeeping (dirty flags, size/epoch invalidation, content versions)
//! lives in `widget/backbuffer.rs`; this module only decides when to re-raster
//! and how to composite the result. Coordinate conventions are the same
//! logical Y-up ones documented in [`super`]. CPU rasters into a fresh sub
//! ctx run under `with_paint_lift_cleared`: that ctx never carries App's
//! keyboard-lift translate, so `logical_root_transform` must not remove it;
//! layers pushed onto App's own ctx keep it.

use std::sync::Arc;

use crate::framebuffer::Framebuffer;
use crate::gfx_ctx::GfxCtx;
use crate::lcd_coverage::LcdBuffer;
use crate::widget::keyboard_scroll::with_paint_lift_cleared;

use super::*;

/// Paints `widget`'s subtree (no overlay) into a fresh CPU sub ctx. That ctx has its own root:
/// the bitmap, without App's keyboard lift ([`with_paint_lift_cleared`]) and without the outer
/// paint clip, whose rects are in the outer root's coordinates ([`with_cleared_paint_clip`]), so
/// a clip query below it (`is_local_rect_in_paint_clip`, `skip_paint_when_clipped_out`) compares
/// like with like, and with nothing to compare against counts everything as visible.
fn paint_into_sub_ctx(widget: &mut dyn Widget, sub: &mut dyn DrawCtx) {
    with_paint_lift_cleared(|| {
        with_cleared_paint_clip(|| paint_subtree_direct_no_overlay(widget, sub))
    });
}

pub(super) fn paint_subtree_unified_backbuffer(
    widget: &mut dyn Widget,
    ctx: &mut dyn DrawCtx,
    include_overlay: bool,
) -> bool {
    let spec = widget.backbuffer_spec();
    if spec.kind == BackbufferKind::None {
        return false;
    }

    match spec.kind {
        BackbufferKind::GlFbo if ctx.supports_retained_layers() => {
            paint_subtree_gl_backbuffer(widget, ctx, include_overlay, spec);
            true
        }
        BackbufferKind::SoftwareRgba | BackbufferKind::SoftwareLcd
            // Existing CPU widgets still use `backbuffer_cache_mut`; the
            // unified spec provides the migration point without changing their
            // current behavior.
            if widget.backbuffer_cache_mut().is_some() => {
                paint_subtree_backbuffered(widget, ctx);
                true
            }
        _ => false,
    }
}

fn paint_subtree_gl_backbuffer(
    widget: &mut dyn Widget,
    ctx: &mut dyn DrawCtx,
    include_overlay: bool,
    spec: BackbufferSpec,
) {
    let b = widget.bounds();
    let layer_w = (b.width + spec.outsets.left + spec.outsets.right).max(1.0);
    let layer_h = (b.height + spec.outsets.bottom + spec.outsets.top).max(1.0);
    let subtree_needs_draw = widget.needs_draw();
    // The calling thread's epoch: the visuals are thread-local.
    let theme_epoch = crate::theme::current_thread_visuals_epoch();
    // The calling thread's epoch: the typography settings are thread-local,
    // so another thread's change (a parallel test) must not repaint this
    // thread's caches.
    let typography_epoch = crate::font_settings::current_thread_typography_epoch();
    let async_state_epoch = crate::animation::async_state_epoch();
    let (key, needs, async_moved) = {
        let Some(state) = widget.backbuffer_state_mut() else {
            paint_subtree_direct(widget, ctx);
            return;
        };
        let w = layer_w.ceil().max(1.0) as u32;
        let h = layer_h.ceil().max(1.0) as u32;
        let changed = state.width != w || state.height != h || state.spec_kind != spec.kind;
        let style_changed =
            state.theme_epoch != theme_epoch || state.typography_epoch != typography_epoch;
        let needs = !spec.cached || state.dirty || changed || style_changed || subtree_needs_draw;
        if changed {
            state.width = w;
            state.height = h;
            state.spec_kind = spec.kind;
        }
        (
            state.id(),
            needs,
            state.async_state_epoch != async_state_epoch,
        )
    };
    // As in the CPU path: the async-state epoch stales only a layer whose
    // widget can depend on it, asked only when the epoch moved; an opted-out
    // layer is stamped with this epoch (it holds this epoch's pixels).
    let needs_draw = needs || (async_moved && widget.depends_on_async_state());
    if async_moved && !needs_draw {
        if let Some(state) = widget.backbuffer_state_mut() {
            state.async_state_epoch = async_state_epoch;
        }
    }

    if spec.cached && !needs_draw {
        ctx.save();
        ctx.translate(-spec.outsets.left, -spec.outsets.bottom);
        // A layer rasterised at another scale composites as it is only when
        // the widget accepts it stretched (a zoom in progress); otherwise it
        // rasterises again below.
        let composited = ctx.composite_retained_layer(key, layer_w, layer_h, spec.alpha)
            || (widget.retained_layer_may_stretch()
                && ctx.composite_retained_layer_scaled(key, layer_w, layer_h, spec.alpha));
        ctx.restore();
        if composited {
            if let Some(state) = widget.backbuffer_state_mut() {
                state.composite_count = state.composite_count.saturating_add(1);
            }
            return;
        }
    }

    ctx.save();
    ctx.translate(-spec.outsets.left, -spec.outsets.bottom);
    if spec.cached {
        ctx.push_retained_layer_with_alpha(key, layer_w, layer_h, spec.alpha);
    } else {
        ctx.push_layer_with_alpha(layer_w, layer_h, spec.alpha);
    }
    ctx.translate(spec.outsets.left, spec.outsets.bottom);
    paint_subtree_direct_inner(widget, ctx, include_overlay, false);
    ctx.pop_layer();
    ctx.restore();

    if let Some(state) = widget.backbuffer_state_mut() {
        state.dirty = false;
        state.theme_epoch = theme_epoch;
        state.typography_epoch = typography_epoch;
        state.async_state_epoch = async_state_epoch;
        state.repaint_count = state.repaint_count.saturating_add(1);
        state.composite_count = state.composite_count.saturating_add(1);
    }
}

pub(super) fn paint_subtree_layer(
    widget: &mut dyn Widget,
    ctx: &mut dyn DrawCtx,
    include_overlay: bool,
    layer: crate::widget::CompositingLayer,
) {
    let b = widget.bounds();
    let layer_w = (b.width + layer.outset_left + layer.outset_right).max(1.0);
    let layer_h = (b.height + layer.outset_bottom + layer.outset_top).max(1.0);

    ctx.save();
    ctx.translate(-layer.outset_left, -layer.outset_bottom);
    ctx.push_layer_with_alpha(layer_w, layer_h, layer.alpha);
    ctx.translate(layer.outset_left, layer.outset_bottom);
    paint_subtree_direct_inner(widget, ctx, include_overlay, false);
    ctx.pop_layer();
    ctx.restore();
}

/// The logical `(y, height)` of the clip [`paint_subtree_backbuffered`]
/// applies for a band blit clip `(lo, hi)` (widget-local Y-up logical rows)
/// at `dps_y` physical px per logical px: whole physical rows, `lo` rounded
/// down and `hi` up. That is how the widget's own raster clip rounds the same
/// edge (an LCD mask composites into every row its clip touches), so the blit
/// shows the rows a raster clipped to `(lo, hi)` at the live offset would.
/// The widget's origin sits on a physical row (the blit runs after
/// `snap_to_pixel`); the rect is inset by a hair inside those rows, so both
/// of its edges are row-aligned up to the hair and a backend's own rounding
/// keeps exactly those rows: it cannot add a row to float error in
/// `row / dps_y * dps_y`, and a scissor that floors its origin and ceils its
/// height (wgpu's) cannot drop one, as it can for an edge off a row boundary.
fn band_clip_rows(lo: f64, hi: f64, dps_y: f64) -> (f64, f64) {
    const HAIR: f64 = 1e-3;
    let lo_row = (lo * dps_y).floor();
    let hi_row = (hi * dps_y).ceil().max(lo_row);
    if hi_row - lo_row < 2.0 * HAIR {
        return (lo_row / dps_y, 0.0);
    }
    (
        (lo_row + HAIR) / dps_y,
        (hi_row - lo_row - 2.0 * HAIR) / dps_y,
    )
}

/// Backbuffered paint: re-raster through AGG if dirty, blit the cached
/// bitmap via `draw_image_rgba_arc` regardless.
///
/// # HiDPI
///
/// The backing bitmap is allocated at **physical pixel** dimensions
/// (`bounds × device_scale`) and the sub-ctx running the widget's paint has
/// a matching `scale(dps, dps)` applied.  This means glyph outlines are
/// rasterised at the physical grid — "true" HiDPI rendering, not pixel
/// doubling — and the outer blit then draws the physical-sized image at the
/// widget's logical rect, which the outer CTM (also scaled by dps) maps 1:1
/// back to physical pixels.  Net: logical layout, physical rasterisation,
/// zero upscale blur.
pub(super) fn paint_subtree_backbuffered(widget: &mut dyn Widget, ctx: &mut dyn DrawCtx) {
    // Snap the outer CTM to the pixel grid BEFORE blitting the cached
    // bitmap.  `draw_image_rgba_arc` uses a NEAREST filter for Arc-keyed
    // textures (1:1 blit lane), so a fractional CTM translation shifts
    // every screen pixel by a sub-texel amount — reading back interpolated
    // near-black/near-white instead of the crisp AGG output.  Snapping
    // here restores the "AGG rasterised it, show it at the pixel grid"
    // contract the old pre-refactor code preserved.
    ctx.save();
    ctx.snap_to_pixel();

    // TEMPORARY env-gated per-section timing (AGG_PAINT_TIMING). See
    // `paint_timing.rs`. Cheap when disabled: every `pt::start()`/`pt::ms()`
    // reduces to a cached bool load and the accumulators stay untouched.
    use crate::widget::paint_timing as pt;
    let timing = pt::enabled();
    let mut tm = pt::PaintTiming::default();

    let b = widget.bounds();
    // Rasterise at the CURRENT CTM scale, not the bare device-pixel ratio.
    // The on-screen footprint of this widget is `bounds × ctm_scale`, where
    // `ctm_scale = device_scale × ux_scale` at the top level (and may be just
    // `device_scale` inside an offscreen layer that reset its transform).
    // Sizing the offscreen bitmap to `device_scale` only — as this code used
    // to — left the cached bitmap at `1/ux_scale` of its destination quad, so
    // on mobile (ux_scale ≈ 1.7) every CPU-backbuffered widget (the menu bar,
    // Labels) rendered shrunken inside its layout slot while sibling
    // GL-FBO widgets (Windows), which allocate their layer via
    // `layer_scale_from_transform`, scaled correctly.  Matching the CTM scale
    // here puts both paths on the same footing and gives a true 1:1 blit.
    let (sx, sy) = ctx.transform().scaling_abs();
    let dps_x = sx.max(1e-6);
    let dps_y = sy.max(1e-6);

    // Over-scan band (scrolling widgets only — see `Widget::backbuffer_band`).
    // The band raster covers the viewport plus `overscan_*` extra logical px
    // above/below, so ordinary scrolling within the band is a pure blit offset.
    // Quantize the extents and the blit offset to whole PHYSICAL pixels so the
    // LCD subpixel structure is never resampled by a fractional shift.
    let band = widget.backbuffer_band();
    // The rows the band blit may show, read with the band (see the blit below).
    let band_clip = band.and_then(|_| widget.backbuffer_band_clip_y());
    // Ink outset (text overhanging its one-em box, `Widget::backbuffer_ink_outset`):
    // the same taller buffer as a band, rounded out to whole physical pixels so
    // no partly covered row is lost, and blitted unclipped by the widget's bounds.
    let ink = match band {
        Some(_) => None,
        None => widget.backbuffer_ink_outset(),
    };
    let (over_top_phys, over_bottom_phys, blit_dy_phys) = match (band, ink) {
        (Some(bd), _) => (
            (bd.overscan_top.max(0.0) * dps_y).round() as u32,
            (bd.overscan_bottom.max(0.0) * dps_y).round() as u32,
            (bd.blit_dy * dps_y).round(),
        ),
        (None, Some((below, above))) => (
            (above.max(0.0) * dps_y).ceil() as u32,
            (below.max(0.0) * dps_y).ceil() as u32,
            0.0,
        ),
        (None, None) => (0, 0, 0.0),
    };

    // Physical pixel dimensions of the offscreen render target. The band grows
    // only vertically (text scrolls vertically); width is unaffected.
    let w_phys = (b.width * dps_x).ceil().max(1.0) as u32;
    let base_h_phys = (b.height * dps_y).ceil().max(1.0) as u32;
    let h_phys = base_h_phys + over_top_phys + over_bottom_phys;
    // Logical translate that places the widget's own origin above the
    // bottom over-scan margin inside the taller buffer (physical-aligned).
    let over_bottom_logical = over_bottom_phys as f64 / dps_y;
    // Logical dimensions used as the blit destination rect.  **Must** be
    // derived from `w_phys / dps` rather than `b.width` so the quad the
    // bitmap is drawn into matches the bitmap's actual pixel extent.  If
    // `b.width` is non-integer (e.g. 19.5 for a sidebar Label), using
    // it as `dst_w` stretches a 20-pixel bitmap into a 19.5-pixel quad —
    // sub-pixel shrink that drops partial-coverage rows at the edges,
    // which reads as a faint fade along the top / bottom of the glyph.
    // Pre-HiDPI the blit used the bitmap's integer pixel size directly;
    // this restores that contract for the logical-units pipeline.
    let w_logical = w_phys as f64 / dps_x;
    let h_logical = h_phys as f64 / dps_y;

    // Decide whether to re-raster.  Size change invalidates; so does a
    // mode swap — if the cache holds `Rgba` bytes but the widget now
    // wants `LcdCoverage` (or vice versa) we must re-raster through the
    // correct pipeline.  Mode membership is recorded implicitly by
    // `cache.lcd_alpha`: `Some` means LCD cache, `None` means Rgba.
    let mode = widget.backbuffer_mode();
    let mode_is_lcd = matches!(mode, BackbufferMode::LcdCoverage);
    // The calling thread's epoch: the visuals are thread-local.
    let theme_epoch = crate::theme::current_thread_visuals_epoch();
    // The calling thread's epoch: the typography settings are thread-local,
    // so another thread's change (a parallel test) must not repaint this
    // thread's caches.
    let typography_epoch = crate::font_settings::current_thread_typography_epoch();
    let async_state_epoch = crate::animation::async_state_epoch();
    let (needs, has_bitmap, async_moved) = {
        let cache = widget
            .backbuffer_cache_mut()
            .expect("backbuffered widget must return Some from backbuffer_cache_mut");
        let cache_is_lcd = cache.lcd_alpha.is_some();
        let needs = cache.dirty
            || cache.pixels.is_none()
            || cache.width != w_phys
            || cache.height != h_phys
            || cache_is_lcd != mode_is_lcd
            || cache.theme_epoch != theme_epoch
            || cache.typography_epoch != typography_epoch;
        let async_moved = cache.async_state_epoch != async_state_epoch;
        (needs, cache.pixels.is_some(), async_moved)
    };
    // The async-state epoch stales only a widget whose pixels can depend on
    // it (`Widget::depends_on_async_state`), asked only when the epoch moved.
    let async_stale = async_moved && widget.depends_on_async_state();
    let needs_raster = needs || async_stale;
    if async_moved && !needs_raster {
        // An opted-out widget's cache holds this epoch's pixels: stamp it, so
        // later frames do not ask again until the epoch moves again.
        widget.backbuffer_cache_mut().unwrap().async_state_epoch = async_state_epoch;
    }

    if needs_raster {
        // One raster of the published pixels: exactly one of the strip path
        // and the full path below runs, and each stamps `content_version` once.
        crate::paint_work::record_backbuffer_raster();
        // Allocate a fresh render target whose format matches the
        // widget's chosen backbuffer mode, paint the subtree into it,
        // then convert to top-down RGBA for the cache (the blit lane
        // expects `(R, G, B, A)` rows top-first).
        //
        // `LcdCoverage` mode now uses an `LcdGfxCtx` over an `LcdBuffer`
        // — every primitive (fill, stroke, text, image) flows through
        // the per-channel LCD pipeline, so child widgets that paint
        // into this widget's backbuffer compose correctly with
        // LCD-treated text instead of breaking the per-channel
        // coverage at the first non-text fill (the alpha bug the
        // search-box screenshot showed before this change).
        // Each branch produces `(pixels, lcd_alpha)` top-down:
        //   - `Rgba`: `pixels` = straight-alpha RGBA8; `lcd_alpha` = None.
        //   - `LcdCoverage`: `pixels` = premultiplied colour plane (3 B/px);
        //     `lcd_alpha` = per-channel alpha plane (3 B/px).  The blit
        //     step below picks a compositor based on which is present.
        //
        // Over-scan band partial re-raster: if the retained LCD buffer is still
        // valid (same size / mode / styling epochs and a live cached bitmap),
        // reuse it so a band widget can repaint ONLY its dirty line strip and
        // keep every other row of the (up to 2×-viewport) buffer intact —
        // turning a keystroke from a full re-raster into a small strip fill +
        // one buffer-sized flip. `partial_allowed` grants the widget that
        // permission; a full repaint (first raster, resize, re-anchor, theme
        // flip) leaves it false and rebuilds the whole band. Confined to the
        // band + LCD path, so no other widget pays for the retained buffer.
        let partial_reuse = band.is_some() && mode_is_lcd && {
            let cache = widget.backbuffer_cache_mut().unwrap();
            cache.pixels.is_some()
                && cache.theme_epoch == theme_epoch
                && cache.typography_epoch == typography_epoch
                && !async_stale
                && cache
                    .lcd_buffer
                    .as_ref()
                    .is_some_and(|b| b.width() == w_phys && b.height() == h_phys)
        };
        // Is this a *granted, confined* strip update of the retained top-down
        // planes rather than a full rebuild? Three things must line up:
        //   1. the retained buffer can be reused (`partial_reuse`);
        //   2. the widget planned a confined strip (`band.dirty_strip_y`);
        //   3. the retained published planes are actually reusable (both Some and
        //      full-size), since we mutate them in place through `Arc::make_mut`.
        // Any miss → the full path below (fresh flipped planes + new Arcs), and
        // the widget is told to repaint everything (`partial_allowed` false).
        //
        // The strip is snapped out to whole device rows here, once: the sub
        // ctx maps logical y → Y-up physical `y * dps_y + over_bottom_phys`,
        // and the top-down row of a Y-up physical row `y_phys` is
        // `h_phys - y_phys` from the top edge. Those rows are cleared to
        // transparent, the widget repaints exactly them (it reads the extent
        // back from `partial_strip_y`), and they are copied: nothing builds up
        // over the last raster at the strip's anti-aliased or LCD-filtered
        // edges, and at a fractional scale no row is left cleared.
        let plane_len = (w_phys as usize) * (h_phys as usize) * 3;
        let planes_ok = partial_reuse && {
            let cache = widget.backbuffer_cache_mut().unwrap();
            cache.pixels.as_ref().is_some_and(|p| p.len() == plane_len)
                && cache
                    .lcd_alpha
                    .as_ref()
                    .is_some_and(|a| a.len() == plane_len)
        };
        let strip_rows: Option<(u32, u32)> = if planes_ok {
            band.and_then(|b| b.dirty_strip_y).map(|(lo, hi)| {
                let y_lo_phys = lo * dps_y + over_bottom_phys as f64;
                let y_hi_phys = hi * dps_y + over_bottom_phys as f64;
                let h = h_phys as f64;
                let row_start = (h - y_hi_phys).floor().clamp(0.0, h) as u32;
                let row_end = (h - y_lo_phys).ceil().clamp(0.0, h) as u32;
                (row_start, row_end)
            })
        } else {
            None
        };
        {
            let cache = widget.backbuffer_cache_mut().unwrap();
            cache.partial_allowed = strip_rows.is_some();
            cache.partial_strip_y = strip_rows.map(|(row_start, row_end)| {
                let y_of =
                    |row: u32| (h_phys as f64 - row as f64 - over_bottom_phys as f64) / dps_y;
                (y_of(row_end), y_of(row_start))
            });
        }
        let mut reused_buf = if partial_reuse {
            widget.backbuffer_cache_mut().unwrap().lcd_buffer.take()
        } else {
            None
        };
        // With no strip the widget repaints its whole band, into the retained
        // buffer when one was reused: clear it first, so partly covered edge
        // pixels composite as onto a fresh buffer instead of building up over
        // the last raster's.
        if strip_rows.is_none() {
            if let Some(buf) = reused_buf.as_mut() {
                buf.clear(crate::color::Color::rgba(0.0, 0.0, 0.0, 0.0));
            }
        }

        // Strip fast path (LCD band only): paint the edited line strip into the
        // reused buffer, then copy ONLY those rows of the flipped planes into the
        // retained Arcs in place. `Arc::make_mut` keeps the byte-buffer address
        // stable (a Vec move preserves its heap pointer even when outstanding
        // Weaks force a new Arc), so GPU backends key change detection on
        // `content_version` — bumped here — rather than pointer identity. No
        // whole-buffer flip, no fresh plane allocation: the win this step buys.
        let strip_done =
            if let (BackbufferMode::LcdCoverage, Some((row_start, row_end))) = (mode, strip_rows) {
                let mut buf = reused_buf
                    .take()
                    .expect("strip path requires the retained band buffer");
                buf.clear_rows_top_down(row_start, row_end);
                {
                    let t_setup = pt::start();
                    let mut sub = crate::lcd_gfx_ctx::LcdGfxCtx::new(&mut buf);
                    if (dps_x - 1.0).abs() > 1e-6 || (dps_y - 1.0).abs() > 1e-6 {
                        sub.scale(dps_x, dps_y);
                    }
                    if over_bottom_logical != 0.0 {
                        sub.translate(0.0, over_bottom_logical);
                    }
                    tm.lcd_ctx_setup_ms += pt::ms(&t_setup);
                    let t_paint = pt::start();
                    paint_into_sub_ctx(widget, &mut sub);
                    tm.widget_paint_ms += pt::ms(&t_paint);
                }
                let cache = widget.backbuffer_cache_mut().unwrap();
                {
                    // Disjoint field borrows: `pixels` and `lcd_alpha` are distinct
                    // Arcs, both guaranteed Some + full-size by the `strip_rows`
                    // preconditions above.
                    let t_mkmut = pt::start();
                    let dst_color = Arc::make_mut(cache.pixels.as_mut().unwrap());
                    let dst_alpha = Arc::make_mut(cache.lcd_alpha.as_mut().unwrap());
                    tm.make_mut_ms += pt::ms(&t_mkmut);
                    let t_copy = pt::start();
                    buf.copy_rows_flipped_into(row_start, row_end, dst_color, dst_alpha);
                    tm.rowcopy_ms += pt::ms(&t_copy);
                }
                tm.plane_update_ms = tm.make_mut_ms + tm.rowcopy_ms;
                tm.is_strip = true;
                tm.strip_rows = Some((row_start, row_end));
                cache.width = w_phys;
                cache.height = h_phys;
                cache.dirty = false;
                cache.theme_epoch = theme_epoch;
                cache.typography_epoch = typography_epoch;
                cache.async_state_epoch = async_state_epoch;
                cache.content_version = next_content_version();
                cache.lcd_buffer = Some(buf);
                true
            } else {
                false
            };

        // Buffer to hand back to the cache after this raster (band path only, so
        // non-band widgets keep dropping their scratch buffer as before).
        let mut retained_buf: Option<LcdBuffer> = None;
        if !strip_done {
            let (pixels_bytes, lcd_alpha_bytes): (Vec<u8>, Option<Vec<u8>>) = match mode {
                BackbufferMode::Rgba => {
                    let mut fb = Framebuffer::new(w_phys, h_phys);
                    {
                        let mut sub = GfxCtx::new(&mut fb);
                        sub.set_lcd_mode(false); // RGBA mode never uses LCD text
                        if (dps_x - 1.0).abs() > 1e-6 || (dps_y - 1.0).abs() > 1e-6 {
                            // Widgets paint in logical coords — scale the sub ctx
                            // so their drawing lands on the physical pixel grid.
                            sub.scale(dps_x, dps_y);
                        }
                        // Band or ink outset: reserve the bottom margin so the widget's
                        // own origin sits above it inside the taller buffer.
                        if over_bottom_logical != 0.0 {
                            sub.translate(0.0, over_bottom_logical);
                        }
                        paint_into_sub_ctx(widget, &mut sub);
                    }
                    // Two conversions to make the bitmap directly blittable:
                    //   1. Row order — Framebuffer is Y-up, blit lane is top-down.
                    //   2. Alpha format — AGG writes premultiplied; the blend
                    //      function expects straight alpha so that half-coverage
                    //      AA edges composite without the dark-fringe artifact.
                    let mut pixels = fb.pixels_flipped();
                    crate::framebuffer::unpremultiply_rgba_inplace(&mut pixels);
                    (pixels, None)
                }
                BackbufferMode::LcdCoverage => {
                    // The LCD pipeline is strictly WRITE-only.  The buffer
                    // starts at zero coverage everywhere; the widget paints
                    // into it via an `LcdGfxCtx` (an opaque background of
                    // its own, or none, leaving the rest transparent); then
                    // the two planes (premultiplied colour + per-channel
                    // alpha) are cached and composited onto the destination
                    // at blit time via `draw_lcd_backbuffer_arc` — which
                    // preserves LCD per-channel chroma through the cache.
                    //
                    // We deliberately do NOT read from any destination —
                    // seeding the buffer from the parent's pixels would
                    // tie the cache's validity to the widget's current
                    // screen position (stale on scroll / reparent), stall
                    // the GPU pipeline on GL (glReadPixels is sync), and
                    // break on backends that can't read their own target.
                    // Reuse the retained band buffer when the widget is doing a
                    // strip-only repaint; otherwise start from a fresh (zeroed)
                    // buffer for a full rebuild.
                    let t_setup = pt::start();
                    let mut buf = reused_buf.unwrap_or_else(|| LcdBuffer::new(w_phys, h_phys));
                    {
                        let mut sub = crate::lcd_gfx_ctx::LcdGfxCtx::new(&mut buf);
                        if (dps_x - 1.0).abs() > 1e-6 || (dps_y - 1.0).abs() > 1e-6 {
                            // Match the RGBA branch: widgets paint in logical
                            // coords; the sub ctx's scale transforms them into
                            // the physical-pixel LCD buffer.
                            sub.scale(dps_x, dps_y);
                        }
                        // Band or ink outset: reserve the bottom margin (see RGBA branch).
                        if over_bottom_logical != 0.0 {
                            sub.translate(0.0, over_bottom_logical);
                        }
                        tm.lcd_ctx_setup_ms += pt::ms(&t_setup);
                        let t_paint = pt::start();
                        paint_into_sub_ctx(widget, &mut sub);
                        tm.widget_paint_ms += pt::ms(&t_paint);
                    }
                    let t_plane = pt::start();
                    let planes = (buf.color_plane_flipped(), Some(buf.alpha_plane_flipped()));
                    tm.plane_update_ms += pt::ms(&t_plane);
                    // Keep the buffer alive for the next partial re-raster (band
                    // path only). Non-band LCD widgets let it drop.
                    if band.is_some() {
                        retained_buf = Some(buf);
                    }
                    planes
                }
            };
            let t_arc = pt::start();
            let pixels = Arc::new(pixels_bytes);
            let lcd_alpha = lcd_alpha_bytes.map(Arc::new);
            tm.plane_update_ms += pt::ms(&t_arc);

            let cache = widget.backbuffer_cache_mut().unwrap();
            cache.pixels = Some(Arc::clone(&pixels));
            cache.lcd_alpha = lcd_alpha.as_ref().map(Arc::clone);
            cache.width = w_phys;
            cache.height = h_phys;
            cache.dirty = false;
            cache.theme_epoch = theme_epoch;
            cache.typography_epoch = typography_epoch;
            cache.async_state_epoch = async_state_epoch;
            // Full rebuild replaced the whole plane content (fresh Arcs), so
            // stamp a new revision uniformly with the strip path — backends
            // re-upload on any published-content change either way.
            cache.content_version = next_content_version();
            // Retain (band) or drop (everyone else) the scratch LCD buffer.
            cache.lcd_buffer = retained_buf;
        }
    }

    tm.did_raster = needs_raster;
    tm.h_phys = h_phys;

    // Blit the cached bitmap onto the outer ctx.  Two paths:
    //
    //   - `Rgba` cache (no `lcd_alpha`): a single RGBA8 texture via the
    //     standard image-blit lane.  Alpha-aware SrcOver at the blend
    //     stage handles transparency.
    //
    //   - `LcdCoverage` cache (`lcd_alpha` is `Some`): two 3-byte/pixel
    //     planes — premultiplied colour + per-channel alpha.  The
    //     backend's `draw_lcd_backbuffer_arc` composites them with
    //     per-channel src-over, preserving LCD chroma through the
    //     cache round-trip (grayscale AA on backends that fall back
    //     to the default trait impl).
    let cache = widget.backbuffer_cache_mut().unwrap();
    // Image is physical-sized; dst is logical.  The bitmap was rasterised at
    // the current CTM scale (`dps_x`/`dps_y`), and the outer CTM applies that
    // same scale to the logical dst rect, so logical dst × ctm_scale ==
    // physical dst == bitmap size, giving a 1:1 texel-to-pixel blit (no
    // up/downscale blur).
    let img_w = cache.width;
    let img_h = cache.height;
    // Content revision for backends keying a GPU texture on buffer identity: an
    // in-place strip edit keeps the plane pointer stable, so the version is what
    // signals "re-upload" (see `draw_lcd_backbuffer_arc`).
    let content_version = cache.content_version;
    if band.is_some() {
        // Band blit: shift the taller buffer by the (physical-quantized) scroll
        // residual minus the bottom over-scan margin, then clip to the widget's
        // bounds so the over-scan margins never paint over sibling widgets. The
        // shift goes through `ctx.translate` (not the `dst_y` arg) so it scales
        // with the CTM and lands on physical pixels on every backend. `dst_h`
        // stays the full buffer height, keeping the blit a 1:1 (unscaled) copy.
        let shift_logical = (blit_dy_phys - over_bottom_phys as f64) / dps_y;
        ctx.save();
        ctx.clip_rect(0.0, 0.0, b.width, b.height);
        // A widget that cannot hide band rows itself (a frameless text area's
        // padding) narrows the blit to the rows it may show, fixed in the
        // widget (see `Widget::backbuffer_band_clip_y`).
        if let Some((lo, hi)) = band_clip {
            let (y, h) = band_clip_rows(lo, hi, dps_y);
            ctx.clip_rect(0.0, y, b.width, h);
        }
        ctx.translate(0.0, shift_logical);
        let t_blit = pt::start();
        match (cache.pixels.as_ref(), cache.lcd_alpha.as_ref()) {
            (Some(color), Some(alpha)) => {
                ctx.draw_lcd_backbuffer_arc(
                    color,
                    alpha,
                    content_version,
                    img_w,
                    img_h,
                    0.0,
                    0.0,
                    w_logical,
                    h_logical,
                );
            }
            (Some(bmp), None) => {
                ctx.draw_image_rgba_arc(bmp, img_w, img_h, 0.0, 0.0, w_logical, h_logical);
            }
            _ => {}
        }
        tm.blit_ms += pt::ms(&t_blit);
        ctx.restore();
    } else {
        // An ink outset's bottom margin sits below the widget's origin.
        let ink_shift = over_bottom_phys as f64 / dps_y;
        if ink_shift != 0.0 {
            ctx.save();
            ctx.translate(0.0, -ink_shift);
        }
        let t_blit = pt::start();
        match (cache.pixels.as_ref(), cache.lcd_alpha.as_ref()) {
            (Some(color), Some(alpha)) => {
                ctx.draw_lcd_backbuffer_arc(
                    color,
                    alpha,
                    content_version,
                    img_w,
                    img_h,
                    0.0,
                    0.0,
                    w_logical,
                    h_logical,
                );
            }
            (Some(bmp), None) => {
                ctx.draw_image_rgba_arc(bmp, img_w, img_h, 0.0, 0.0, w_logical, h_logical);
            }
            _ => {}
        }
        tm.blit_ms += pt::ms(&t_blit);
        if ink_shift != 0.0 {
            ctx.restore();
        }
    }
    let _ = has_bitmap;

    // Overlay paint runs AFTER the cache blit and paints directly onto
    // the outer ctx.  Widgets use this for content that changes too
    // often to be worth caching — the canonical case is `TextField`'s
    // blinking cursor, which flips twice per second and would otherwise
    // invalidate the cache 2×/s.  With overlay, cursor is drawn fresh
    // each frame onto the already-blitted bg+text; the cache only
    // invalidates when the text/focus/selection actually changes.
    //
    // `paint_subtree_direct` has the same overlay call after children
    // (see its own body); this keeps the two paint paths consistent.
    let t_overlay = pt::start();
    super::contained(ctx, |ctx| widget.paint_overlay(ctx));
    tm.overlay_ms += pt::ms(&t_overlay);

    if timing {
        tm.emit();
    }

    ctx.restore(); // pops the snap_to_pixel save above.
}
