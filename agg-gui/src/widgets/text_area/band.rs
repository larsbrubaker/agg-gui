//! Over-scan band planning for [`TextArea`]'s scroll backbuffer.
//!
//! Scrolling a `TextArea` used to change its backbuffer-cache signature (the raw
//! scroll offset was part of the sig), so every wheel notch re-rastered the whole
//! LCD backbuffer — ~120 ms at 1400×1000. This module implements the *over-scan
//! band* model that decouples scrolling from rastering: the widget rasters a band
//! covering the viewport plus a margin of content above and below, anchored in
//! content space. As long as the live scroll offset stays inside the band,
//! scrolling only changes the blit offset the framework applies to the cached
//! band (see [`crate::widget::BackbufferBand`]) — no re-raster. Leaving the band
//! re-anchors it around the new offset and rasters once.
//!
//! The functions here are the pure band math (kept side-effect free so they are
//! unit-testable in isolation); the `impl TextArea` block wires them into the
//! widget's layout / paint / `backbuffer_band` path.
//!
//! Framed and frameless areas band alike. Rows of the band scroll into the
//! top and bottom padding and must not show there: a framed area paints its
//! padding ring over them in `paint_overlay` ([`TextArea::paint_band_frame`]);
//! a frameless one is transparent and cannot, so it names its padded inner
//! rows ([`TextArea::band_blit_clip_y`]) and the framework clips the blit to
//! them, rounded out to whole physical rows as the raster's own clip rounds
//! them. Columns need nothing: the raster clips its text to the padded inner
//! width. So a frameless band shows exactly what a raster at the live offset
//! clipped to the inner rect shows, wherever the scroll since the band was
//! painted is a whole number of physical pixels. `frameless_band_tests.rs`
//! pins this against the unbanded raster.
//!
//! The collapsed caret is in no band pixel: it paints in `paint_overlay`, and
//! the cache signature (`sig.rs`) holds the selection (`None` while
//! collapsed), not the caret. So a caret move alone changes neither the
//! signature nor the strip plan and rasters nothing (the published planes
//! blit as on an idle frame), and a caret move mixed with edits leaves only
//! the edits' lines to repaint. A selection that appears, changes or goes
//! repaints the whole band (`caret_move_tests.rs`).
//!
//! The anchor is a settled offset: [`settle_scroll_offset`], the rule every
//! live offset follows (clamped to the scroll range, then rounded to a whole
//! logical pixel), so the scroll since the anchor is always a whole number of
//! logical pixels. At device scale 1 that is a whole number of physical
//! pixels, and the band (framed or not) shows exactly the pixels of a fresh
//! raster at every scroll offset, the document end included: where the
//! scroll range ends on a half pixel, the live offset at the end and the
//! anchor there are both half a pixel past it (the last line then sits half
//! a pixel above the bottom padding, wholly in view), and the in-band test
//! and the over-scan measure the range to that settled end, so it is in the
//! band and an idle frame re-anchors nothing (`band_end_tests.rs`). At a
//! fractional scale a whole logical pixel is not a whole physical one (1
//! logical px is 1.25 physical at 1.25), so the band is exact where the
//! scroll since the anchor is a whole number of physical pixels (a multiple
//! of 4 logical px at 1.25, of 2 at 1.5); elsewhere the blit moves by whole
//! physical pixels, as a framed band's does, and glyphs keep the sub-pixel
//! phase they were painted at, up to half a physical pixel from a fresh
//! raster's. The caret and a host's gutter (drawn from the scroll watch) sit
//! at the exact live offset, so there they can be up to half a physical
//! pixel from the blitted rows.
//!
//! An edit repaints only the rows of its changed lines into the retained band
//! buffer, and never fewer pixels than changed: when unsure, the whole band
//! repaints. The contract, from the edit to the published pixels:
//!
//! * The changed rows are found where the text re-wraps (`wrap_cache.rs`
//!   splices the edited source lines' rows and names the rows that differ),
//!   which for a typed key is the key event itself (`ensure_cursor_visible`
//!   re-wraps to scroll the caret into view), one or more `layout`s before the
//!   paint. So the range lives in a [`PendingRepaint`] that every re-wrap
//!   widens, as do the rows the muted range falls on before and after an
//!   edit (`muted.rs`) and the rows a stateful highlighter recolours below it
//!   (`stateful_highlight.rs`), that each `layout` checks against the
//!   previous one ([`TextArea::plan_dirty_strip`]) and that only a raster
//!   (`paint`) clears: it always covers everything the buffer is missing since
//!   it was last painted, or says the whole band is.
//! * The planned strip holds only for the state `layout` planned it for:
//!   [`TextArea::planned_strip`] drops it once the cache signature moved (an
//!   event between that `layout` and the `paint`), and both the framework
//!   (through `backbuffer_band`) and `paint` read it only through there.
//! * The strip's rows are in the band raster's coordinates (rows placed at
//!   the band anchor, not the live scroll offset) and reach as far as the
//!   changed lines' ink can ([`TextArea::dirty_strip_y`]), a bound taken from
//!   the fonts' LCD coverage masks ([`TextArea::ink_reach`]), not from the
//!   line pitch: at a tight line spacing ink reaches several line cells past
//!   its own. `paint` draws what a full repaint draws there, skipping only
//!   lines whose ink cannot reach the rows (the same bound). The framework
//!   (`widget/paint/offscreen.rs`) widens them to whole device rows, clears
//!   those rows of the retained buffer, has `paint` repaint them and publishes
//!   only them, so they come out as a fresh raster's and nothing outside them
//!   changes. A full repaint into the retained buffer clears it first.
//! * A [`LineHighlighter`] closure is called per row at paint time, and a
//!   strip repaints only the changed rows: its colours for a row may depend on
//!   that row's text and on state whose changes bump the async epoch (which
//!   repaints the whole band), not on other rows of the area. Colouring that
//!   carries from line to line belongs in a stateful highlighter, whose
//!   recoloured rows join the strip.

