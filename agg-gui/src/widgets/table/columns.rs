//! Where a [`Table`](super::Table)'s columns are painted, in one place.
//!
//! [`Columns`] is made from the column widths, the frozen count, the sideways
//! offset and the view's width whenever it is needed ([`TableState::columns`]).
//! The header (`header.rs`), the body (`body.rs`) and resizing (`resize.rs`)
//! paint and hit-test through it, and a screen reader is told the places it
//! gives (`access.rs`), so they cannot disagree. Which column is at
//! a position is [`crate::grid`]'s answer.
//!
//! Two spaces are used. *View* x starts at the table's left edge. *Content* x
//! starts at the left edge of the first column as if nothing were frozen: the
//! body's own space, and the one painters are given their rects in. A frozen
//! column is painted at a fixed view x, so its content x follows the offset.
//!
//! In a table with frozen columns, column edges and the offset are put on
//! whole device pixels. The body is snapped to one by itself, the header is
//! not, and between them a frozen column would shift by a pixel as the table
//! scrolls. [`TableState::paint_scrolled_from`] is what both paint from.

use super::config::RESIZE_HIT_HALF;
use super::state::TableState;
use super::TableBuilder;
use crate::draw_ctx::DrawCtx;
use crate::grid::LineSizes;
use crate::widgets::scrollbar::settle_scroll_offset;

/// The least width of the view that frozen columns must leave for the others.
/// With less, nothing is frozen.
pub(super) const MIN_SCROLLED_VIEW: f64 = 48.0;

/// Backends widen a clip to whole pixels, so one that lands a rounding error
/// past an edge would let a pixel of the neighbour through. Far below a pixel.
const SLACK: f64 = 1e-6;

impl TableBuilder {
    /// Keep the first `count` columns at the left edge, in the header and the
    /// rows, while the others scroll sideways under them. A `count` above the
    /// number of columns means all of them. The default is 0.
    ///
    /// While the frozen columns would leave less than 48 pixels of the view
    /// for the others, nothing is frozen and all columns scroll, so that every
    /// one can be reached. They are frozen again once there is room. While a
    /// column's edge is dragged this stays as it is, until the release.
    ///
    /// [`CellInfo::rect`](super::CellInfo::rect) and
    /// [`HeaderInfo::rect`](super::HeaderInfo::rect) say where a cell is
    /// painted, frozen or not. In a table with frozen columns they start and
    /// end on whole device pixels. They are the whole cell's: of a cell partly
    /// under the frozen columns only the rest shows, whatever its painter
    /// draws, and one wholly under them is not painted.
    pub fn frozen_columns(mut self, count: usize) -> Self {
        self.state.frozen_columns = count;
        self
    }
}

/// One column to paint. All are content x.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ColumnCell {
    pub(super) col: usize,
    pub(super) x: f64,
    pub(super) width: f64,
    /// The part not under the frozen columns.
    pub(super) clip_x: f64,
    pub(super) clip_width: f64,
}

/// The line at a column's right edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ColumnEdge {
    pub(super) col: usize,
    /// Content x.
    pub(super) x: f64,
}

/// The columns of one frame; see the module's header.
#[derive(Debug)]
pub(super) struct Columns {
    widths: Vec<f64>,
    /// How many are frozen now.
    frozen: usize,
    /// The view x where the frozen columns end.
    frozen_w: f64,
    /// The scroll view's offset.
    scroll: f64,
    /// The offset the columns are painted at.
    offset: f64,
    /// Whether the table asks for frozen columns, frozen now or not.
    on_pixels: bool,
}

