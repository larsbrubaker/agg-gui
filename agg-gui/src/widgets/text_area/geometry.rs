//! Cursor / hit-test and content-alignment geometry for [`TextArea`], split
//! out of `text_area.rs` to keep that file under the 800-line cap.
//!
//! These helpers map between byte offsets in the text and widget-local (Y-up)
//! coordinates. Every one of them routes vertical placement through
//! [`TextArea::content_top_y`] / [`TextArea::line_top_y`], so scrolling (and the
//! over-scan band's paint-time anchor override) is applied consistently across
//! hit-testing, the caret overlay, and cursor-position queries. Those two, with
//! the alignment helpers below them ([`TextHAlign`] / [`TextVAlign`] shifts and
//! the inner width), are the one place the content's position is worked out.

use super::*;

/// Clamp the caret's vertical span `[p_y, p_y + line_h]` (Y-up) to the padded
/// inner band `[inner_lo, inner_hi]`, returning the visible sub-segment. Yields
/// `None` when the caret's line has scrolled entirely outside the inner rect,
/// so the un-clipped `paint_overlay` never strokes the caret over the
/// border/padding.
pub(crate) fn caret_visible_segment(
    p_y: f64,
    line_h: f64,
    inner_lo: f64,
    inner_hi: f64,
) -> Option<(f64, f64)> {
    let y0 = p_y.max(inner_lo);
    let y1 = (p_y + line_h).min(inner_hi);
    if y1 > y0 {
        Some((y0, y1))
    } else {
        None
    }
}

impl TextArea {
    /// Locate the (line_index, byte_pos_in_text) that the given cursor
    /// byte offset lives on.  Returns `(0, 0)` on empty content.
    ///
    /// The first row with `start <= byte_pos <= end` (a position at a soft
    /// wrap is the end of the row before it), else the last row. Rows are in
    /// text order with starts and ends that never decrease, so that row is
    /// the first whose end reaches `byte_pos`, found in the line index
    /// (`rows.rs`): the caret's row is looked up on every key and paint of a
    /// file of millions.
    pub(super) fn line_for_cursor(&self, byte_pos: usize) -> usize {
        self.rows().row_for_byte(byte_pos)
    }

    /// The rows whose band `[top - line_h, top]` may meet the vertical clip
    /// `[clip_lo, clip_hi]`: a range worked out from the uniform row height,
    /// one row wider each side than the arithmetic says, so float rounding
    /// never drops a row. Paint loops over it and still tests each row, so a
    /// raster visits the rows on screen rather than every row of the file.
    pub(super) fn rows_near_clip(&self, clip_lo: f64, clip_hi: f64) -> std::ops::Range<usize> {
        let n = self.row_count();
        let h = self.cached_line_h;
        if n == 0 || h <= 0.0 || !h.is_finite() {
            return 0..n;
        }
        let top = self.content_top_y();
        // Row `i` is kept for `(top - clip_hi) / h - 1 <= i <= (top - clip_lo) / h`.
        let lo = ((top - clip_hi) / h - 2.0).floor().max(0.0);
        let hi = ((top - clip_lo) / h + 2.0).ceil();
        if !(lo.is_finite() && hi.is_finite()) {
            return 0..n;
        }
        let hi = (hi.max(0.0) as usize).min(n);
        (lo as usize).min(hi)..hi
    }

    /// Hit-test a widget-local point to a text byte offset.  Clamps to
    /// `[0, text.len()]` at the edges.  `local` is Y-UP.
    pub(super) fn byte_offset_at(&self, local: Point) -> usize {
        let rows = self.rows();
        if rows.is_empty() || self.cached_line_h <= 0.0 {
            return 0;
        }
        // Visual lines stack top-to-bottom; Y-up flips their y coords.
        // Line 0 sits at the top (high Y), line N at the bottom (low Y).
        // `content_top_y` folds in the vertical-alignment shift.
        let rel_from_top = self.content_top_y() - local.y;
        let mut line_idx = (rel_from_top / self.cached_line_h).floor() as isize;
        if line_idx < 0 {
            line_idx = 0;
        }
        if line_idx as usize >= rows.len() {
            line_idx = rows.len() as isize - 1;
        }
        let Some(line) = rows.get(line_idx as usize) else {
            return 0;
        };
        // X hit test: the character boundary of the line whose painted x is
        // nearest (`row_x.rs`, from the row's checkpoints when it is long).
        // The line's x start folds in the horizontal-alignment shift.
        let pad_x = self.line_x_start(&line);
        let rel_x = (local.x - pad_x).max(0.0);
        line.start + self.row_nearest_boundary(&line, rel_x)
    }

