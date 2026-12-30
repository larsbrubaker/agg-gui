//! Where the cells of a grid are on screen, for one frame.
//!
//! A [`GridView`] is made when it is needed, from the sizes of the lines
//! (`lines.rs`) and what the widget keeps: scroll, zoom, frozen counts. Rows
//! and columns follow the same rules, so the work is done per axis (`Axis`)
//! and `GridView` pairs the two up.
//!
//! Positions are logical pixels from the grid's top left, Y down.

use std::ops::Range;

use super::lines::{lines_between, LineSizes};
use crate::geometry::Point;

/// A rectangle with Y down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Area {
    pub fn new(left: f64, top: f64, right: f64, bottom: f64) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub fn width(&self) -> f64 {
        self.right - self.left
    }

    pub fn height(&self) -> f64 {
        self.bottom - self.top
    }

    pub fn is_empty(&self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }

    /// The right and bottom edges are outside.
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.left && p.x < self.right && p.y >= self.top && p.y < self.bottom
    }

    pub fn intersect(&self, other: &Area) -> Area {
        Area::new(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        )
    }
}

/// A cell, by row and column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CellPos {
    pub row: usize,
    pub col: usize,
}

impl CellPos {
    pub fn new(row: usize, col: usize) -> Self {
        Self { row, col }
    }
}

/// A block of cells: `first` is its top left and `last` its bottom right,
/// both part of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CellRange {
    pub first: CellPos,
    pub last: CellPos,
}

impl CellRange {
    /// The block with `a` and `b` at opposite corners.
    pub fn new(a: CellPos, b: CellPos) -> Self {
        Self {
            first: CellPos::new(a.row.min(b.row), a.col.min(b.col)),
            last: CellPos::new(a.row.max(b.row), a.col.max(b.col)),
        }
    }
}

impl From<CellPos> for CellRange {
    fn from(cell: CellPos) -> Self {
        Self {
            first: cell,
            last: cell,
        }
    }
}

/// What a position is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum GridHit {
    /// Where the two headers meet.
    Corner,
    /// The header beside this row.
    RowHeader(usize),
    /// The header above this column.
    ColHeader(usize),
    Cell(CellPos),
}

/// A part of the grid that scrolls as one: the lines with any part in view,
/// and where they are drawn. Zero-size lines may be among `rows` and `cols`;
/// [`GridView::row_spans`] and [`GridView::col_spans`] pass over them.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Pane {
    pub rows: Range<usize>,
    pub cols: Range<usize>,
    pub clip: Area,
}

/// One frame's view of a grid.
///
/// Line edges are rounded to whole device pixels, so neighbours meet without
/// a gap or a blurred line, and a position is on the line painted there. With
/// [space between lines](LineSizes::space_before) a position in it is on no
/// line, and what shows there is the app's to paint.
#[derive(Debug)]
#[non_exhaustive]
pub struct GridView<'a, R: LineSizes + ?Sized, C: LineSizes + ?Sized> {
    pub rows: &'a R,
    pub cols: &'a C,
    pub width: f64,
    pub height: f64,
    /// Width of the header beside the rows.
    pub header_w: f64,
    /// Height of the header above the columns.
    pub header_h: f64,
    /// Rows at the top that do not scroll.
    pub frozen_rows: usize,
    /// Columns at the left, or the right when mirrored, that do not scroll.
    pub frozen_cols: usize,
    /// Distance scrolled along the columns and down in screen pixels, 0 or more. Give it
    /// in whole device pixels, or the scrolled edges fall between pixels.
    pub scroll: (f64, f64),
    /// Screen pixels for each unit of line size; above 0.
    pub zoom: f64,
    /// Device pixels per logical pixel; above 0.
    pub scale: f64,
    /// Columns run from right to left, as in a sheet of Hebrew or Arabic: the
    /// first one is at the right, with the row headers beside it, and
    /// scrolling goes to the left. What this view gives is where things are on
    /// screen, turned over already, so an [`Area`]'s `left` is still its left.
    /// `scroll` still grows away from the first column, and `header_w` and
    /// `frozen_cols` still count from the side the columns start at.
    pub mirrored: bool,
}

