//! Glyph vertex cache for the GL rendering path.
//!
//! # Problem
//!
//! `fill_text` called `shape_and_flatten_text_via_agg` every frame, running
//! rustybuzz shaping + AGG ConvCurve Bézier flattening + tess2 tessellation
//! for every visible text string.  On a frame with ~20 text strings this
//! dominated render time (~60 ms/frame).
//!
//! # Solution
//!
//! [`GlyphCache`] tessellates each (font, glyph_id, size) triple once and
//! stores the resulting triangle mesh in **glyph-local pixel coordinates**
//! (origin 0, 0; scaled by `size / units_per_em`).  On subsequent frames the
//! caller offsets those vertices by the glyph's screen position and uploads
//! directly to the GPU — no Bézier evaluation or tessellation.
//!
//! # Key design choices
//!
//! * **One entry per (font shape id, glyph_id, size_bits)** — different sizes
//!   produce different tessellations; identical sizes share a single entry.
//! * **Glyph-local coordinates** — the CTM is applied at draw time
//!   (`transform_pt(pen_x + vx, y + vy)`), which is correct for any affine
//!   transform including rotation.
//! * **`None` entries are cached too** — so glyphs without an outline (space,
//!   tab) never re-enter the shaper.
//! * The cache is **not cleared between frames** (`reset()` must NOT call
//!   `glyph_cache.clear()`), but it has a bound: text that zooms or turns
//!   without end asks for a new size on every frame. The mesh that would take
//!   it past [`MAX_VERTICES`] empties it first, and the glyphs still in use
//!   come back as they are drawn. That is safe in the middle of a frame: a
//!   mesh is lent only until the next lookup, so callers copy its vertices.
//! * **Smoothed meshes are made in device pixels** ([`GlyphStretch`]): their
//!   edges are soft over one unit, so a stretch goes into the mesh and only
//!   the turn, which keeps lengths, is left for the caller.

use std::collections::HashMap;

use agg_rust::basics::PATH_FLAGS_NONE;
use agg_rust::path_storage::PathStorage;

use crate::draw_ctx::FillRule;
use crate::gl_renderer::{tessellate_fill, tessellate_path_aa_texture, AaTexVertex};
use crate::text::{flatten_glyph_at_origin, Font};

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

/// Pre-tessellated triangle mesh for one glyph at a specific pixel size.
///
/// All coordinates are in **glyph-local pixels** (origin 0, 0).
/// To place on screen: for each `[vx, vy]` in `verts` compute
/// `transform_pt(pen_x + vx as f64, baseline_y + vy as f64)`.
pub struct CachedGlyph {
    /// Flattened vertex list — each element is one screen-space `[x, y]`.
    pub verts: Vec<[f32; 2]>,
    /// Triangle index list — every three consecutive values index a triangle
    /// into `verts`.
    pub indices: Vec<u32>,
}

/// One glyph's mesh with smoothed edges at a specific pixel size, in
/// glyph-local pixels (see [`GlyphCache::get_or_insert_smoothed`]).
pub struct SmoothGlyph {
    pub verts: Vec<AaTexVertex>,
    /// Every three consecutive values index a triangle into `verts`.
    pub indices: Vec<u32>,
}

/// How a glyph's em square lies in device pixels before it is turned: the
/// glyph point `(x, y)`, in ems, goes to `(xx * x + xy * y, yy * y)`. Any
/// transform is such a stretch followed by a turn (or a mirroring turn),
/// which keeps lengths, so a one-pixel edge stays one pixel wide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphStretch {
    pub xx: f64,
    pub xy: f64,
    pub yy: f64,
}

impl GlyphStretch {
    /// Steps per pixel a stretch is rounded to. Rounding errors, which differ
    /// from angle to angle, then do not make a mesh of their own for each
    /// angle of turning text; a glyph moves by less than one can see.
    const STEPS: f64 = 256.0;

    fn in_steps(self) -> [i64; 3] {
        [self.xx, self.xy, self.yy].map(|v| (v * Self::STEPS).round() as i64)
    }
}

/// The vertices the cache holds at most, a glyph with no outline counting as
/// one. Smoothed letters have some hundreds each, so this is thousands of
/// letters, in about 20 MB.
pub const MAX_VERTICES: usize = 1 << 20;