    /// Screen position (widget-local, Y-UP) of the given cursor byte
    /// offset.  Returns the bottom-left corner of the cursor glyph
    /// cell.
    pub(super) fn pos_for_cursor(&self, byte_pos: usize) -> Point {
        let rows = self.rows();
        let line_idx = rows.row_for_byte(byte_pos);
        let Some(line) = rows.get(line_idx) else {
            return Point::ORIGIN;
        };
        // Measure against the *source* substring, not `line.text`: the wrap
        // layout trims trailing whitespace from `line.text`, so a caret sitting
        // after typed trailing spaces would otherwise collapse back to the last
        // glyph. `[line.start..byte_pos]` preserves those space advances (they
        // have no visible glyph but still move the pen) so the caret tracks each
        // space, matching egui. Falls back to the trimmed text on the (shouldn't
        // happen) chance byte_pos isn't a source char boundary.
        let seg_end = byte_pos.clamp(line.start, line.end);
        let x = self.line_x_start(&line) + {
            let seg = rows.text().get(line.start..seg_end).unwrap_or_else(|| {
                let offset = byte_pos.saturating_sub(line.start).min(line.text.len());
                line.text.get(..offset).unwrap_or(line.text)
            });
            self.row_caret_x(&line, seg)
        };
        // Y-up: line i top-edge folds in the vertical-alignment shift.
        let line_top = self.line_top_y(line_idx);
        let line_bottom = line_top - self.cached_line_h;
        Point::new(x, line_bottom)
    }

    /// Glyph baseline Y (Y-up) for visual line `i`, vertically centring the
    /// font's full vertical extent within the 1.35× line cell.
    ///
    /// `descent` is a POSITIVE quantity here (see [`Font::descender_px`]), so
    /// the text block's height is `ascent + descent`. Getting this wrong pushes
    /// the block up and clips line 0's ascenders against the padded inner-rect
    /// clip, so paint and the clip-safety test share this single helper.
    pub(super) fn line_baseline_y(&self, i: usize) -> f64 {
        let ascent = self.font.ascender_px(self.font_size);
        let descent = self.font.descender_px(self.font_size);
        let line_top = self.line_top_y(i);
        let line_bottom = line_top - self.cached_line_h;
        let baseline = line_bottom + (self.cached_line_h - (ascent + descent)) * 0.5 + descent;
        // Snap to the pixel grid when hinting is on so multi-line text lands
        // stems on physical rows exactly like `Label` (no-op when hinting off).
        crate::font_settings::snap_baseline_y(baseline)
    }

    // ── Content-alignment geometry ────────────────────────────────────────
    //
    // Alignment shifts where wrapped lines sit inside the padded inner rect.
    // These helpers are the single source of truth for that offset math so
    // paint, cursor overlay, hit-testing and cursor-position queries all agree.

    /// Resolved horizontal alignment (cell binding wins over the static value).
    pub(super) fn resolved_h_align(&self) -> TextHAlign {
        self.h_align_cell
            .as_ref()
            .map(|c| c.get())
            .unwrap_or(self.content_h_align)
    }

    /// Resolved vertical alignment (cell binding wins over the static value).
    pub(super) fn resolved_v_align(&self) -> TextVAlign {
        self.v_align_cell
            .as_ref()
            .map(|c| c.get())
            .unwrap_or(self.content_v_align)
    }

    /// Inner content width (widget width minus horizontal padding).
    pub(super) fn inner_width(&self) -> f64 {
        (self.bounds.width
            - self.padding * 2.0
            - crate::widgets::scrollbar::editor_gutter(self.vbar.content, self.inner_height()))
        .max(0.0)
    }

    /// Vertical shift (downward, in the Y-up frame) applied to the whole line
    /// block to honour [`TextVAlign`]. `0` for `Top`.
    pub(super) fn v_align_shift(&self) -> f64 {
        let content_h = self.row_count() as f64 * self.cached_line_h;
        let inner_h = (self.bounds.height - self.padding * 2.0).max(0.0);
        let slack = (inner_h - content_h).max(0.0);
        match self.resolved_v_align() {
            TextVAlign::Top => 0.0,
            TextVAlign::Center => slack * 0.5,
            TextVAlign::Bottom => slack,
        }
    }

    /// Y coordinate (Y-up) of the TOP edge of visual line 0.
    ///
    /// Folds in the internal vertical scroll offset: as the user scrolls down
    /// (`vbar.offset` grows), line 0 rises above the visible top edge and lower
    /// lines come into view. Every geometry query (paint, hit-test, cursor
    /// overlay, scroll-to-cursor) routes through here, so they all agree.
    pub(super) fn content_top_y(&self) -> f64 {
        // While rastering the over-scan band, positioning uses the band's fixed
        // anchor (set in `paint`), so the cached bitmap is stable as the user
        // scrolls and only the blit offset moves. Everywhere else (hit-test,
        // caret overlay, scroll math) uses the live offset.
        let offset = self.render_band_offset.get().unwrap_or(self.vbar.offset);
        self.bounds.height - self.padding - self.v_align_shift() + offset
    }

    /// Y coordinate (Y-up) of the top edge of visual line `i`.
    pub(super) fn line_top_y(&self, i: usize) -> f64 {
        self.content_top_y() - i as f64 * self.cached_line_h
    }

    /// Horizontal start (x) of a line's rendered text, honouring [`TextHAlign`].
    /// Only a centred or right-aligned line is measured: a left-aligned one
    /// starts at the padding whatever its width, and an unwrapped line can be
    /// megabytes long.
    pub(super) fn line_x_start(&self, line: &RowRef<'_>) -> f64 {
        let slack = || {
            // Kept with a long row once measured (`long_row.rs`).
            let line_w = self.row_width(line);
            (self.inner_width() - line_w).max(0.0)
        };
        let shift = match self.resolved_h_align() {
            TextHAlign::Left => 0.0,
            TextHAlign::Center => slack() * 0.5,
            TextHAlign::Right => slack(),
        };
        self.padding + shift - self.h_offset
    }
}
