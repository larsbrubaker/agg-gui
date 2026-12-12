//! Internal vertical scrolling for [`TextArea`], split out of `text_area.rs`
//! to keep that file under the 800-line cap.
//!
//! Rather than embedding a `ScrollView`, `TextArea` composes the same
//! [`ScrollbarAxis`](crate::widgets::scrollbar::ScrollbarAxis) primitive that
//! `ScrollView` uses. That keeps the overflow math, thumb geometry, drag/hover
//! interaction and painting pixel-consistent with every other scroll bar in the
//! app, and lets the widget read the global scroll style/visibility so the
//! Appearance demo's live tweaks apply here too.
//!
//! The scroll offset (`vbar.offset`) is folded into
//! [`TextArea::content_top_y`], so all existing geometry (paint, hit-test,
//! cursor overlay) inherits scrolling for free. `0` shows the first line;
//! larger offsets reveal lower lines.
//!
//! The vertical bar is a *floating overlay* (it does not shrink the text wrap
//! width). This matches the default [`ScrollBarKind::Floating`] and avoids a
//! wrap/overflow feedback loop; the thin dormant bar rarely occludes glyphs and
//! grows only while hovered/dragged.

use std::rc::Weak;

use super::line_index::LineIndex;
use super::*;
use crate::geometry::Point;
use crate::widgets::scroll_view::{
    current_scroll_style, current_scroll_visibility, ScrollBarStyle, ScrollBarVisibility,
};
use crate::widgets::scrollbar::{
    paint_prepared_scrollbar, settle_scroll_offset, ScrollbarGeometry, ScrollbarOrientation,
    DEFAULT_GRAB_MARGIN,
};

/// Outcome of routing a `MouseMove` through the scroll bar first.
pub(crate) enum ScrollMove {
    /// The bar thumb is being dragged; `bool` = offset changed this move.
    Dragging(bool),
    /// Not dragging; `bool` = the bar's hover state changed this move.
    Hover(bool),
}

/// Shared read-out of a [`TextArea`]'s scroll state for a *sibling* widget that
/// must mirror the editor's viewport (e.g. a line-number gutter) but lives
/// outside its subtree and so cannot see the internal scroll bar. Published
/// through [`TextArea::with_scroll_watch`].
///
/// The gutter's core problem is that the editor scrolls in *visual-row* pixel
/// space while it numbers *source* lines; with soft-wrapping the two diverge, so
/// a bare offset is not enough. The row queries bridge that:
/// [`first_row_of_line`](Self::first_row_of_line) is the visual row source
/// line `i`'s number sits on, and [`line_of_row`](Self::line_of_row) the
/// source line a row shows. They read the area's line index (`line_index.rs`)
/// in logarithmic time, so a keystroke rewrites nothing here and a frame asks
/// only about the lines it paints.
///
/// The area wraps only the lines in and around its view and its caret's and
/// estimates the rows of the others (`lazy_wrap.rs`), so the
/// [`row_count`](Self::row_count), and the row of a line or the line of a row
/// past lines not wrapped yet, are estimates until those lines are shown. They are
/// consistent with each other and with [`offset_px`](Self::offset_px): the
/// rows in view, and so the numbers a gutter puts on them, are exact, and a
/// scroll to [`first_row_of_line`](Self::first_row_of_line) shows that line.
/// Monospaced ASCII text is wrapped exactly from the start.
#[derive(Clone, Debug, Default)]
pub struct TextAreaScrollInfo {
    /// Vertical scroll offset in px from the top (0 = first row visible), the
    /// same value [`TextArea::scroll_offset`] reports. Refreshed on every offset
    /// change (wheel, drag, scroll-to-caret, relayout clamp).
    pub offset_px: f64,
    /// The line index of the area that last wrapped its text, which the row
    /// queries read. Rows follow the area's text from its last layout.
    rows: Weak<RefCell<LineIndex>>,
}

impl TextAreaScrollInfo {
    /// Read the published area's line index; `None` before the area's first
    /// layout, after it is dropped, or while it is re-wrapping.
    fn read<R>(&self, f: impl FnOnce(&LineIndex) -> R) -> Option<R> {
        let index = self.rows.upgrade()?;
        let index = index.try_borrow().ok()?;
        index.is_built().then(|| f(&index))
    }