/// Per-frame glyph vertex cache shared by one [`GlGfxCtx`] instance.
///
/// Create once alongside `GlGfxCtx::new` and keep alive for the lifetime of
/// the rendering context.  Do **not** clear between frames.
pub struct GlyphCache {
    /// `None` entries represent glyphs with no visible outline (spaces, tabs).
    entries: HashMap<GlyphKey, Option<CachedGlyph>>,
    /// The same with smoothed edges.
    smoothed: HashMap<SmoothKey, Option<SmoothGlyph>>,
    /// Vertices held, by the count of [`MAX_VERTICES`].
    held: usize,
    /// [`MAX_VERTICES`]; tests set less.
    max_vertices: usize,
}

impl GlyphCache {
    /// Create an empty cache.
    pub fn new() -> Self {
        GlyphCache {
            entries: HashMap::new(),
            smoothed: HashMap::new(),
            held: 0,
            max_vertices: MAX_VERTICES,
        }
    }

    /// Return the cached tessellation for `(font, glyph_id, size)`, tessellating
    /// on first access.
    ///
    /// Returns `None` for glyphs with no visible outline (space, tab, etc.).
    pub fn get_or_insert(&mut self, font: &Font, glyph_id: u16, size: f64) -> Option<&CachedGlyph> {
        let key = GlyphKey {
            font_shape_id: font.shape_id(),
            glyph_id,
            size_bits: size.to_bits(),
        };
        if !self.entries.contains_key(&key) {
            let mesh = tessellate_glyph(font, glyph_id, size);
            self.make_room(mesh.as_ref().map_or(0, |m| m.verts.len()));
            self.entries.insert(key.clone(), mesh);
        }
        self.entries.get(&key)?.as_ref()
    }

    /// The mesh for a glyph under `stretch` with smoothed edges, as
    /// [`tessellate_path_aa_texture`] makes one for a shape. Its edges are
    /// smooth over one unit, one device pixel: place the vertices with a
    /// transform that does not scale. They may be turned. Tessellated on first
    /// access; `None` for glyphs with no visible outline.
    pub fn get_or_insert_smoothed(
        &mut self,
        font: &Font,
        glyph_id: u16,
        stretch: GlyphStretch,
    ) -> Option<&SmoothGlyph> {
        let key = SmoothKey {
            font_shape_id: font.shape_id(),
            glyph_id,
            stretch: stretch.in_steps(),
        };
        if !self.smoothed.contains_key(&key) {
            let mesh = tessellate_smoothed(font, glyph_id, stretch);
            self.make_room(mesh.as_ref().map_or(0, |m| m.verts.len()));
            self.smoothed.insert(key.clone(), mesh);
        }
        self.smoothed.get(&key)?.as_ref()
    }

    /// Count a mesh of `vertices` as held, dropping every other one first if
    /// they do not all fit.
    fn make_room(&mut self, vertices: usize) {
        let vertices = vertices.max(1);
        if self.held + vertices > self.max_vertices {
            self.clear();
        }
        self.held += vertices;
    }

    /// Number of entries (including None entries for non-outline glyphs).
    pub fn len(&self) -> usize {
        self.entries.len() + self.smoothed.len()
    }

    /// True when no glyphs have been cached yet.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.smoothed.is_empty()
    }

    /// Discard all cached tessellations.  Only needed when the GL context is
    /// recreated (e.g., window resize on some platforms that destroy the
    /// surface).
    pub fn clear(&mut self) {
        self.entries.clear();
        self.smoothed.clear();
        self.held = 0;
    }
}