impl<'a, R: LineSizes + ?Sized, C: LineSizes + ?Sized> GridView<'a, R, C> {
    /// A view `width` x `height` with no headers, nothing frozen, not
    /// scrolled, at zoom and scale 1. Set the fields for the rest.
    pub fn new(rows: &'a R, cols: &'a C, width: f64, height: f64) -> Self {
        Self {
            rows,
            cols,
            width,
            height,
            header_w: 0.0,
            header_h: 0.0,
            frozen_rows: 0,
            frozen_cols: 0,
            scroll: (0.0, 0.0),
            zoom: 1.0,
            scale: 1.0,
            mirrored: false,
        }
    }

    /// Where the columns of a mirrored view start: the right edge, on a whole
    /// device pixel so that theirs are too. `None` for one that is not.
    fn start_edge(&self) -> Option<f64> {
        self.mirrored
            .then(|| (self.width * self.scale).round() / self.scale)
    }

    /// From along the columns to on the screen.
    fn turned(&self, span: (f64, f64)) -> (f64, f64) {
        turned(self.start_edge(), span)
    }

    /// A position on the screen as one along the columns.
    fn along(&self, x: f64) -> f64 {
        let Some(edge) = self.start_edge() else {
            return x;
        };
        // An edge on screen belongs to what is painted right of it, which
        // here is the column before. Far less than a pixel, and more than
        // `Axis::settled` takes for an error of rounding.
        (edge - x - 1e-4 / self.scale).max(0.0)
    }