use super::sig::TextAreaSig;
use super::*;
use crate::widget::BackbufferBand;
use crate::widgets::scrollbar::settle_scroll_offset;

/// Find the visual-line index range that differs between two wraps, so an
/// in-place edit can re-raster just that strip. Returns `(first, last,
/// count_changed)` in NEW-line coordinates, where `first..=last` is the
/// smallest range covering every changed line (a common prefix and suffix of
/// identically-rendered lines is trimmed by comparing the rendered `text`).
/// `count_changed` is true when the edit added or removed visual lines, in
/// which case every line from `first` down shifts position and the caller must
/// repaint through the band bottom. `None` when the two wraps render identically.
/// The wrap reports the same from row ranges, [`diff_row_range`]; the tests
/// compare the two.
#[cfg(test)]
pub(super) fn diff_line_range(
    old: &[WrappedLine],
    new: &[WrappedLine],
) -> Option<(usize, usize, bool)> {
    let count_changed = old.len() != new.len();
    let min_len = old.len().min(new.len());
    let mut first = 0;
    while first < min_len && old[first].text == new[first].text {
        first += 1;
    }
    if !count_changed && first == new.len() {
        return None; // identical
    }
    let mut back = 0;
    while back < min_len - first && old[old.len() - 1 - back].text == new[new.len() - 1 - back].text
    {
        back += 1;
    }
    let last = new.len().saturating_sub(1).saturating_sub(back);
    Some((first, last.max(first), count_changed))
}

/// An edit's change to some rows, for [`diff_row_range`]: old bytes
/// `span.0..span.1` became bytes `span.0..span.2` of `text`, the new text,
/// and `removed` is what the old bytes were, when known.
pub(super) struct RowEdit<'a> {
    pub(super) text: &'a str,
    pub(super) span: (usize, usize, usize),
    pub(super) removed: Option<&'a str>,
}

