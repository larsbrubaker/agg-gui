//! What a `Label`'s cached bitmap was painted against, among the things
//! layout moves: the label's size and its wrapped lines.
//!
//! A parent may lay its label out several times a frame before it settles on
//! a size (MatterCAD's `ChromeTab` measures its pill at width 0, then at a huge
//! width, then at the room it gets), calling `set_bounds` after each pass. The
//! sizes and line breaks of those trial passes are never painted, so they must
//! not drop the bitmap; only a difference between what the bitmap shows and
//! what the frame is about to paint does. `Label::backbuffer_cache_mut` (in
//! `label.rs`), which the framework calls before it decides whether to raster
//! (`widget/paint/offscreen.rs`), invalidates the cache when the current size
//! or lines differ from the bitmap's. The size is compared exactly: a
//! sub-pixel change that keeps the bitmap's pixel size still moves centred or
//! right-aligned text, a clipped line's ellipsis and the ink overhang's clip.
//! Everything else the paint reads is a setter's (text, colour, alignment,
//! ellipsis, spacing, bold), `layout`'s on a font or size swap, or the theme
//! and typography epochs'.
//!
//! Not every paint fills the bitmap: an unbuffered label paints straight onto
//! its parent, and a parent may paint its label by hand. So `Label::paint`
//! notes what it drew with as the latest paint's state, and that becomes the
//! bitmap's only once the cache's `content_version`, which the framework
//! stamps on every raster, shows a raster happened since the label last
//! looked: the latest paint is then the one that filled it.

use super::Label;

/// The layout-driven inputs of one paint.
#[derive(Default)]
struct RasterState {
    width: f64,
    height: f64,
    /// The wrapped lines drawn; empty for a single-line label.
    wrapped_lines: Vec<String>,
}

/// The latest paint's state and the bitmap's.
#[derive(Default)]
pub(super) struct RasterRecord {
    /// What the latest paint drew with, whatever it drew into.
    painted: Option<RasterState>,
    /// What the cached bitmap shows (`None` before the first raster).
    bitmap: Option<RasterState>,
    /// The cache's `content_version` when `bitmap` was taken from `painted`.
    bitmap_version: u64,
}

impl Label {
    /// Note the size and wrapped lines this paint draws with. Reuses the
    /// stored lines' allocation and copies nothing when they are unchanged,
    /// so a label painted every frame (unbuffered, or painted by hand) pays
    /// only the comparison.
    pub(super) fn record_painted_state(&mut self) {
        let state = self
            .raster_record
            .painted
            .get_or_insert_with(RasterState::default);
        state.width = self.bounds.width;
        state.height = self.bounds.height;
        if state.wrapped_lines != self.wrapped_lines {
            state.wrapped_lines.clone_from(&self.wrapped_lines);
        }
    }

    /// Drop the cached bitmap when the size or the wrapped lines now differ
    /// from those it was painted with (or it was never painted), taking the
    /// latest paint's state as the bitmap's first if a raster happened since
    /// the last call.
    pub(super) fn invalidate_if_raster_state_moved(&mut self) {
        let record = &mut self.raster_record;
        if self.cache.content_version != record.bitmap_version {
            record.bitmap = record.painted.take();
            record.bitmap_version = self.cache.content_version;
        }
        let current = record.bitmap.as_ref().is_some_and(|state| {
            state.width == self.bounds.width
                && state.height == self.bounds.height
                && state.wrapped_lines == self.wrapped_lines
        });
        if !current {
            self.cache.invalidate();
        }
    }
}