    fn row_axis(&self) -> Axis<'a, R> {
        Axis {
            lines: self.rows,
            header: self.header_h,
            extent: self.height,
            frozen: self.frozen_rows.min(self.rows.count()),
            scroll: self.scroll.1,
            zoom: self.zoom,
            scale: self.scale,
        }
    }

    fn col_axis(&self) -> Axis<'a, C> {
        Axis {
            lines: self.cols,
            header: self.header_w,
            extent: self.width,
            frozen: self.frozen_cols.min(self.cols.count()),
            scroll: self.scroll.0,
            zoom: self.zoom,
            scale: self.scale,
        }
    }

    /// Height of the frozen rows.
    pub fn frozen_h(&self) -> f64 {
        self.row_axis().frozen_len()
    }

    /// Width of the frozen columns.
    pub fn frozen_w(&self) -> f64 {
        self.col_axis().frozen_len()
    }

    /// The area that holds cells: all but the headers.
    pub fn cells(&self) -> Area {
        let (left, right) = self.turned((self.header_w, self.width));
        Area::new(left, self.header_h, right, self.height)
    }

    /// The part of [`cells`](Self::cells) that scrolls. Empty, with its edges
    /// crossed, when the frozen part takes all the room.
    pub fn scrolled(&self) -> Area {
        let (left, right) = self.turned((self.col_axis().scrolled_from(), self.width));
        Area::new(left, self.row_axis().scrolled_from(), right, self.height)
    }

    /// Top and bottom of `row`, in view or not.
    pub fn row_span(&self, row: usize) -> (f64, f64) {
        self.row_axis().span(row, row)
    }

    /// Left and right of `col`, in view or not.
    pub fn col_span(&self, col: usize) -> (f64, f64) {
        self.turned(self.col_axis().span(col, col))
    }

    /// Where `cell` is, in view or not.
    pub fn cell(&self, cell: CellPos) -> Area {
        self.range(cell.into())
    }

    /// Where `range` is, from the start of its first cell to the end of its
    /// last. For a range that is partly frozen these can be out of order,
    /// since its scrolled part may be under the frozen one.
    pub fn range(&self, range: CellRange) -> Area {
        let (left, right) = self.turned(self.col_axis().span(range.first.col, range.last.col));
        let (top, bottom) = self.row_axis().span(range.first.row, range.last.row);
        Area::new(left, top, right, bottom)
    }

    /// Top and bottom of each row of `rows` that has a size, as
    /// [`row_span`](Self::row_span) gives them. For the rows of a [`Pane`]:
    /// all of them frozen, or none.
    pub fn row_spans(
        &self,
        rows: Range<usize>,
    ) -> impl Iterator<Item = (usize, f64, f64)> + use<'a, R, C> {
        self.row_axis().spans(rows)
    }

    /// [`row_spans`](Self::row_spans) for columns: left and right. They come
    /// in the order they count, so from right to left when mirrored.
    pub fn col_spans(
        &self,
        cols: Range<usize>,
    ) -> impl Iterator<Item = (usize, f64, f64)> + use<'a, R, C> {
        let edge = self.start_edge();
        self.col_axis().spans(cols).map(move |(col, from, to)| {
            let (left, right) = turned(edge, (from, to));
            (col, left, right)
        })
    }

    /// What `p` is on; `None` outside the grid and past its last line.
    pub fn hit(&self, p: Point) -> Option<GridHit> {
        if !Area::new(0.0, 0.0, self.width, self.height).contains(p) {
            return None;
        }
        let x = self.along(p.x);
        match (x < self.header_w, p.y < self.header_h) {
            (true, true) => Some(GridHit::Corner),
            (true, false) => self.row_axis().at(p.y).map(GridHit::RowHeader),
            (false, true) => self.col_axis().at(x).map(GridHit::ColHeader),
            (false, false) => Some(GridHit::Cell(CellPos::new(
                self.row_axis().at(p.y)?,
                self.col_axis().at(x)?,
            ))),
        }
    }

    /// The cell at `p`, or the nearest: over a header the first one beside
    /// it, past the last line the last. `None` only when there are no cells.
    pub fn nearest_cell(&self, p: Point) -> Option<CellPos> {
        Some(CellPos::new(self.nearest_row(p.y)?, self.nearest_col(p.x)?))
    }

    /// The row at `y`, or the nearest, as [`nearest_cell`](Self::nearest_cell)
    /// has it. For a drag along the row headers, which needs no column.
    pub fn nearest_row(&self, y: f64) -> Option<usize> {
        self.row_axis().nearest(y)
    }

    /// [`nearest_row`](Self::nearest_row) for the column at `x`.
    pub fn nearest_col(&self, x: f64) -> Option<usize> {
        self.col_axis().nearest(self.along(x))
    }

    /// The rows in view, for drawing their header: each part of the grid that
    /// scrolls as one, with its top and bottom. The scrolled rows are first
    /// and the frozen ones last. Unlike [`panes`](Self::panes), this has the
    /// rows also when no column has a size.
    pub fn row_bands(&self) -> impl Iterator<Item = (Range<usize>, f64, f64)> {
        self.row_axis().bands().into_iter().flatten()
    }

    /// [`row_bands`](Self::row_bands) for columns: left and right.
    pub fn col_bands(&self) -> impl Iterator<Item = (Range<usize>, f64, f64)> {
        let edge = self.start_edge();
        let bands = self.col_axis().bands().into_iter().flatten();
        bands.map(move |(cols, from, to)| {
            let (left, right) = turned(edge, (from, to));
            (cols, left, right)
        })
    }

    /// The parts of the grid with anything to draw, at most four. The
    /// scrolled part is first and the one frozen both ways last.
    pub fn panes(&self) -> Vec<Pane> {
        let cols: Vec<Band> = self.col_bands().collect();
        let mut panes = Vec::new();
        for (rows, top, bottom) in self.row_axis().bands().into_iter().flatten() {
            for (cols, left, right) in &cols {
                panes.push(Pane {
                    rows: rows.clone(),
                    cols: cols.clone(),
                    clip: Area::new(*left, top, *right, bottom),
                });
            }
        }
        panes
    }

    /// The scroll position that shows all of `range`, or its start when it
    /// does not fit, moving as little as possible. A range that starts in a
    /// frozen line is taken as in view that way. Scrolled back to, it comes
    /// with the space before it, as far as there is room for that, so that the
    /// margin over a first line can be got back to. In whole device pixels, and
    /// no further than [`max_scroll`](Self::max_scroll).
    pub fn scroll_to(&self, range: CellRange) -> (f64, f64) {
        (
            self.col_axis().scroll_to(range.first.col, range.last.col),
            self.row_axis().scroll_to(range.first.row, range.last.row),
        )
    }

    /// The furthest the grid scrolls: with its last line against the far
    /// edge, or less than a device pixel inside it when that edge is not on
    /// one.
    pub fn max_scroll(&self) -> (f64, f64) {
        (self.col_axis().max_scroll(), self.row_axis().max_scroll())
    }
}