impl RowEdit<'_> {
    /// The painted text (trailing whitespace trimmed) of an old row over old
    /// bytes `start..end`: read from the new text where the edit left the
    /// bytes, and from `removed` where it took them out. `None` when the
    /// removed bytes are not known.
    fn old_row_text(&self, start: usize, end: usize) -> Option<std::borrow::Cow<'_, str>> {
        let (a, old_end, new_end) = self.span;
        let moved = |x: usize| x + new_end - old_end;
        if end <= a {
            return self.text.get(start..end).map(|t| t.trim_end().into());
        }
        if start >= old_end {
            return self
                .text
                .get(moved(start)..moved(end))
                .map(|t| t.trim_end().into());
        }
        let removed = self.removed?;
        let mut out = String::new();
        out.push_str(self.text.get(start.min(a)..a.min(end))?);
        out.push_str(removed.get(start.max(a) - a..end.min(old_end) - a)?);
        if end > old_end {
            out.push_str(self.text.get(moved(old_end.max(start))..moved(end))?);
        }
        out.truncate(out.trim_end().len());
        Some(out.into())
    }

    /// Whether old row `o` paints the text new row `n` does.
    fn same(&self, o: (usize, usize), n: (usize, usize)) -> bool {
        let (a, old_end, new_end) = self.span;
        // Bytes the edit did not reach, where they were: the same text.
        if (o == n && o.1 <= a)
            || (o.0 >= old_end && n == (o.0 + new_end - old_end, o.1 + new_end - old_end))
        {
            return true;
        }
        let new_text = self.text.get(n.0..n.1).map(str::trim_end);
        match (self.old_row_text(o.0, o.1), new_text) {
            (Some(old), Some(new)) => old == new,
            _ => false,
        }
    }
}

/// The rows an edit changed, so an in-place edit can re-raster just that
/// strip: `old` rows (byte ranges of the old text) became `new` rows (of the
/// new text). Returns `(first, last, count_changed)` in indices of `new`, as
/// [`diff_line_range`] does comparing the rows' painted texts: a common
/// prefix and suffix of rows that paint the same text is trimmed. A row
/// whose old text is not known (the edit's removed text was not kept) counts
/// as changed. `None` when the rows paint as before.
pub(super) fn diff_row_range(
    old: &[(usize, usize)],
    new: &[(usize, usize)],
    edit: &RowEdit<'_>,
) -> Option<(usize, usize, bool)> {
    let count_changed = old.len() != new.len();
    let min_len = old.len().min(new.len());
    let mut first = 0;
    while first < min_len && edit.same(old[first], new[first]) {
        first += 1;
    }
    if !count_changed && first == new.len() {
        return None;
    }
    let mut back = 0;
    while back < min_len - first && edit.same(old[old.len() - 1 - back], new[new.len() - 1 - back])
    {
        back += 1;
    }
    let last = new.len().saturating_sub(1).saturating_sub(back);
    Some((first, last.max(first), count_changed))
}

/// What the retained band buffer is missing since its last raster. Re-wraps
/// and recolours widen it ([`Self::widen`]), a `layout` that finds anything
/// besides the text changed makes it [`Self::Full`], and `paint` resets it to
/// [`Self::Clean`]. A strip is planned only from [`Self::Lines`], so a range
/// can never be narrower than what changed: unsure means `Full`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum PendingRepaint {
    /// The buffer shows the current rows.
    #[default]
    Clean,
    /// Rows `first..=last` (current-row coordinates) changed; with
    /// `count_changed` every row from `first` down may have moved.
    Lines {
        first: usize,
        last: usize,
        count_changed: bool,
    },
    /// Only a whole-band repaint is safe.
    Full,
}

impl PendingRepaint {
    /// Widen by rows `first..=last` (`count_changed`: the change added or
    /// removed rows). Ranges merge by union: while no change moved the row
    /// count, both are in the same row coordinates; once one did, the strip
    /// runs from the first changed row to the end, which covers every row any
    /// of them moved.
    pub(crate) fn widen(self, first: usize, last: usize, count_changed: bool) -> Self {
        match self {
            Self::Clean => Self::Lines {
                first,
                last,
                count_changed,
            },
            Self::Lines {
                first: f0,
                last: l0,
                count_changed: c0,
            } => Self::Lines {
                first: first.min(f0),
                last: last.max(l0),
                count_changed: count_changed || c0,
            },
            Self::Full => Self::Full,
        }
    }
}