impl Columns {
    /// `asked` is the count the app gave and `scale` the device pixels per
    /// unit. `held` overrides the rule about room; see `resize.rs`.
    fn new(
        widths: &[f64],
        asked: usize,
        scroll: f64,
        view_w: f64,
        scale: f64,
        held: Option<usize>,
    ) -> Self {
        if asked == 0 {
            return Self {
                widths: widths.to_vec(),
                frozen: 0,
                frozen_w: 0.0,
                scroll,
                offset: scroll,
                on_pixels: false,
            };
        }
        let on_pixel = |x: f64| (x * scale).round() / scale;
        let mut edges = vec![0.0];
        let mut end = 0.0;
        edges.extend(widths.iter().map(|w| {
            end += w.max(0.0);
            on_pixel(end)
        }));
        // With all of them frozen there is nothing to scroll under them: they
        // stay put while they fit, and must scroll when they do not.
        let room = view_w - widths.start(asked);
        let fits = asked < widths.len() && room >= MIN_SCROLLED_VIEW;
        let frozen = held.unwrap_or(if fits { asked } else { 0 });
        Self {
            widths: edges.windows(2).map(|e| e[1] - e[0]).collect(),
            frozen,
            frozen_w: edges[frozen.min(widths.len())],
            scroll,
            offset: on_pixel(scroll),
            on_pixels: true,
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.widths.is_empty()
    }

    /// All columns together.
    pub(super) fn total(&self) -> f64 {
        self.widths.iter().sum()
    }

    pub(super) fn frozen(&self) -> usize {
        self.frozen
    }

    /// The width of the view the frozen columns take.
    pub(super) fn frozen_width(&self) -> f64 {
        self.frozen_w
    }

    /// The offset the columns are painted at.
    pub(super) fn offset(&self) -> f64 {
        self.offset
    }

    /// Whether columns are under the frozen ones.
    pub(super) fn covers_some(&self) -> bool {
        self.frozen > 0 && self.offset > 0.0
    }

    /// Where the frozen columns end, in content x.
    pub(super) fn frozen_edge(&self) -> f64 {
        self.offset + self.frozen_w
    }

    /// Each column with its painted left edge.
    fn placed(&self) -> impl Iterator<Item = (usize, f64, f64)> + '_ {
        let mut start = 0.0;
        self.widths.iter().enumerate().map(move |(col, &width)| {
            let x = if col < self.frozen {
                start + self.offset
            } else {
                start
            };
            start += width;
            (col, x, width)
        })
    }

    /// Whether a scrolled column's edge at `x` is under the frozen columns.
    fn covered(&self, x: f64) -> bool {
        self.frozen > 0 && x <= self.frozen_edge() + SLACK
    }