impl Default for GlyphCache {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Private helpers
// ---------------------------------------------------------------------------

#[derive(Hash, Eq, PartialEq, Clone)]
struct GlyphKey {
    /// [`Font::shape_id`]: covers the face data the outline comes from, and
    /// unlike the data's address is never reused by a later font.
    font_shape_id: u64,
    glyph_id: u16,
    /// Exact bit pattern of the `f64` size — guarantees identical sizes share
    /// a single entry even under floating-point representation.
    size_bits: u64,
}

/// As [`GlyphKey`], with the [`GlyphStretch`] in rounded steps for the size.
#[derive(Hash, Eq, PartialEq, Clone)]
struct SmoothKey {
    font_shape_id: u64,
    glyph_id: u16,
    stretch: [i64; 3],
}

/// Tessellate one glyph's outline at origin (0, 0) and return the mesh,
/// or `None` if the glyph has no outline.
fn tessellate_glyph(font: &Font, glyph_id: u16, size: f64) -> Option<CachedGlyph> {
    let contours = flatten_glyph_at_origin(font, glyph_id, size)?;

    let has_ccw = contours.iter().any(|c| contour_is_ccw(c));

    let (verts_flat, indices) = if has_ccw {
        // Mixed winding (e.g. 'O', 'D', 'B'): tessellate all contours together
        // so EvenOdd punches counter holes correctly.
        tessellate_fill(&contours)?
    } else {
        // All-CW strokes (e.g. 'T', 'E', 'N'): tessellate each contour
        // independently to avoid spurious EvenOdd holes at stroke overlaps.
        let mut all_vf: Vec<f32> = Vec::new();
        let mut all_idx: Vec<u32> = Vec::new();
        for contour in &contours {
            if let Some((vf, idx)) = tessellate_fill(std::slice::from_ref(contour)) {
                let base = (all_vf.len() / 2) as u32;
                all_vf.extend_from_slice(&vf);
                all_idx.extend(idx.iter().map(|&i| i + base));
            }
        }
        if all_vf.is_empty() {
            return None;
        }
        (all_vf, all_idx)
    };

    let verts: Vec<[f32; 2]> = verts_flat.chunks_exact(2).map(|c| [c[0], c[1]]).collect();

    Some(CachedGlyph { verts, indices })
}

/// One glyph's outline at origin (0, 0), under `stretch`, as a font means it:
/// filled non-zero, so strokes that overlap are one shape, with no edges
/// inside it.
fn tessellate_smoothed(font: &Font, glyph_id: u16, stretch: GlyphStretch) -> Option<SmoothGlyph> {
    let GlyphStretch { xx, xy, yy } = stretch;
    // Curves are flattened at the larger scale, fine enough for both.
    let size = xx.abs().max(yy.abs());
    let mut path = PathStorage::new();
    for contour in flatten_glyph_at_origin(font, glyph_id, size)? {
        let mut points = contour.iter().map(|p| {
            let (x, y) = (f64::from(p[0]) / size, f64::from(p[1]) / size);
            (xx * x + xy * y, yy * y)
        });
        let Some((x, y)) = points.next() else {
            continue;
        };
        path.move_to(x, y);
        for (x, y) in points {
            path.line_to(x, y);
        }
        path.close_polygon(PATH_FLAGS_NONE);
    }
    let (verts, indices) = tessellate_path_aa_texture(&mut path, FillRule::NonZero)?;
    Some(SmoothGlyph { verts, indices })
}

/// Returns `true` if the contour winds counter-clockwise in Y-up space
/// (signed area > 0).  Inner counter contours (holes in O, D, B, R …)
/// wind opposite to the outer boundary.
fn contour_is_ccw(pts: &[[f32; 2]]) -> bool {
    let n = pts.len();
    if n < 3 {
        return false;
    }
    let mut area = 0.0f32;
    for i in 0..n {
        let j = (i + 1) % n;
        area += pts[i][0] * pts[j][1] - pts[j][0] * pts[i][1];
    }
    area > 0.0
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::Font;
    use std::sync::Arc;

    const FONT_BYTES: &[u8] = include_bytes!("../../../demo/assets/CascadiaCode.ttf");

    fn test_font() -> Arc<Font> {
        Arc::new(Font::from_slice(FONT_BYTES).expect("font ok"))
    }

    /// First access populates the cache; second access reuses the same entry.
    #[test]
    fn test_cache_hit_on_second_access() {
        use crate::text::shape_glyphs;
        let font = test_font();
        let mut cache = GlyphCache::new();

        let glyphs = shape_glyphs(&font, "H", 14.0);
        let gid = glyphs[0].glyph_id;

        assert!(cache.is_empty(), "cache starts empty");

        let first = cache.get_or_insert(&font, gid, 14.0);
        assert!(first.is_some(), "'H' should have an outline");
        assert_eq!(cache.len(), 1, "one entry after first access");

        let second = cache.get_or_insert(&font, gid, 14.0);
        assert!(second.is_some());
        assert_eq!(cache.len(), 1, "cache still has one entry — no duplicate");
    }

    /// Space has no outline; the cache stores a None entry and returns None.
    #[test]
    fn test_cache_none_for_space() {
        use crate::text::shape_glyphs;
        let font = test_font();
        let mut cache = GlyphCache::new();

        let glyphs = shape_glyphs(&font, " ", 14.0);
        let gid = glyphs[0].glyph_id;

        let result = cache.get_or_insert(&font, gid, 14.0);
        assert!(result.is_none(), "space glyph has no outline");
        assert_eq!(
            cache.len(),
            1,
            "None is cached to avoid re-entering the shaper"
        );
    }

    /// The smoothed mesh of 'O' at `size` pixels an em, copied as a caller does.
    fn smoothed_o(cache: &mut GlyphCache, font: &Font, size: f64) -> Vec<AaTexVertex> {
        let gid = crate::text::shape_glyphs(font, "O", 14.0)[0].glyph_id;
        let stretch = GlyphStretch {
            xx: size,
            xy: 0.0,
            yy: size,
        };
        let mesh = cache.get_or_insert_smoothed(font, gid, stretch);
        mesh.expect("O has an outline").verts.clone()
    }

    /// Text that zooms without end asks for a new size every frame: the cache
    /// stays within its bound, hands out the same mesh after it has dropped
    /// it, and holds even glyphs with no outline to the bound.
    #[test]
    fn endless_zooming_keeps_the_cache_within_its_bound() {
        let font = test_font();
        let mut cache = GlyphCache::new();
        let first = smoothed_o(&mut cache, &font, 14.0);
        cache.max_vertices = 20 * first.len();
        let gid = crate::text::shape_glyphs(&font, "O", 14.0)[0].glyph_id;
        let space = crate::text::shape_glyphs(&font, " ", 14.0)[0].glyph_id;
        let mut dropped = false;
        for frame in 0..500 {
            let before = cache.len();
            let size = 14.0 + f64::from(frame) * 0.1;
            smoothed_o(&mut cache, &font, size);
            cache.get_or_insert(&font, gid, size);
            cache.get_or_insert(&font, space, size);
            dropped |= cache.len() < before;

            let plain = cache.entries.values().flatten().map(|m| m.verts.len());
            let smooth = cache.smoothed.values().flatten().map(|m| m.verts.len());
            let held = plain.sum::<usize>() + smooth.sum::<usize>();
            assert!(held <= cache.max_vertices, "{held} vertices");
            assert!(cache.len() <= cache.max_vertices);
        }
        assert!(dropped, "the bound was met");
        assert_eq!(smoothed_o(&mut cache, &font, 14.0), first);

        // A mesh larger than the whole bound is still handed out.
        cache.max_vertices = 1;
        let alone = smoothed_o(&mut GlyphCache::new(), &font, 99.0);
        assert_eq!(smoothed_o(&mut cache, &font, 99.0), alone);
        assert_eq!(cache.len(), 1);
    }

    /// The size of turned text comes out of a square root and differs in its
    /// last bits from angle to angle: those share one mesh.
    #[test]
    fn turning_text_reuses_its_smoothed_mesh() {
        let font = test_font();
        let mut cache = GlyphCache::new();
        for degrees in 0..360 {
            let (sin, cos) = f64::from(degrees).to_radians().sin_cos();
            smoothed_o(&mut cache, &font, 14.0 * (sin * sin + cos * cos).sqrt());
        }
        assert_eq!(cache.len(), 1);
    }

    /// Different sizes must produce separate cache entries.
    #[test]
    fn test_different_sizes_are_separate_entries() {
        use crate::text::shape_glyphs;
        let font = test_font();
        let mut cache = GlyphCache::new();

        let gid = shape_glyphs(&font, "H", 14.0)[0].glyph_id;

        cache.get_or_insert(&font, gid, 14.0);
        cache.get_or_insert(&font, gid, 16.0);
        assert_eq!(cache.len(), 2, "14px and 16px are separate entries");
    }

    /// Cached verts must be in glyph-local pixel range, not font units.
    #[test]
    fn test_cached_verts_are_in_pixel_range() {
        use crate::text::shape_glyphs;
        let font = test_font();
        let mut cache = GlyphCache::new();
        let size = 14.0_f64;

        let gid = shape_glyphs(&font, "H", size)[0].glyph_id;
        let cached = cache
            .get_or_insert(&font, gid, size)
            .expect("H has outline");

        for &[x, y] in &cached.verts {
            assert!(
                (-2.0..=20.0).contains(&x),
                "x={x} must be in glyph-local pixels, not font units"
            );
            assert!(
                (-4.0..=18.0).contains(&y),
                "y={y} must be in glyph-local pixels, not font units"
            );
        }
    }
}