/// Whether a buffer rastered in state `prev` can be brought to state `now` by
/// repainting changed rows alone: no selection in either (no selection band
/// to redraw elsewhere) and every other paint input in the signature (size,
/// band anchor and over-scan, alignment, font size, focus, hover, sideways
/// scroll, wrap mode, muted range, highlighter revision, ...) unchanged. Only
/// the text epoch may differ. The collapsed caret is not in the signature at
/// all: it paints in the overlay.
fn strip_compatible(prev: &TextAreaSig, now: &TextAreaSig) -> bool {
    let without_text = |s: &TextAreaSig| TextAreaSig {
        epoch: 0,
        ..s.clone()
    };
    prev.selection.is_none() && now.selection.is_none() && without_text(prev) == without_text(now)
}

/// Whether a line whose baseline sits at `baseline` can draw into the strip
/// extent `strip`: its ink, up to `reach` `(above, below)` the baseline (see
/// [`TextArea::ink_reach`]), meets the extent. Always true without a strip.
pub(super) fn line_near_strip(baseline: f64, strip: Option<(f64, f64)>, reach: (f64, f64)) -> bool {
    let (above, below) = reach;
    strip.is_none_or(|(lo, hi)| baseline + above >= lo && baseline - below <= hi)
}

/// The physical px per logical px [`TextArea::ink_reach`] converts a text
/// mask's device-row overhang at: the framework's effective scale (device ×
/// UX, what `App::paint` scales the root by), capped at 1 so an area an
/// ancestor scales down to no fewer than one physical px per logical px is
/// still covered. A smaller scale only widens the reach.
pub(super) fn strip_scale_floor() -> f64 {
    crate::ux_scale::effective_scale().clamp(1e-3, 1.0)
}

/// Over-scan margin as a fraction of the viewport height, applied to *each*
/// side of the band. `0.5` gives one whole viewport of over-scan in total (half
/// above, half below), so — for the code editor's ~17.5 px line pitch and a
/// ~1000 px viewport — roughly nine 3-line wheel notches fit before the band
/// must re-anchor. Larger values re-anchor less often but make each re-anchor
/// raster (and the buffer) proportionally bigger; one viewport total is a good
/// balance and matches the design brief.
pub(crate) const BAND_OVERSCAN_FRACTION: f64 = 0.5;

/// Anchor + over-scan extents of the currently rastered band. Recomputed each
/// `layout`. `active` is false when the content fits (nothing to scroll), which
/// keeps the widget on the byte-identical bounds-sized backbuffer path, framed
/// or not.
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct BandState {
    pub active: bool,
    /// Scroll offset (content space) the band was rastered at: a settled
    /// offset ([`settle_scroll_offset`]), so a whole logical pixel.
    pub anchor: f64,
    /// Extra logical px of content rastered above the viewport top.
    pub over_top: f64,
    /// Extra logical px of content rastered below the viewport bottom.
    pub over_bottom: f64,
}

/// Over-scan extents around `anchor`, clamped to the content actually available
/// on each side. `margin` is the desired extent per side (logical px);
/// `max_scroll` is the furthest offset the band must reach, the settled end
/// of the scroll range in [`TextArea::recompute_band`].
///
/// Scrolling up consumes `over_top` (content above the viewport, of which there
/// is `anchor` px); scrolling down consumes `over_bottom` (content below, of
/// which there is `max_scroll - anchor` px). Clamping to the available content
/// keeps the band from wasting buffer on regions that can never be scrolled into
/// view, and guarantees the in-band range never extends past the scroll limits.
pub(crate) fn plan_overscan(anchor: f64, max_scroll: f64, margin: f64) -> (f64, f64) {
    let margin = margin.max(0.0);
    let over_top = margin.min(anchor.max(0.0));
    let over_bottom = margin.min((max_scroll - anchor).max(0.0));
    (over_top, over_bottom)
}

/// Is the live scroll `offset` still inside the band anchored at `anchor`?
///
/// The band covers `[anchor - over_top, anchor + over_bottom]`; a small epsilon
/// absorbs float wobble at the exact edge so we don't re-anchor spuriously.
pub(crate) fn offset_in_band(offset: f64, anchor: f64, over_top: f64, over_bottom: f64) -> bool {
    const EPS: f64 = 1e-6;
    offset >= anchor - over_top - EPS && offset <= anchor + over_bottom + EPS
}