    /// The columns to paint, from the first: all but those wholly under the
    /// frozen ones.
    pub(super) fn cells(&self) -> impl Iterator<Item = ColumnCell> + '_ {
        self.placed().filter_map(|(col, x, width)| {
            let scrolled = col >= self.frozen;
            if scrolled && self.covered(x + width) {
                return None;
            }
            let (mut from, mut to) = (x, x + width);
            if self.on_pixels {
                if scrolled && self.frozen > 0 {
                    from = from.max(self.frozen_edge());
                }
                from += SLACK;
                to -= SLACK;
            }
            Some(ColumnCell {
                col,
                x,
                width,
                clip_x: from,
                clip_width: if self.on_pixels {
                    (to - from).max(0.0)
                } else {
                    width
                },
            })
        })
    }

    /// Every column's left end and width in the view, from the first. Of one
    /// partly under the frozen columns it is the part that shows. One wholly
    /// under them is put as far left of the view as it is scrolled past them,
    /// so that, like everything scrolled out of sight, it is outside.
    pub(super) fn in_view(&self) -> impl Iterator<Item = (f64, f64)> + '_ {
        self.placed().map(|(col, x, width)| {
            let (from, to) = (x - self.offset, x + width - self.offset);
            if col < self.frozen || self.frozen == 0 {
                (from, width)
            } else if self.covered(x + width) {
                (from - self.frozen_w, width)
            } else {
                let from = from.max(self.frozen_w);
                (from, to - from)
            }
        })
    }

    /// The offset nearest to the present one that shows `col` between the
    /// frozen columns and the end of a view `view` wide, or its left end when
    /// it is wider than that.
    pub(super) fn offset_showing(&self, col: usize, view: f64) -> f64 {
        if col < self.frozen || col >= self.widths.len() {
            return self.scroll;
        }
        let (start, width) = (self.widths[..].start(col), self.widths[col]);
        let to_start = (start - self.frozen_w).floor();
        let to_end = (start + width - view).ceil().min(to_start);
        let max = settle_scroll_offset(f64::INFINITY, self.total() - view);
        self.scroll.min(to_start).max(to_end).clamp(0.0, max)
    }

    /// The edges between columns that are in the open: all but the last
    /// column's and those under the frozen columns.
    pub(super) fn edges(&self) -> impl Iterator<Item = ColumnEdge> + '_ {
        self.placed()
            .take(self.widths.len().saturating_sub(1))
            .map(|(col, x, width)| ColumnEdge { col, x: x + width })
            .filter(|edge| edge.col < self.frozen || !self.covered(edge.x))
    }

    /// Whether `edge` is where the frozen columns end.
    pub(super) fn is_frozen_edge(&self, edge: ColumnEdge) -> bool {
        edge.col + 1 == self.frozen
    }

    /// The painted content x of a pointer at `x`, which goes by the scroll
    /// view's offset.
    fn painted_x(&self, x: f64) -> f64 {
        if self.on_pixels {
            x - self.scroll + self.offset + SLACK
        } else {
            x
        }
    }

    /// The column painted at the pointer's content x, and how far into it the
    /// pointer is.
    pub(super) fn hit(&self, x: f64) -> Option<(usize, f64)> {
        let x = self.painted_x(x);
        let frozen = self.frozen > 0 && x < self.frozen_edge();
        let shift = if frozen { self.offset } else { 0.0 };
        let span = self.widths[..].span_at(x - shift)?;
        Some((span.line, x - shift - span.start))
    }

    /// The column in the middle of what a view `view` wide shows of a row; the
    /// first when nothing shows.
    pub(super) fn in_the_middle(&self, view: f64) -> usize {
        let shown = (self.total() - self.offset).clamp(0.0, view);
        self.hit(self.scroll + shown / 2.0)
            .map_or(0, |(col, _)| col)
    }

    /// The column whose edge the pointer can grab at its content x, among
    /// those `resizable`. A scrolled edge is grabbed from its own side of the
    /// frozen columns only.
    pub(super) fn grab(&self, x: f64, resizable: impl Fn(usize) -> bool) -> Option<usize> {
        let x = self.painted_x(x);
        let near = |edge: &ColumnEdge| {
            (x - edge.x).abs() <= RESIZE_HIT_HALF + if self.on_pixels { SLACK } else { 0.0 }
        };
        let first = |frozen: bool| {
            self.edges()
                .filter(|e| (e.col < self.frozen) == frozen && resizable(e.col))
                .find(near)
        };
        let over_frozen = self.frozen > 0 && x < self.frozen_edge();
        let scrolled = if over_frozen { None } else { first(false) };
        match (first(true), scrolled) {
            (Some(f), Some(s)) if (x - s.x).abs() < (x - f.x).abs() => Some(s.col),
            (Some(f), _) => Some(f.col),
            (None, s) => s.map(|s| s.col),
        }
    }

    /// The pointer's place in the space `col` keeps still in: view x for a
    /// frozen column, content x for a scrolled one. Dragging the column's edge
    /// goes by how far this moves.
    pub(super) fn along(&self, col: usize, x: f64) -> f64 {
        if col < self.frozen {
            x - self.scroll
        } else {
            x
        }
    }
}

impl TableState {
    /// The columns as they are painted now.
    pub(super) fn columns(&self) -> Columns {
        Columns::new(
            &self.widths.borrow(),
            self.frozen_columns,
            self.h_offset.get(),
            self.viewport_cell.get().width,
            self.paint_scale.get(),
            self.drag.get().map(|drag| drag.frozen),
        )
    }

    /// Note the scale `ctx` paints at, for the columns of this frame and of
    /// the events until the next.
    pub(super) fn note_paint_scale(&self, ctx: &dyn DrawCtx) {
        let t = ctx.transform();
        let upright = t.shx == 0.0 && t.shy == 0.0 && t.sx > 0.0;
        self.paint_scale.set(if upright { t.sx } else { 1.0 });
    }

    /// Note where the header has put the content's left edge on the device,
    /// for [`paint_scrolled_from`](Self::paint_scrolled_from).
    pub(super) fn note_scrolled_from(&self, ctx: &dyn DrawCtx) {
        self.scrolled_from.set(ctx.transform().tx);
    }

    /// Move `ctx`, at the body's origin, to where the header has the content's
    /// left edge: less than two device pixels away.
    pub(super) fn paint_scrolled_from(&self, ctx: &mut dyn DrawCtx) {
        let t = ctx.transform();
        if self.frozen_columns > 0 && t.shx == 0.0 && t.shy == 0.0 && t.sx > 0.0 {
            ctx.translate((self.scrolled_from.get() - t.tx) / t.sx, 0.0);
        }
    }
}
