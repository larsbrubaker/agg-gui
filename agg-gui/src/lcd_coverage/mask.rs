//! LCD coverage masks: the text-mask cache, the full-buffer and bounded
//! mask entry points, and the per-channel composite onto an RGBA buffer.
//! The rasterization stage itself is [`super::mask_builder`]; the filter
//! stage is [`super::filter`]. The `_with` entry points shape the text under
//! [`TextShapeHints`] (`text/shape_hints.rs`), which the cache keys on.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use agg_rust::basics::is_vertex;

use agg_rust::path_storage::PathStorage;
use agg_rust::trans_affine::TransAffine;

use super::mask_builder::LcdMaskBuilder;
use crate::color::Color;
use crate::draw_ctx::FillRule;
use crate::text::{
    measure_text_metrics_with, shape_text, shape_text_snapped, Font, TextShapeHints,
};

/// Identity transform — exposed so call sites that don't otherwise
/// depend on `agg_rust::trans_affine::TransAffine` can pass one.
pub fn identity_xform() -> TransAffine {
    TransAffine::new()
}

// ---------------------------------------------------------------------------
// Cached LCD text raster
// ---------------------------------------------------------------------------
//
// The mask is fully determined by `(text, font id, font_size)` — colour is
// applied at composite time, and placement coordinates are just translations
// the caller handles.  Caching keeps `fill_text` roughly as fast as the old
// grayscale path: AGG rasterisation runs once per unique text string, and
// GL backends can further cache the uploaded texture keyed on the returned
// `Arc`'s pointer identity (see `demo-gl`'s `arc_texture_cache` pattern).

/// Result of [`rasterize_text_lcd_cached`].  Callers composite the mask
/// at `(x - baseline_x_in_mask, y - baseline_y_in_mask)` where `(x, y)`
/// is the target baseline position in local / screen coordinates.
pub struct CachedLcdText {
    /// 3-byte-per-pixel coverage mask, Y-up (row 0 = bottom).  Shared
    /// `Arc` so GL backends can key a texture cache on its pointer
    /// identity — one upload per unique raster result.
    pub pixels: Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    /// Mask-local x of the glyph origin (= padding inset).
    pub baseline_x_in_mask: f64,
    /// Mask-local Y-up y of the glyph baseline.
    pub baseline_y_in_mask: f64,
}

const MASK_PAD: f64 = 2.0;

/// Device rows a placed text mask reaches past [`text_mask_ink_bound_px`] on
/// either side of the baseline: the mask's [`MASK_PAD`], up to one row from
/// rounding its height up, half a row from rounding its baseline row (hinting
/// on) and half a row from placing the mask on a whole device row
/// (`LcdGfxCtx::fill_text`).
pub(super) const TEXT_MASK_OVERHANG_PX: f64 = MASK_PAD + 2.0;

/// The vertical ink bound `(above, below)` the baseline (both positive) that
/// sizes every text mask of `font` at `size`, whatever the text: a mask spans
/// the ascender and descender in force and the outline bounds of the glyphs
/// of `font` it draws ([`text_mask_ink_extent`]), which the face's `head`
/// bounding box encloses. Glyphs drawn from a fallback face are cropped to
/// this mask, so the primary face alone bounds it. Never less than
/// [`Font::ink_extent_px`].
pub(crate) fn text_mask_ink_bound_px(font: &Font, size: f64) -> (f64, f64) {
    let (ink_above, ink_below) = font.ink_extent_px(size);
    let scale = size / f64::from(font.units_per_em().max(1));
    let (bbox_above, bbox_below) = font.with_ttf_face(|t| {
        let r = t.global_bounding_box();
        (f64::from(r.y_max) * scale, -f64::from(r.y_min) * scale)
    });
    (
        ink_above.max(bbox_above).max(font.ascender_px(size)),
        ink_below.max(bbox_below).max(font.descender_px(size)),
    )
}

/// How far `(above, below)` a baseline at any device position a text mask of
/// `font` at `size` (device px) can reach once placed, in device px: the ink
/// bound plus [`TEXT_MASK_OVERHANG_PX`]. Text drawn from a mask puts no ink
/// outside its rows, so this bounds that text's ink, stacked marks included.
pub(crate) fn text_mask_reach_px(font: &Font, size: f64) -> (f64, f64) {
    let (above, below) = text_mask_ink_bound_px(font, size);
    (above + TEXT_MASK_OVERHANG_PX, below + TEXT_MASK_OVERHANG_PX)
}