impl TextArea {
    /// Recompute the over-scan band after the wrap cache + scroll offset are up
    /// to date (called from `layout`, after `sync_scroll`). Re-anchors — and
    /// thereby changes the cache signature, forcing one re-raster — only when
    /// the live offset has left the current band, the band is inactive, or the
    /// content shrank below the anchor. Ordinary in-band scrolling leaves the
    /// band untouched, so the sig is stable and no re-raster happens.
    pub(crate) fn recompute_band(&mut self) {
        let max_scroll = self.max_scroll_y();
        if max_scroll <= 0.0 || self.cached_line_h <= 0.0 {
            // Everything fits: no scrolling, so keep the plain bounds-sized path.
            self.band.active = false;
            return;
        }
        // The band lives in the settled offsets: the live offset is always one
        // (`sync_scroll`'s clamp settles it), and so is the anchor, so at
        // device scale 1 the blit moves by whole pixels. Where the travel
        // ends on a half pixel the settled end is half a pixel past
        // `max_scroll`; the anchor may sit there, and the over-scan reaches
        // it, so the band neither re-anchors on every layout at the end nor
        // leaves the reachable end out.
        let end = settle_scroll_offset(max_scroll, max_scroll);
        let vp = self.inner_height();
        let margin = vp * BAND_OVERSCAN_FRACTION;
        let live = self.vbar.offset;
        let in_band = self.band.active
            && self.band.anchor <= end
            && offset_in_band(
                live,
                self.band.anchor,
                self.band.over_top,
                self.band.over_bottom,
            );
        if !in_band {
            let anchor = settle_scroll_offset(live, max_scroll);
            let (over_top, over_bottom) = plan_overscan(anchor, end, margin);
            self.band = BandState {
                active: true,
                anchor,
                over_top,
                over_bottom,
            };
        }
    }

    /// The [`BackbufferBand`] the framework reads to size the taller buffer and
    /// compute the blit offset. `None` when the content fits (byte-identical
    /// bounds-sized path). `blit_dy` is the residual between the live offset and
    /// the band anchor — the only thing that changes as the user scrolls within
    /// the band, and it flows purely into the blit, never the raster.
    pub(crate) fn backbuffer_band_impl(&self) -> Option<BackbufferBand> {
        if !self.band.active {
            return None;
        }
        Some(BackbufferBand {
            overscan_top: self.band.over_top,
            overscan_bottom: self.band.over_bottom,
            blit_dy: self.vbar.offset - self.band.anchor,
            // The rows of the planned strip, read through the same guard
            // `paint` reads (`planned_strip`): the framework widens them to
            // whole device rows, clears them and hands them back to `paint`
            // (`BackbufferCache::partial_strip_y`), so both sides agree on the
            // rows. `None`: repaint the whole band.
            dirty_strip_y: self
                .planned_strip()
                .map(|(first, last)| self.dirty_strip_y_in_band(first, last)),
        })
    }

    /// The rows the band blit may show, for
    /// [`Widget::backbuffer_band_clip_y`]: the padded inner rows of a
    /// frameless banded area. Band rows scroll into the top and bottom
    /// padding; a framed area covers them with its padding ring in
    /// `paint_overlay`, a frameless one is transparent and cannot, so the
    /// framework clips the blit to these rows instead. They are the rows the
    /// unbanded raster clips its text to (`paint`'s clip at the live
    /// offset), and the framework rounds them out to whole physical rows as
    /// that clip's edges are rounded, so the blit shows what that raster
    /// would. Columns need no clip: the band raster clips its text to the
    /// padded inner width itself, sideways scroll included, as the unbanded
    /// raster does. `None` when framed (the framed blit stays as it is) or
    /// unbanded.
    pub(crate) fn band_blit_clip_y(&self) -> Option<(f64, f64)> {
        if self.frame || !self.band.active {
            return None;
        }
        let lo = self.padding;
        Some((lo, (self.bounds.height - self.padding).max(lo)))
    }