    /// How many source lines the area's text has (0 before its first
    /// layout).
    pub fn line_count(&self) -> usize {
        self.read(LineIndex::line_count).unwrap_or(0)
    }

    /// How many visual rows the area's lines wrap into (0 before its first
    /// layout); an estimate while lines far from the view are not wrapped
    /// (see the type's docs).
    pub fn row_count(&self) -> usize {
        self.read(LineIndex::row_count).unwrap_or(0)
    }

    /// The first visual row of source line `line`: where its number belongs.
    /// Continuation rows of a wrapped line fall between one line's first row
    /// and the next's and get no number; with no soft-wrapping it is `line`
    /// itself. Past the last line, the row count. Past lines not wrapped yet
    /// the row is an estimate, consistent with the offset (see the type's
    /// docs).
    pub fn first_row_of_line(&self, line: usize) -> usize {
        self.read(|index| index.first_row_of_line(line))
            .unwrap_or(0)
    }

    /// The source line visual row `row` shows (the last line past the last
    /// row; 0 before the first layout). Exact for the rows in view; past lines
    /// not wrapped yet, the line the view will show at that row once scrolled
    /// there, before the rows around it are corrected (see the type's docs).
    pub fn line_of_row(&self, row: usize) -> usize {
        self.read(|index| index.line_of_row(row)).unwrap_or(0)
    }
}

impl TextArea {
    /// Inner content height (widget height minus vertical padding).
    pub(crate) fn inner_height(&self) -> f64 {
        (self.bounds.height - self.padding * 2.0).max(0.0)
    }

    /// Total wrapped-content height at the last layout: lines × line
    /// advance, without padding (C#'s auto-sized edit widget's height). An
    /// estimate while lines far from the view are not wrapped yet
    /// (`lazy_wrap.rs`; see [`TextAreaScrollInfo`]).
    pub fn content_height(&self) -> f64 {
        self.row_count() as f64 * self.cached_line_h
    }

    /// Furthest the content can scroll (0 when everything fits).
    pub(crate) fn max_scroll_y(&self) -> f64 {
        (self.content_height() - self.inner_height()).max(0.0)
    }

    /// Current vertical scroll offset (0 = top). Exposed for tests/inspectors.
    pub fn scroll_offset(&self) -> f64 {
        self.vbar.offset
    }

    /// Scroll to `offset` px from the top (0 shows the first line), clamped
    /// to the scrollable range at the last layout and rounded to a whole
    /// pixel ([`Self::settled_offset`]), as C#'s
    /// `TextEditWidget.TopLeftOffset` setter scrolls. `set_scroll_offset(0.0)`
    /// resets the view to the top.
    pub fn set_scroll_offset(&mut self, offset: f64) {
        let target = if offset.is_finite() {
            self.settled_offset(offset)
        } else {
            0.0
        };
        if target != self.vbar.offset {
            self.vbar.offset = target;
            self.publish_scroll_offset();
            crate::animation::request_draw();
        }
    }

    /// `offset` as every layout leaves the live offset: clamped to the scroll
    /// range at the last layout and rounded to a whole pixel, the rule
    /// `sync_scroll`'s `clamp_offset` and the band anchor (`band.rs`) share
    /// ([`settle_scroll_offset`]). Every site that sets the offset
    /// outside the scroll bar stores it through here: a fractional offset
    /// would be rounded by the next layout, so the view would move under a
    /// pixel on the frame after the one that showed it, with no event behind
    /// it (and an area whose raster follows the live offset would raster
    /// twice). A caller that must keep something wholly in view rounds
    /// outward first (`ensure_cursor_visible`).
    pub(crate) fn settled_offset(&self, offset: f64) -> f64 {
        settle_scroll_offset(offset, self.max_scroll_y())
    }

    /// Publish this widget's live scroll state into a shared
    /// [`TextAreaScrollInfo`] whenever it changes, so a *sibling* widget outside
    /// the editor's subtree can mirror the viewport — the Code Editor demo's
    /// line-number gutter uses it to keep numbers aligned with the scrolled,
    /// soft-wrapped text, which it otherwise cannot see. The offset is refreshed
    /// on every scroll, and the row queries read the area's rows as its last
    /// layout left them, so both are current before the next frame paints.
    pub fn with_scroll_watch(mut self, watch: Rc<RefCell<TextAreaScrollInfo>>) -> Self {
        self.scroll_watch = Some(watch);
        self.publish_scroll_offset();
        self.publish_scroll_rows();
        self
    }

