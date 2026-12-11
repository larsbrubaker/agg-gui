//! The backbuffer-cache signature of a [`TextArea`]: every input that changes
//! the cached bitmap (`widget_impl.rs` compares it at each `layout` and drops
//! the cache on a difference, and the strip planner in `band.rs` compares it
//! to decide whether a raster may repaint only the changed rows). Split out
//! of `text_area.rs` (800-line cap).

use super::*;

/// Snapshot of every input that affects the cached backbuffer bitmap
/// (background + selection band + wrapped text). `layout` compares the current
/// sig against the last one and drops the LCD/RGBA cache on any difference, so
/// typing / selecting re-rasterise but an idle (blinking-only) frame just
/// re-blits the cached pixels.
///
/// Deliberately excludes the caret (its blink phase, and its position while
/// collapsed), the floating scrollbar, and the border — all paint in
/// `paint_overlay` after the cache blit, so they never force a re-raster
/// (nothing else in the bitmap follows a collapsed caret). While the band is
/// active it also excludes the *raw*
/// scroll offset: the widget rasters an over-scan band anchored in content
/// space, so plain scrolling within the band only moves the blit offset. Only
/// the band *anchor* and its margins are tracked then, so re-anchoring (offset
/// left the band) still re-rasters exactly once. Without a band (the content
/// fits, framed or not) the raster is taken at the live offset, which the sig
/// then tracks. Typography- and theme-driven invalidation (font
/// swap, LCD/hinting toggle, dark/light flip) is handled by the framework via
/// the epoch checks in `paint_subtree_backbuffered`, so this sig only tracks the
/// widget's own state.
#[derive(Clone, PartialEq)]
pub(super) struct TextAreaSig {
    pub(super) epoch: u64,
    /// The selected byte range `(lo, hi)`; `None` while the caret is collapsed.
    pub(super) selection: Option<(usize, usize)>,
    pub(super) focused: bool,
    pub(super) hovered: bool,
    /// The band anchor (content-space offset the backbuffer is rastered at) and
    /// its over-scan extents — NOT the live scroll offset. Scrolling within the
    /// band leaves these unchanged, so the cache stays valid and only the blit
    /// offset moves; re-anchoring (offset left the band) changes the anchor and
    /// forces one re-raster. `band_active` distinguishes the bounds-sized path.
    pub(super) band_active: bool,
    pub(super) band_anchor_bits: u64,
    pub(super) band_over_top_bits: u64,
    pub(super) band_over_bottom_bits: u64,
    pub(super) w_bits: u64,
    pub(super) h_bits: u64,
    pub(super) h_align: TextHAlign,
    pub(super) v_align: TextVAlign,
    pub(super) font_size_bits: u64,
    /// Whether the background and border are painted (see `frame.rs`).
    pub(super) frame: bool,
    /// The live scroll offset while the band is inactive: the raster is then
    /// taken at that offset (nothing scrolls then, so it stays 0), and a
    /// change must re-raster. Always `0` bits while the band is active.
    pub(super) unbanded_offset_bits: u64,
    /// How far the text has scrolled sideways (`no_wrap.rs`); always `0`
    /// bits while the area wraps.
    pub(super) h_offset_bits: u64,
    /// Whether lines wrap (`no_wrap.rs`): switching re-flows every line.
    pub(super) word_wrap: bool,
    /// Whether the area is enabled: a disabled area draws its hint faded.
    pub(super) enabled: bool,
    /// The muted byte range (`muted.rs`): text that turns final keeps its
    /// bytes, so only the range says the colour changed.
    pub(super) muted: Option<(usize, usize)>,
    /// The stateful highlighter's revision (`stateful_highlight.rs`): a
    /// change recolours every line without changing the text.
    pub(super) highlight_revision: u64,
}

impl TextAreaSig {
    /// The signature with its size zeroed, for comparing a signature `layout`
    /// stored with one taken after a host set the bounds (see
    /// `TextArea::planned_strip`).
    pub(super) fn without_size(&self) -> Self {
        Self {
            w_bits: 0,
            h_bits: 0,
            ..self.clone()
        }
    }
}

/// The bits of `bounds`' size, as the signature holds them.
pub(super) fn size_bits(bounds: Rect) -> (u64, u64) {
    (bounds.width.to_bits(), bounds.height.to_bits())
}

impl TextArea {
    /// Build the backbuffer-cache invalidation signature from current state.
    pub(super) fn cache_sig(&self) -> TextAreaSig {
        let st = self.edit.borrow();
        TextAreaSig {
            epoch: st.epoch,
            selection: (st.cursor != st.anchor)
                .then(|| (st.cursor.min(st.anchor), st.cursor.max(st.anchor))),
            focused: self.focused,
            hovered: self.hovered,
            band_active: self.band.active,
            band_anchor_bits: self.band.anchor.to_bits(),
            band_over_top_bits: self.band.over_top.to_bits(),
            band_over_bottom_bits: self.band.over_bottom.to_bits(),
            w_bits: self.bounds.width.to_bits(),
            h_bits: self.bounds.height.to_bits(),
            h_align: self.resolved_h_align(),
            v_align: self.resolved_v_align(),
            font_size_bits: self.font_size.to_bits(),
            frame: self.frame,
            unbanded_offset_bits: if self.band.active {
                0
            } else {
                self.vbar.offset.to_bits()
            },
            h_offset_bits: self.h_offset.to_bits(),
            word_wrap: self.word_wrap,
            enabled: self.enabled_now(),
            muted: self.muted_range(),
            highlight_revision: self.highlight_revision(),
        }
    }
}