    /// The strip [`Self::plan_dirty_strip`] planned, if the state it was
    /// planned for is still the current one: the signature `layout` stored
    /// right after planning still matches (an event since, such as an edit, a
    /// selection or a focus change, changes it; a collapsed caret's move
    /// changes no band pixel and so leaves it). Otherwise `None`, a full
    /// repaint. Both the framework (through `backbuffer_band`) and `paint`
    /// read the strip only through here, so they cannot disagree.
    ///
    /// The size is the exception: `layout` signs the size it returned, and a
    /// host may then set other bounds (one that rounds its children's rects
    /// does, on every frame alike), which the buffer is painted at. So the
    /// size is compared with the one the last raster painted at instead
    /// ([`sig::size_bits`]); `plan_dirty_strip` has already compared the
    /// signed sizes from layout to layout.
    pub(crate) fn planned_strip(&self) -> Option<(usize, usize)> {
        let lines = self.render_dirty_lines.get()?;
        let current = self.band.active
            && self.last_sig.as_ref().map(TextAreaSig::without_size)
                == Some(self.cache_sig().without_size())
            && self.raster_size == Some(sig::size_bits(self.bounds));
        current.then_some(lines)
    }

    /// [`dirty_strip_y`](Self::dirty_strip_y) placed as `paint` places it:
    /// at the band's anchor, not the live offset. The framework asks before
    /// `paint` runs, when the rows still sit at the live offset; after an
    /// in-band scroll in the same frame as the edit (the caret scrolled into
    /// view) the two differ by the blit offset, and the rows copied into the
    /// cached planes would miss the strip.
    fn dirty_strip_y_in_band(&self, first: usize, last: usize) -> (f64, f64) {
        let outside = self.render_band_offset.replace(Some(self.band.anchor));
        let extent = self.dirty_strip_y(first, last);
        self.render_band_offset.set(outside);
        extent
    }

    /// Vertical extent (local Y-up) of the band being painted into the buffer:
    /// the padded inner rect expanded by the over-scan margins. Used to expand
    /// the paint clip and to cull lines that fall entirely outside the band.
    /// Collapses to the plain inner rect when the band is inactive.
    pub(crate) fn band_clip_y(&self) -> (f64, f64) {
        let lo = self.padding;
        let hi = (self.bounds.height - self.padding).max(lo);
        if self.band.active {
            (lo - self.band.over_bottom, hi + self.band.over_top)
        } else {
            (lo, hi)
        }
    }

    /// Test/introspection hook: number of real backbuffer re-rasters (each
    /// `paint` into the buffer bumps it). Scrolling within a band must not
    /// increment this; re-anchoring or editing must.
    pub fn debug_raster_count(&self) -> u64 {
        self.raster_count.get()
    }

    /// Test/introspection hook: number of *partial* (dirty-line-strip)
    /// re-rasters. A localized edit within an active band bumps this; a
    /// re-anchor or a structural change (resize, wrap re-flow) does not.
    pub fn debug_strip_raster_count(&self) -> u64 {
        self.strip_raster_count.get()
    }

    /// Decide whether the pending re-raster can be confined to the changed
    /// row strip (repainting just those rows into the retained band buffer)
    /// instead of rebuilding the whole band. Sets [`Self::render_dirty_lines`];
    /// `None` there means a full band repaint. The plan is for this layout's
    /// state only: `layout` stores that state's signature right after, and
    /// [`Self::planned_strip`] ignores the plan once the signature moves.
    ///
    /// Runs every `layout`, before `last_sig` takes this layout's signature, so
    /// the layouts since the last raster compare as an unbroken chain: any one
    /// that sees more than the text change (see [`strip_compatible`]), the band
    /// inactive, or no previous signature makes [`Self::pending_repaint`]
    /// `Full` until the next paint, which keeps a later layout from planning a
    /// strip over a buffer rastered for another anchor, size or selection. The
    /// rows the stateful highlighter recoloured in this layout join the
    /// pending rows first. A full repaint is always correct because it paints
    /// the whole band into a cleared buffer (over an opaque background when
    /// framed, over nothing when frameless). The framework additionally vetoes
    /// the strip (via `partial_allowed`) whenever it cannot reuse the retained
    /// buffer and planes.
    pub(crate) fn plan_dirty_strip(&mut self) {
        self.render_dirty_lines.set(None);
        if let Some((first, last)) = self.highlight_change {
            self.pending_repaint = self.pending_repaint.widen(first, last, false);
        }
        let stable = self.band.active
            && self.row_count() > 0
            && self
                .last_sig
                .as_ref()
                .is_some_and(|prev| strip_compatible(prev, &self.cache_sig()));
        if !stable {
            self.pending_repaint = PendingRepaint::Full;
            return;
        }
        let PendingRepaint::Lines {
            first,
            last,
            count_changed,
        } = self.pending_repaint
        else {
            return;
        };
        let n = self.row_count();
        // A wrap-count change shifts every line from `first` down, so repaint
        // through the last line (the band clip + per-line culling keep the
        // actual work to the band-visible rows).
        let end = if count_changed {
            n - 1
        } else {
            last.min(n - 1)
        };
        let first = first.min(n - 1);
        self.render_dirty_lines.set(Some((first, end.max(first))));
    }