    /// Number of whole visual lines that fit in the viewport — the distance
    /// PageUp/PageDown move the caret. Always at least 1 so the caret advances
    /// even in a viewport shorter than one line.
    pub(crate) fn page_lines(&self) -> usize {
        if self.cached_line_h <= 0.0 {
            return 1;
        }
        ((self.inner_height() / self.cached_line_h).floor() as usize).max(1)
    }

    fn scroll_style(&self) -> ScrollBarStyle {
        current_scroll_style()
    }
    fn scroll_visibility(&self) -> ScrollBarVisibility {
        current_scroll_visibility()
    }

    /// Mirror the current `vbar.offset` into the scroll-watch binding. Called
    /// from every site that moves the offset so a sibling widget (the
    /// line-number gutter) never paints a frame behind the text. See
    /// [`TextArea::with_scroll_watch`]. Also records the scroll place in the
    /// history handle (`history.rs`), so a rebuilt area can return to it.
    pub(super) fn publish_scroll_offset(&self) {
        if let Some(watch) = &self.scroll_watch {
            watch.borrow_mut().offset_px = self.vbar.offset;
        }
        self.save_scroll();
    }

    /// Point the scroll watch's row queries at this area's line index
    /// ([`TextAreaScrollInfo::first_row_of_line`]). Called on every re-wrap
    /// that moved the rows (the `refresh_wrap` choke point), so a watch
    /// shared with another area reads the one that wrapped last; a keystroke
    /// writes nothing else, the queries reading the index as it is.
    pub(crate) fn publish_scroll_rows(&self) {
        if let Some(watch) = &self.scroll_watch {
            watch.borrow_mut().rows = self.wrap_cache.shared_index();
        }
    }

    /// Refresh the axis with the current content height and re-clamp the offset.
    /// Called each layout after the wrap cache is rebuilt.
    pub(crate) fn sync_scroll(&mut self) {
        self.vbar.enabled = true;
        self.vbar.content = self.content_height();
        self.vbar.clamp_offset(self.inner_height());
        self.publish_scroll_offset();
    }

    /// Vertical track geometry in widget-local Y-up coords. The bar hugs the
    /// right inner edge; the track spans the padded inner height.
    fn v_scrollbar_geometry(&self) -> ScrollbarGeometry {
        ScrollbarGeometry {
            orientation: ScrollbarOrientation::Vertical,
            track_start: self.padding,
            track_end: (self.bounds.height - self.padding).max(self.padding),
            cross_end: (self.bounds.width - 2.0).max(0.0),
            hit_margin: DEFAULT_GRAB_MARGIN,
        }
    }

    /// Scroll so the caret's visual line is fully visible. Re-wraps first (the
    /// cache may be dirty after an edit) so the line index and content height
    /// are current. Called after every cursor-affecting key.
    pub(crate) fn ensure_cursor_visible(&mut self) {
        let inner_w = self.inner_width();
        self.refresh_wrap(inner_w);
        // The caret's line and those around it, wrapped for real, so its row
        // is exact (`lazy_wrap.rs`).
        self.resolve_around_caret();
        let line_h = self.cached_line_h;
        if line_h <= 0.0 {
            return;
        }
        let inner_h = self.inner_height();
        let cursor = self.edit.borrow().cursor;
        let line = self.line_for_cursor(cursor);
        // Line `i` occupies content-space [i·h, (i+1)·h], measured downward from
        // the content top. The visible window is [offset, offset + inner_h].
        let top = line as f64 * line_h;
        let bottom = top + line_h;
        // The offset lands on a whole pixel, as `sync_scroll`'s clamp leaves it
        // in every layout: a fractional one here would be rounded by the next
        // layout, scrolling (and, without a band, re-rastering) once more on
        // the frame after the key with no event behind it. Outward rounding
        // keeps the caret's line wholly in view.
        let mut off = self.vbar.offset;
        if top < off {
            off = top.floor(); // caret above the window → scroll up to its line
        } else if bottom > off + inner_h {
            off = (bottom - inner_h).ceil(); // caret below → scroll down just enough
        }
        self.vbar.offset = self.settled_offset(off);
        self.publish_scroll_offset();
        self.scroll_caret_into_view_sideways();
    }