/// The vertical ink extent `(above, below)` a mask of `text` spans: the
/// ascender and descender in force, grown to the outline bounds of the
/// glyphs of `font` being drawn. Music and icon fonts deliberately overflow
/// their ascender/descender (a SMuFL treble clef spans staff spaces far past
/// the em box), so a mask sized from the font-wide metrics alone would crop
/// such glyphs flat.
fn text_mask_ink_extent(font: &Font, text: &str, size: f64) -> (f64, f64) {
    let mut ink_ascent = font.ascender_px(size);
    let mut ink_descent = font.descender_px(size);
    for ch in text.chars() {
        if let Some((y_min, y_max)) = font.glyph_visual_bounds(ch, size) {
            ink_ascent = ink_ascent.max(y_max);
            ink_descent = ink_descent.max(-y_min);
        }
    }
    (ink_ascent, ink_descent)
}

/// A text mask's height in rows and its baseline's row (Y-up, from the
/// bottom) for the vertical ink extent `(ink_ascent, ink_descent)`; with
/// `hint_y` the baseline row is whole. [`TEXT_MASK_OVERHANG_PX`] covers the
/// rows this adds past the extent.
fn text_mask_rows(ink_ascent: f64, ink_descent: f64, hint_y: bool) -> (u32, f64) {
    let height = (ink_ascent + ink_descent + MASK_PAD * 2.0).ceil().max(1.0) as u32;
    let baseline = MASK_PAD + ink_descent;
    (height, if hint_y { baseline.round() } else { baseline })
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct LcdMaskKey {
    text: String,
    /// [`Font::id`]: unique per font and never reused, unlike the `Arc`'s
    /// address, which a font allocated after this one was freed can take.
    font_id: u64,
    size_bits: u64,
    /// Typography-style fingerprint — every parameter that `shape_text`
    /// now applies must be part of the cache key, or a slider drag would
    /// keep serving stale masks rendered in the previous style.  Bits
    /// are read off the f64s so we inherit `Eq` / `Hash`.
    width_bits: u64,
    italic_bits: u64,
    interval_bits: u64,
    hint_y: bool,
    faux_weight_bits: u64,
    /// The font handle's own faux style (`Font::variant_with_faux_style`),
    /// so a recycled `Arc` address can never serve another style's mask.
    font_faux: (bool, bool),
    primary_weight_bits: u64,
    gamma_bits: u64,
    /// `true` for the grayscale (whole-pixel coverage) variant, `false`
    /// for LCD subpixel. Same raster, different finalize — so the two
    /// must not collide in the shared cache.
    gray: bool,
    /// Sub-pixel x phase of the baseline in sixteenths of a pixel (always
    /// 0 for LCD masks, whose composite places them on whole pixels).
    phase_x_16: u8,
    /// The script and direction the text is shaped under.
    hints: TextShapeHints,
}

struct LcdMaskEntry {
    pixels: Arc<Vec<u8>>,
    width: u32,
    height: u32,
    baseline_x_in_mask: f64,
    baseline_y_in_mask: f64,
}

thread_local! {
    static MASK_CACHE: RefCell<HashMap<LcdMaskKey, LcdMaskEntry>>
        = RefCell::new(HashMap::new());
    static MASK_LRU: RefCell<VecDeque<LcdMaskKey>>
        = const { RefCell::new(VecDeque::new()) };
}

const MASK_CACHE_MAX: usize = 1024;

/// Rasterise `text` in `font` at `size` into a 3-channel LCD coverage mask,
/// caching the result so subsequent calls with the same `(text, font, size)`
/// return the shared `Arc` without re-running AGG.
pub fn rasterize_text_lcd_cached(font: &Arc<Font>, text: &str, size: f64) -> CachedLcdText {
    rasterize_text_lcd_cached_with(font, text, size, &TextShapeHints::default())
}

/// [`rasterize_text_lcd_cached`] with the text shaped under the script and
/// direction of `hints`, for [`DrawCtx::fill_text_with`](crate::DrawCtx::fill_text_with).
pub fn rasterize_text_lcd_cached_with(
    font: &Arc<Font>,
    text: &str,
    size: f64,
    hints: &TextShapeHints,
) -> CachedLcdText {
    rasterize_text_mask_cached(font, text, size, false, 0, hints)
}

/// Grayscale (whole-pixel coverage) sibling of [`rasterize_text_lcd_cached`].
///
/// Runs the identical AGG rasterization and caching, but box-averages the
/// 3× horizontal gray buffer down to one coverage value per pixel and
/// replicates it into all three channels (`R = G = B = coverage`). The
/// result blits through the very same per-channel composite the LCD mask
/// uses, so the GPU path is shared — but with equal channels there is no
/// subpixel colour fringing. This is the anti-aliased text path for
/// hi-DPI / touch displays where LCD subpixel order is unknown or the
/// per-logical-pixel fringe would be visible (e.g. scaled desktops).
pub fn rasterize_text_gray_cached(font: &Arc<Font>, text: &str, size: f64) -> CachedLcdText {
    rasterize_text_mask_cached(font, text, size, true, 0, &TextShapeHints::default())
}

/// [`rasterize_text_gray_cached`] with the baseline `phase_x` (`0.0..1.0`)
/// of a pixel to the right of the mask's whole-pixel origin, so a mask
/// composited on whole pixels still puts the text where an outline fill at
/// fractional x would (agg-sharp's `TextCoverageMaskCache`, which keys its
/// masks on the sub-pixel phase). The phase is quantized to sixteenths of
/// a pixel to bound the variants a string can cache; the returned
/// `baseline_x_in_mask` includes the quantized phase.
pub fn rasterize_text_gray_cached_at_phase(
    font: &Arc<Font>,
    text: &str,
    size: f64,
    phase_x: f64,
) -> CachedLcdText {
    rasterize_text_gray_cached_at_phase_with(font, text, size, phase_x, &TextShapeHints::default())
}

/// [`rasterize_text_gray_cached_at_phase`] with the text shaped under the
/// script and direction of `hints`.
pub fn rasterize_text_gray_cached_at_phase_with(
    font: &Arc<Font>,
    text: &str,
    size: f64,
    phase_x: f64,
    hints: &TextShapeHints,
) -> CachedLcdText {
    // `as` saturates, and the `min` keeps a phase just under 1 from
    // rounding up to a whole pixel.
    let phase_16 = ((phase_x * 16.0).round().max(0.0) as u8).min(15);
    rasterize_text_mask_cached(font, text, size, true, phase_16, hints)
}

fn rasterize_text_mask_cached(
    font: &Arc<Font>,
    text: &str,
    size: f64,
    gray: bool,
    phase_x_16: u8,
    hints: &TextShapeHints,
) -> CachedLcdText {
    // Snapshot the current typography style once so the same values
    // used for the cache key are also used to size the mask below.
    let width_now = crate::font_settings::current_width();
    let italic_now = crate::font_settings::current_faux_italic();
    let interval_now = crate::font_settings::current_interval();
    let hint_y_now = crate::font_settings::hinting_enabled();
    let fweight_now = crate::font_settings::current_faux_weight();
    let pweight_now = crate::font_settings::current_primary_weight();
    let gamma_now = crate::font_settings::current_gamma();

    let key = LcdMaskKey {
        text: text.to_string(),
        font_id: font.id(),
        size_bits: size.to_bits(),
        width_bits: width_now.to_bits(),
        italic_bits: italic_now.to_bits(),
        interval_bits: interval_now.to_bits(),
        hint_y: hint_y_now,
        faux_weight_bits: fweight_now.to_bits(),
        font_faux: (font.faux_italic(), font.faux_bold()),
        primary_weight_bits: pweight_now.to_bits(),
        gamma_bits: gamma_now.to_bits(),
        gray,
        phase_x_16,
        hints: *hints,
    };
    // Cache hit path — bump LRU, return shared Arc.
    let hit = MASK_CACHE.with(|m| {
        m.borrow().get(&key).map(|e| CachedLcdText {
            pixels: Arc::clone(&e.pixels),
            width: e.width,
            height: e.height,
            baseline_x_in_mask: e.baseline_x_in_mask,
            baseline_y_in_mask: e.baseline_y_in_mask,
        })
    });
    if let Some(got) = hit {
        MASK_LRU.with(|lru| {
            let mut lru = lru.borrow_mut();
            // Move key to back (most recently used).
            if let Some(pos) = lru.iter().position(|k| k == &key) {
                lru.remove(pos);
            }
            lru.push_back(key);
        });
        return got;
    }

    // Cache miss — run the rasteriser.
    crate::paint_work::record_text_mask_raster();
    let m = measure_text_metrics_with(font, text, size, hints);
    // Extra horizontal slack when Width != 1.0 (last glyph outline is
    // scaled beyond its advance) or Faux Italic != 0 (shear lifts the
    // top-right of each glyph past the advance column).  Without this
    // a slider drag past 1.0/0 would crop glyph stems at the mask
    // edges.
    let width_slack = (width_now - 1.0).abs() * size;
    // A faux-italic or faux-bold font handle (`Font::variant_with_faux_style`)
    // shears / grows its outlines past the advance column the same way.
    let italic_slack = (italic_now.abs() / 3.0 + font.faux_italic_shear()) * (m.ascent + m.descent);
    let bold_slack = font.faux_bold_weight() * size / 15.0;
    let extra_pad = (width_slack + italic_slack + bold_slack).ceil();
    let pad_x = MASK_PAD + extra_pad;
    let (ink_ascent, ink_descent) = text_mask_ink_extent(font, text, size);
    let bw = (m.width + pad_x * 2.0 + phase_x_16 as f64 / 16.0)
        .ceil()
        .max(1.0) as u32;
    let bx = pad_x + phase_x_16 as f64 / 16.0;
    // The mask's internal baseline Y snaps to a whole pixel **only when
    // the user has hinting enabled** — the same checkbox that drives
    // the per-glyph `gy` snap inside `shape_text`.  This keeps the
    // two renderers aligned at integer pixels when the user opted in
    // to hinting, and leaves both at their natural sub-pixel positions
    // when they opted out (the small residual LCD/RGBA Y mismatch when
    // hinting is OFF is intrinsic to LCD's composite-row-alignment
    // requirement, not something we can paper over without forcing a
    // permanent snap that the user explicitly rejected).
    let (bh, by) = text_mask_rows(ink_ascent, ink_descent, hint_y_now);
    let mut builder = LcdMaskBuilder::new(bw, bh);
    builder.with_paths(&TransAffine::new(), |add| {
        if !text.is_empty() {
            // The snap `shape_text` applies.
            let snap = |gy: f64| (gy + 0.5).floor();
            let (mut paths, _) = shape_text_snapped(font, text, size, bx, by, hints, snap);
            for path in paths.iter_mut() {
                add(path);
            }
        }
    });
    // The finalize `rasterize_gray_mask` and `rasterize_lcd_mask` apply.
    let mask = if gray {
        builder.finalize_gray()
    } else {
        builder.finalize()
    };
    let pixels = Arc::new(mask.data);
    let entry = LcdMaskEntry {
        pixels: Arc::clone(&pixels),
        width: bw,
        height: bh,
        baseline_x_in_mask: bx,
        baseline_y_in_mask: by,
    };

    MASK_CACHE.with(|m| m.borrow_mut().insert(key.clone(), entry));
    MASK_LRU.with(|lru| {
        let mut lru = lru.borrow_mut();
        lru.push_back(key.clone());
        // LRU evict to cap — drop the oldest Arc strong refs so GL
        // texture caches holding a Weak will see them expire and
        // release their textures.
        while lru.len() > MASK_CACHE_MAX {
            if let Some(old) = lru.pop_front() {
                MASK_CACHE.with(|m| m.borrow_mut().remove(&old));
            }
        }
    });

    CachedLcdText {
        pixels,
        width: bw,
        height: bh,
        baseline_x_in_mask: bx,
        baseline_y_in_mask: by,
    }
}

/// 3-byte-per-pixel LCD coverage mask.  Callers composite via
/// [`composite_lcd_mask`].  The distinction from a normal RGBA image is
/// crucial: the three channels are **independent coverage values**, not
/// an RGB colour — they drive a per-channel blend where each subpixel
/// mixes the source colour with the destination colour by its own amount.
pub struct LcdMask {
    pub data: Vec<u8>, // len = width * height * 3, stride = width * 3
    pub width: u32,
    pub height: u32,
}

/// Rasterize `text` at baseline `(x, y)` into a 3-channel coverage mask
/// of size `mask_w × mask_h`.  `transform` is applied before the 3× X
/// scale that puts the path into the high-resolution grayscale buffer.
///
/// The returned mask has **no colour**; at composite time `composite_lcd_mask`
/// mixes the caller's desired text colour into the destination through the
/// per-channel coverage.
// Public API: the signature is shared with downstream callers.
#[allow(clippy::too_many_arguments)]
pub fn rasterize_lcd_mask(
    font: &Font,
    text: &str,
    size: f64,
    x: f64,
    y: f64,
    mask_w: u32,
    mask_h: u32,
    transform: &TransAffine,
) -> LcdMask {
    rasterize_lcd_mask_multi(font, &[(text, x, y)], size, mask_w, mask_h, transform)
}

/// Multi-span variant: raster several `(text, x, y)` tuples into a
/// single mask.  Used by wrapped-text `Label` so every line shares one
/// 3×-wide gray buffer and one filter pass.  The gray buffer is written
/// cumulatively by AGG (glyphs in different pixels don't interact, so
/// non-overlapping lines just occupy disjoint rows).
///
/// Now a thin wrapper over [`LcdMaskBuilder`] — kept as a free function
/// because the cached text path keys on `(text, font, size)` and never
/// needs to interleave non-text paths.  Generic callers should reach
/// for the builder directly.
pub fn rasterize_lcd_mask_multi(
    font: &Font,
    spans: &[(&str, f64, f64)],
    size: f64,
    mask_w: u32,
    mask_h: u32,
    transform: &TransAffine,
) -> LcdMask {
    let mut builder = LcdMaskBuilder::new(mask_w, mask_h);
    builder.with_paths(transform, |add| {
        for (text, x, y) in spans {
            if text.is_empty() {
                continue;
            }
            let (mut paths, _) = shape_text(font, text, size, *x, *y);
            for path in paths.iter_mut() {
                add(path);
            }
        }
    });
    builder.finalize()
}

/// Grayscale sibling of [`rasterize_lcd_mask`]: same 3× AGG rasterization,
/// but the gray buffer is box-collapsed 3→1 per pixel and the coverage is
/// replicated into all three channels. The returned mask has the identical
/// 3-byte layout, so it composites through the same path as an LCD mask
/// with no subpixel fringing.
#[allow(clippy::too_many_arguments)]
pub fn rasterize_gray_mask(
    font: &Font,
    text: &str,
    size: f64,
    x: f64,
    y: f64,
    mask_w: u32,
    mask_h: u32,
    transform: &TransAffine,
) -> LcdMask {
    let mut builder = LcdMaskBuilder::new(mask_w, mask_h);
    builder.with_paths(transform, |add| {
        if !text.is_empty() {
            let (mut paths, _) = shape_text(font, text, size, x, y);
            for path in paths.iter_mut() {
                add(path);
            }
        }
    });
    builder.finalize_gray()
}

/// Convert a screen-space float clip rect `(x, y, w, h)` to the
/// integer pixel clip box `(x1, y1, x2, y2)` (half-open) used by
/// [`LcdBuffer::composite_mask`].  Floor on the left/bottom and ceil on
/// the right/top so any pixel touched by the clip rect (even partially)
/// is included — matches the AGG raster-clip convention.
pub fn rect_to_pixel_clip(rect: (f64, f64, f64, f64)) -> (i32, i32, i32, i32) {
    let (x, y, w, h) = rect;
    (
        x.floor() as i32,
        y.floor() as i32,
        (x + w).ceil() as i32,
        (y + h).ceil() as i32,
    )
}

/// Device-space (mask-pixel) bounding box of `path` under `transform`,
/// as `(min_x, min_y, max_x, max_y)`; `None` when the path has no
/// coordinate-bearing vertices.
///
/// Only real vertices (`is_vertex`) contribute — `end_poly` / `stop`
/// markers carry stale coords.  Curves are **not** flattened here: a
/// Bézier/arc lies inside the convex hull of its control points, so the
/// control-point bbox is a conservative superset of the flattened curve
/// the rasteriser will actually draw.  That keeps this O(vertices) and
/// still guarantees we never clip painted pixels.
fn transformed_path_bbox(
    path: &PathStorage,
    transform: &TransAffine,
) -> Option<(f64, f64, f64, f64)> {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut any = false;
    for i in 0..path.total_vertices() {
        let mut x = 0.0;
        let mut y = 0.0;
        let cmd = path.vertex_idx(i, &mut x, &mut y);
        if !is_vertex(cmd) {
            continue;
        }
        transform.transform(&mut x, &mut y);
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
        any = true;
    }
    if any {
        Some((min_x, min_y, max_x, max_y))
    } else {
        None
    }
}

/// Build an LCD coverage mask sized to the transformed path's bounding box
/// instead of the whole `buffer_w × buffer_h` target, returning the mask
/// plus its bottom-left origin `(bbox_x, bbox_y)` in buffer pixel coords.
///
/// This is the core of the `fill_path` optimization: a single small fill
/// (e.g. a strip-background rect) used to allocate + rasterize + 5-tap
/// filter a full-buffer-sized mask, making per-fill cost O(buffer).  Here
/// the mask covers only the bbox, so cost is O(bbox).  The result is
/// composited at `(bbox_x, bbox_y)` — pass those to
/// [`LcdBuffer::composite_mask`] / [`LcdBuffer::composite_mask_with_color`].
///
/// Returns `None` when the padded, clipped bbox is empty (fully off-buffer
/// or fully clipped away) — the caller then paints nothing, matching the
/// old code which composited an all-zero mask.
///
/// **Equivalence to the full-buffer path (why this is pixel-identical):**
/// the bbox is padded by 2px on every side.  The 5-tap filter reaches ±2
/// subpixels horizontally and AGG AA can touch one pixel past a fractional
/// edge, so 2px of zero padding around the path means the filter reads the
/// same neighbourhood it would in a full buffer.  `bbox_x`/`bbox_y` are
/// whole pixels, so shifting the path into mask-local space moves it by a
/// multiple of 3 subpixels — the filter kernel is translation-invariant at
/// that granularity, giving byte-identical coverage.  At buffer/clip edges
/// both the bounded and full-buffer masks read zero beyond the boundary.
pub fn build_bounded_mask(
    buffer_w: u32,
    buffer_h: u32,
    path: &mut PathStorage,
    transform: &TransAffine,
    clip: Option<(f64, f64, f64, f64)>,
    fill_rule: FillRule,
) -> Option<(LcdMask, i32, i32)> {
    build_bounded_mask_impl(buffer_w, buffer_h, path, transform, clip, fill_rule, false)
}

/// [`build_bounded_mask`] with a grayscale mask: each pixel's three subpixels
/// are box-averaged and replicated across R/G/B, so the mask composites with
/// no chroma fringing.  Used for text an LCD mask cannot draw (rotated or
/// sheared), which is rendered as plain antialiased outlines.
pub fn build_bounded_gray_mask(
    buffer_w: u32,
    buffer_h: u32,
    path: &mut PathStorage,
    transform: &TransAffine,
    clip: Option<(f64, f64, f64, f64)>,
    fill_rule: FillRule,
) -> Option<(LcdMask, i32, i32)> {
    build_bounded_mask_impl(buffer_w, buffer_h, path, transform, clip, fill_rule, true)
}

fn build_bounded_mask_impl(
    buffer_w: u32,
    buffer_h: u32,
    path: &mut PathStorage,
    transform: &TransAffine,
    clip: Option<(f64, f64, f64, f64)>,
    fill_rule: FillRule,
    gray: bool,
) -> Option<(LcdMask, i32, i32)> {
    if buffer_w == 0 || buffer_h == 0 {
        return None;
    }
    let (min_x, min_y, max_x, max_y) = transformed_path_bbox(path, transform)?;

    // Pad for 5-tap horizontal reach (±2 subpixels) + AA edge fraction.
    const PAD: f64 = 2.0;
    let mut x1 = (min_x - PAD).floor() as i32;
    let mut y1 = (min_y - PAD).floor() as i32;
    let mut x2 = (max_x + PAD).ceil() as i32;
    let mut y2 = (max_y + PAD).ceil() as i32;

    // Intersect with the clip rect (buffer pixel coords) if present.  The
    // composite-time clip still runs, but shrinking the mask here is what
    // makes a clipped fill cheap.
    if let Some(c) = clip {
        let (cx1, cy1, cx2, cy2) = rect_to_pixel_clip(c);
        x1 = x1.max(cx1);
        y1 = y1.max(cy1);
        x2 = x2.min(cx2);
        y2 = y2.min(cy2);
    }
    // Intersect with the buffer rect.
    x1 = x1.max(0);
    y1 = y1.max(0);
    x2 = x2.min(buffer_w as i32);
    y2 = y2.min(buffer_h as i32);
    if x1 >= x2 || y1 >= y2 {
        return None;
    }

    let bbox_x = x1;
    let bbox_y = y1;
    let bbox_w = (x2 - x1) as u32;
    let bbox_h = (y2 - y1) as u32;

    // Compose the caller's transform with a translation into mask-local
    // space: apply `transform` first, then shift by (-bbox_x, -bbox_y).
    // `multiply` in this codebase is post-multiply (self * m = "self then
    // m"), so `transform.multiply(translation)` translates after the CTM.
    let mut local = *transform;
    local.multiply(&TransAffine::new_translation(
        -bbox_x as f64,
        -bbox_y as f64,
    ));
    // The builder's clip is in mask-local pixel coords — shift it the same.
    let local_clip = clip.map(|(cx, cy, cw, ch)| (cx - bbox_x as f64, cy - bbox_y as f64, cw, ch));

    let mut builder = LcdMaskBuilder::new(bbox_w, bbox_h)
        .with_clip(local_clip)
        .with_fill_rule(fill_rule);
    builder.with_paths(&local, |add| {
        add(path);
    });
    let mask = if gray {
        builder.finalize_gray()
    } else {
        builder.finalize()
    };
    Some((mask, bbox_x, bbox_y))
}

/// Composite an [`LcdMask`] onto `dst_rgba` using per-channel Porter-Duff
/// "over": each subpixel mixes `src_color` into the live destination by
/// its own coverage.  The destination colour is whatever pixels are
/// currently at the target rect — so this works over any background.
///
/// Both the mask and `dst_rgba` are **Y-up** (row 0 = bottom), matching
/// `agg-gui`'s `Framebuffer` convention.  `(dst_x, dst_y)` is the mask's
/// bottom-left in the destination's Y-up pixel grid; mask row `my` is
/// written to destination row `dst_y + my`.
pub fn composite_lcd_mask(
    dst_rgba: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    mask: &LcdMask,
    src: Color,
    dst_x: i32,
    dst_y: i32,
) {
    if mask.width == 0 || mask.height == 0 {
        return;
    }
    let sa = src.a.clamp(0.0, 1.0);
    let sr = src.r.clamp(0.0, 1.0);
    let sg = src.g.clamp(0.0, 1.0);
    let sb = src.b.clamp(0.0, 1.0);
    let dst_w_i = dst_w as i32;
    let dst_h_i = dst_h as i32;
    let mw = mask.width as i32;
    let mh = mask.height as i32;

    for my in 0..mh {
        // Both buffers Y-up: mask row my → dst row dst_y + my.
        let dy = dst_y + my;
        if dy < 0 || dy >= dst_h_i {
            continue;
        }
        for mx in 0..mw {
            let dx = dst_x + mx;
            if dx < 0 || dx >= dst_w_i {
                continue;
            }
            let mi = ((my * mw + mx) * 3) as usize;
            // Effective per-channel src-over weight is `mask_cov × src.a`.
            // Callers using a Color with alpha < 1 (e.g. placeholder text
            // painted in a half-opacity "dim" colour) depend on this to
            // get a partially-faded blit; without the alpha modulation
            // the blit is full-opacity regardless of src.a.
            let cr = (mask.data[mi] as f32 / 255.0) * sa;
            let cg = (mask.data[mi + 1] as f32 / 255.0) * sa;
            let cb = (mask.data[mi + 2] as f32 / 255.0) * sa;
            if cr == 0.0 && cg == 0.0 && cb == 0.0 {
                continue;
            }

            let di = ((dy * dst_w_i + dx) * 4) as usize;
            let dr = dst_rgba[di] as f32 / 255.0;
            let dg = dst_rgba[di + 1] as f32 / 255.0;
            let db = dst_rgba[di + 2] as f32 / 255.0;

            // Per-channel source-over in sRGB space.  Gamma-aware
            // linearization is the correct next step (see the design
            // doc); sRGB-direct is adequate for first-cut validation
            // and matches what FreeType does in its non-linear mode.
            let rr = sr * cr + dr * (1.0 - cr);
            let rg = sg * cg + dg * (1.0 - cg);
            let rbb = sb * cb + db * (1.0 - cb);

            dst_rgba[di] = (rr * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            dst_rgba[di + 1] = (rg * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            dst_rgba[di + 2] = (rbb * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            // Alpha unchanged — mask composites onto the existing dst
            // without introducing transparency.
        }
    }
}