/// A span along the columns, on the screen. `start` is where the columns of a
/// mirrored view start.
fn turned(start: Option<f64>, (from, to): (f64, f64)) -> (f64, f64) {
    match start {
        Some(edge) => (edge - to, edge - from),
        None => (from, to),
    }
}

/// Lines in view and where they are drawn, from and to.
type Band = (Range<usize>, f64, f64);

/// One axis of a view. "Content" positions are screen pixels from the start
/// of the first line, not scrolled.
struct Axis<'a, L: ?Sized> {
    lines: &'a L,
    header: f64,
    extent: f64,
    /// No more than there are lines.
    frozen: usize,
    scroll: f64,
    zoom: f64,
    scale: f64,
}

impl<'a, L: LineSizes + ?Sized> Axis<'a, L> {
    /// A position along the lines, zoomed and on a whole device pixel.
    fn snapped(&self, start: f64) -> f64 {
        (start * self.zoom * self.scale).round() / self.scale
    }

    /// Content position of the start of `line`.
    fn edge(&self, line: usize) -> f64 {
        self.snapped(self.lines.start(line))
    }

    /// Content position where the line before `line` ends, and the space
    /// before `line` begins.
    fn end_before(&self, line: usize) -> f64 {
        self.snapped(self.lines.start(line) - self.lines.space_before(line))
    }

    fn frozen_len(&self) -> f64 {
        self.end_before(self.frozen)
    }

    fn scrolled_from(&self) -> f64 {
        self.header + self.frozen_len()
    }

    /// From content to screen, for lines on the same side of the frozen edge
    /// as `line`. The end of the last frozen line is not where the next,
    /// scrolled, one starts, so an edge depends on the line it belongs to.
    fn offset(&self, line: usize) -> f64 {
        if line < self.frozen {
            self.header
        } else {
            self.header - self.scroll
        }
    }

    fn span(&self, first: usize, last: usize) -> (f64, f64) {
        (
            self.edge(first) + self.offset(first),
            self.end_before(last.saturating_add(1)) + self.offset(last),
        )
    }