    /// Wheel handler. Positive `delta_y` means "see content above" (decrease
    /// offset), matching the [`Event::MouseWheel`](crate::event::Event) sign
    /// convention. Returns `true` when the offset actually moved.
    pub(crate) fn scroll_by_wheel(&mut self, delta_y: f64) -> bool {
        if self.max_scroll_y() <= 0.0 {
            return false;
        }
        // Windows convention: one wheel notch scrolls 3 lines. `delta_y` arrives
        // in line-units (1.0 == one notch; the platform adapter pre-scales
        // trackpad pixel deltas into fractional line-units), so scaling by
        // 3 * line-height gives a crisp 3-line notch while keeping pixel-precise
        // trackpad panning smooth. This is more content-aware than ScrollView's
        // flat 40 px/line, which felt slow for the editors' larger line pitch.
        let line_h = if self.cached_line_h > 0.0 {
            self.cached_line_h
        } else {
            self.line_advance()
        };
        let moved = self
            .vbar
            .scroll_by(-delta_y * 3.0 * line_h, self.inner_height());
        self.publish_scroll_offset();
        moved
    }

    /// Begin a thumb drag if `pos` is on the thumb. Returns `true` when a drag
    /// started (caller must then suppress text selection).
    pub(crate) fn scrollbar_begin_drag(&mut self, pos: Point) -> bool {
        if self.max_scroll_y() <= 0.0 {
            return false;
        }
        let geom = self.v_scrollbar_geometry();
        self.vbar
            .begin_drag(pos, self.inner_height(), self.scroll_style(), geom)
    }

    /// Route a `MouseMove` through the bar: continue an in-progress drag, or
    /// update hover state.
    pub(crate) fn scrollbar_on_mouse_move(&mut self, pos: Point) -> ScrollMove {
        let geom = self.v_scrollbar_geometry();
        let vp = self.inner_height();
        let style = self.scroll_style();
        if self.vbar.dragging {
            let moved = self.vbar.drag_to(pos, vp, style, geom);
            self.publish_scroll_offset();
            ScrollMove::Dragging(moved)
        } else {
            ScrollMove::Hover(self.vbar.update_hover(pos, vp, style, geom))
        }
    }

    /// End any thumb drag. Returns `true` if a drag was in progress.
    pub(crate) fn scrollbar_end_drag(&mut self) -> bool {
        let was = self.vbar.dragging;
        self.vbar.dragging = false;
        was
    }

    /// Paint the vertical bar (thumb + track) using the global scroll style, so
    /// it looks identical to `ScrollView`'s bars.
    pub(crate) fn paint_scrollbar(&mut self, ctx: &mut dyn DrawCtx) {
        let vp = self.inner_height();
        let style = self.scroll_style();
        let vis = self.scroll_visibility();
        let geom = self.v_scrollbar_geometry();
        if let Some(bar) = self.vbar.prepare_paint(vp, style, vis, geom) {
            paint_prepared_scrollbar(ctx, bar);
        }
    }

    /// `true` while the bar has a running hover/visibility animation, so the
    /// widget keeps requesting frames until it settles.
    pub(crate) fn scrollbar_animating(&self) -> bool {
        self.vbar.animation_active()
    }

    /// [`Widget::scroll_rect_into_view`] for the text: the visible band is
    /// the padded inner rect, and raising `vbar.offset` raises the lines.
    /// The offset lands on a whole pixel ([`Self::settled_offset`]), rounded
    /// outward (down when scrolling up, up when scrolling down) so the rect
    /// stays wholly in view.
    pub(crate) fn scroll_local_rect_into_view(&mut self, rect: Rect) -> bool {
        let top = self.bounds.height - self.padding;
        let bottom = self.padding;
        let offset =
            crate::widgets::scrollbar::minimum_scroll_to_show(self.vbar.offset, bottom, top, rect);
        let outward = if offset < self.vbar.offset {
            offset.floor()
        } else {
            offset.ceil()
        };
        let target = self.settled_offset(outward);
        if target != self.vbar.offset {
            self.vbar.offset = target;
            self.publish_scroll_offset();
            crate::animation::request_draw();
        }
        true
    }
}