    /// Y-up extent (clamped to the band clip) of the rows a strip repaint of
    /// visual lines `first..=last` refreshes, at the current
    /// `render_band_offset` ([`Self::dirty_strip_y_in_band`] places it at the
    /// band anchor). The extent is where the changed lines' ink can be, old
    /// or new: from [`Self::ink_reach`] above `first`'s baseline to its reach
    /// below `last`'s, never one line cell, which a tight line spacing makes
    /// shorter than the ink. Old and new lines of the same index share a
    /// baseline, except when the line count changed, and then `last` is the
    /// final line and the extent runs to the band bottom, where any line the
    /// edit removed or moved down was.
    pub(crate) fn dirty_strip_y(&self, first: usize, last: usize) -> (f64, f64) {
        let (clip_lo, clip_hi) = self.band_clip_y();
        let (above, below) = self.ink_reach();
        // Line cells stack top-to-bottom in Y-up: `first` (smaller index) is
        // higher (larger Y).
        let hi = (self.line_baseline_y(first) + above).min(clip_hi);
        let lo = if last + 1 >= self.row_count() {
            clip_lo
        } else {
            (self.line_baseline_y(last) - below).max(clip_lo)
        };
        (lo, hi.max(lo))
    }

    /// How far `(above, below)` a baseline any glyph this area paints can put
    /// ink, in logical px (both positive), independent of the line spacing.
    /// The strip runs only for LCD text (`widget/paint/offscreen.rs`), which
    /// is drawn from cached coverage masks and puts no ink outside its mask's
    /// rows, stacked marks and other vertical GPOS offsets included. So the
    /// bound is the full vertical reach of a placed mask of the font
    /// ([`crate::lcd_coverage::text_mask_reach_px`], the same geometry the
    /// mask builder sizes masks by), its device-row overhang converted to
    /// logical px at the smallest physical scale the area paints at (see
    /// [`strip_scale_floor`]). Each face of the fallback chain contributes its
    /// own ink bound too, though a fallback glyph is cropped to the primary's
    /// mask, and the faux weight's outward thickening is added on top: both
    /// only widen the bound. Outline (non-LCD) text never strips; were strips
    /// enabled for it, this bound would have to come from the shaped glyphs'
    /// y offsets and boxes instead, as nothing confines outline ink.
    pub(crate) fn ink_reach(&self) -> (f64, f64) {
        let size = self.font_size;
        let scale = strip_scale_floor();
        let (mut above, mut below) = (0.0_f64, 0.0_f64);
        let mut face = Some(&self.font);
        while let Some(f) = face {
            // In device px at `scale`, back to logical: the ink bound scales
            // with the size, the overhang's device rows grow as the scale
            // falls.
            let (a, b) = crate::lcd_coverage::text_mask_reach_px(f, size * scale);
            above = above.max(a / scale);
            below = below.max(b / scale);
            face = f.fallback.as_ref();
        }
        let weight = (crate::font_settings::current_faux_weight().abs()
            + self.font.faux_bold_weight().abs())
            * size
            / 15.0;
        (above + weight, below + weight)
    }

    /// Stroke the rounded border in the current focus/hover colour. Shared by
    /// the cached (non-band) paint and the fixed band-mode overlay so the frame
    /// looks identical either way. Frameless: no border and so no focus ring.
    pub(crate) fn paint_border(&self, ctx: &mut dyn DrawCtx, v: &crate::theme::Visuals) {
        if !self.frame {
            return;
        }
        let w = self.bounds.width;
        let h = self.bounds.height;
        let border = self.theme.border_color_for(
            self.focused,
            self.hovered,
            v.widget_stroke,
            v.widget_stroke_active,
            v.accent,
        );
        let line_width = self.theme.border_width_for(self.focused);
        ctx.set_stroke_color(border);
        ctx.set_line_width(line_width);
        ctx.begin_path();
        let inset = line_width * 0.5;
        ctx.rounded_rect(
            inset,
            inset,
            (w - line_width).max(0.0),
            (h - line_width).max(0.0),
            self.corner_radius(),
        );
        ctx.stroke();
    }