    fn spans(&self, range: Range<usize>) -> impl Iterator<Item = (usize, f64, f64)> + use<'a, L> {
        let axis = Axis { ..*self };
        let offset = self.offset(range.start);
        let mut next = lines_between(self.lines, range.clone()).next();
        std::iter::from_fn(move || {
            let span = next.filter(|s| s.line < range.end)?;
            next = axis.lines.span_after(span);
            // The next line's start rather than `span.end()`, which can add
            // up differently in the last digit and round to another pixel.
            let end = next.map_or_else(
                || {
                    let end = axis.lines.count();
                    axis.lines.start(end) - axis.lines.space_before(end)
                },
                |n| n.start - axis.lines.space_before(n.line),
            );
            Some((
                span.line,
                axis.snapped(span.start) + offset,
                axis.snapped(end) + offset,
            ))
        })
    }

    /// `pos`, on the pixel edge it is meant to be on when only the last
    /// digits say otherwise: at a scale like 1.5 a pointer on a device pixel
    /// comes in slightly off the edge computed here.
    fn settled(&self, pos: f64) -> f64 {
        let pixel = (pos * self.scale).round();
        if (pos * self.scale - pixel).abs() < 1e-6 {
            pixel / self.scale
        } else {
            pos
        }
    }

    /// The line painted at a content position, or after the space there.
    fn line_at(&self, pos: f64) -> Option<usize> {
        let pos = self.settled(pos);
        if pos.is_nan() || pos < 0.0 {
            return None;
        }
        let found = self.lines.at(pos / self.zoom);
        let mut line = found.or_else(|| self.last())?;
        // Edges are painted up to half a device pixel from where they are, so
        // the line painted here may be a neighbour.
        while pos >= self.end_before(line + 1) {
            line = self.lines.next_sized(line + 1)?;
        }
        while pos < self.end_before(line) {
            line = self.lines.prev_sized(line.checked_sub(1)?)?;
        }
        Some(line)
    }

    fn last(&self) -> Option<usize> {
        self.lines.prev_sized(self.lines.count().checked_sub(1)?)
    }

    fn to_content(&self, pos: f64) -> f64 {
        let pos = self.settled(pos - self.header);
        if pos < self.frozen_len() {
            pos
        } else {
            pos + self.scroll
        }
    }

    /// The line painted at a screen position; `None` in the space between two.
    fn at(&self, pos: f64) -> Option<usize> {
        let pos = self.to_content(pos);
        let line = self.line_at(pos)?;
        (self.settled(pos) >= self.edge(line)).then_some(line)
    }

    fn nearest(&self, pos: f64) -> Option<usize> {
        // Settled again: adding the scroll can leave it just short of an edge.
        let pos = self.settled(self.to_content(pos.max(self.header)));
        let Some(line) = self.line_at(pos) else {
            return self.last();
        };
        // In the space between two, the one whose edge is nearer.
        let before = line
            .checked_sub(1)
            .and_then(|l| self.lines.prev_sized(l))
            .filter(|_| pos < self.edge(line));
        match before {
            Some(before) if pos - self.end_before(line) < self.edge(line) - pos => Some(before),
            _ => Some(line),
        }
    }

    /// The scrolled lines, then the frozen ones.
    fn bands(&self) -> [Option<Band>; 2] {
        let edge = self.scrolled_from();
        let band = |from: f64, to: f64, scroll: f64| {
            let offset = scroll - self.header;
            let lines = self.lines_in_view(from + offset, to + offset)?;
            Some((lines, from, to))
        };
        [
            band(edge, self.extent, self.scroll),
            band(self.header, edge.min(self.extent), 0.0),
        ]
    }

    /// The lines painted in a span of content.
    fn lines_in_view(&self, from: f64, to: f64) -> Option<Range<usize>> {
        if from >= to {
            return None;
        }
        let to = self.settled(to);
        let first = self.line_at(from)?;
        let mut last = self.line_at(to).or_else(|| self.last())?;
        // More than one line can start on the far edge, all but one of them
        // too thin for a pixel.
        while self.edge(last) >= to {
            last = self.lines.prev_sized(last.checked_sub(1)?)?;
        }
        // Only the space before a line is in view.
        if last < first {
            return None;
        }
        Some(first..last + 1)
    }

    /// The nearest whole device pixel at or after `pos`.
    fn pixel_after(&self, pos: f64) -> f64 {
        (self.settled(pos) * self.scale - 1e-6).ceil() / self.scale
    }

    /// The least scroll at which content up to `end` is in view.
    fn scroll_for_end(&self, end: f64) -> f64 {
        self.pixel_after(end + self.header - self.extent)
    }

    fn scroll_to(&self, first: usize, last: usize) -> f64 {
        let mut scroll = (self.scroll * self.scale).round() / self.scale;
        if first >= self.frozen {
            let end = self.scroll_for_end(self.end_before(last.saturating_add(1)));
            let start = self.edge(first) - self.frozen_len();
            scroll = if scroll > start {
                start.min(end.max(self.end_before(first) - self.frozen_len()))
            } else {
                // Its end in view, unless that takes its start out.
                scroll.max(end).min(start)
            };
        }
        self.settled(scroll).clamp(0.0, self.max_scroll())
    }

    fn max_scroll(&self) -> f64 {
        let end = self.edge(self.lines.count());
        // No further than the first scrolled line past the frozen ones, when
        // those leave no room at all.
        let furthest = end - self.frozen_len();
        self.settled(self.scroll_for_end(end).min(furthest))
            .max(0.0)
    }
}