    /// Re-establish the fixed frame over a scrolled band blit: fill the padding
    /// ring (rounded outer edge minus the sharp inner content rect, even-odd) in
    /// the widget bg so text that bled into the padding while scrolling is
    /// covered and the rounded corners are restored, then stroke the border.
    /// Drawn in `paint_overlay` so it never scrolls with the cached content.
    /// Framed only: a frameless area has no ring to paint, and the framework
    /// clips its band blit to the inner rows instead ([`Self::band_blit_clip_y`]).
    pub(crate) fn paint_band_frame(&self, ctx: &mut dyn DrawCtx, v: &crate::theme::Visuals) {
        if !self.frame {
            return;
        }
        let w = self.bounds.width;
        let h = self.bounds.height;
        let inner_w = (w - self.padding * 2.0).max(0.0);
        let inner_h = (h - self.padding * 2.0).max(0.0);
        ctx.set_fill_color(self.background_color(v));
        ctx.set_fill_rule(crate::draw_ctx::FillRule::EvenOdd);
        ctx.begin_path();
        ctx.rounded_rect(0.0, 0.0, w, h, self.corner_radius());
        ctx.rect(self.padding, self.padding, inner_w, inner_h);
        ctx.fill();
        ctx.set_fill_rule(crate::draw_ctx::FillRule::NonZero);
        self.paint_border(ctx, v);
    }
}

#[cfg(test)]
mod tests {
    use super::{offset_in_band, plan_overscan};

    #[test]
    fn overscan_is_symmetric_in_the_interior() {
        // Anchored mid-document with plenty of content both sides: full margin.
        let (top, bottom) = plan_overscan(1000.0, 2000.0, 400.0);
        assert_eq!(top, 400.0);
        assert_eq!(bottom, 400.0);
    }

    #[test]
    fn overscan_clamps_to_available_content_at_the_top() {
        // Near the top there are only 100 px of content above the viewport, so
        // the top over-scan can't exceed that (nothing to raster above it).
        let (top, bottom) = plan_overscan(100.0, 2000.0, 400.0);
        assert_eq!(top, 100.0);
        assert_eq!(bottom, 400.0);
    }

    #[test]
    fn overscan_clamps_to_available_content_at_the_bottom() {
        let (top, bottom) = plan_overscan(1950.0, 2000.0, 400.0);
        assert_eq!(top, 400.0);
        assert_eq!(bottom, 50.0);
    }

    #[test]
    fn in_band_covers_anchor_plus_minus_overscan() {
        let (anchor, over_top, over_bottom) = (1000.0, 400.0, 400.0);
        assert!(offset_in_band(1000.0, anchor, over_top, over_bottom));
        assert!(offset_in_band(600.0, anchor, over_top, over_bottom)); // top edge
        assert!(offset_in_band(1400.0, anchor, over_top, over_bottom)); // bottom edge
        assert!(!offset_in_band(599.0, anchor, over_top, over_bottom));
        assert!(!offset_in_band(1401.0, anchor, over_top, over_bottom));
    }

    #[test]
    fn planned_band_never_extends_past_scroll_limits() {
        // Whatever the anchor, anchor - over_top >= 0 and
        // anchor + over_bottom <= max_scroll, so the in-band range is always a
        // reachable sub-range of [0, max_scroll].
        let max_scroll = 2000.0;
        let margin = 700.0;
        for &anchor in &[0.0, 5.0, 350.0, 1000.0, 1990.0, 2000.0] {
            let (top, bottom) = plan_overscan(anchor, max_scroll, margin);
            assert!(anchor - top >= -1e-9, "top edge below 0 at anchor {anchor}");
            assert!(
                anchor + bottom <= max_scroll + 1e-9,
                "bottom edge past max at anchor {anchor}"
            );
        }
    }
}
