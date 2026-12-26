//! Where a key moves a cell cursor.
//!
//! The widget decides which key is which [`Motion`] (Home may go to the start
//! of the row or to the first row), keeps the cursor, and shows the new cell
//! with [`GridView::scroll_to`](super::GridView::scroll_to) or its own
//! scrolling.

use super::lines::LineSizes;
use super::view::CellPos;

/// A step of a cell cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Motion {
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    /// The first column of the row (Home in a spreadsheet).
    RowStart,
    /// The last column of the row.
    RowEnd,
    /// The first row, in the same column (Home in a list).
    FirstRow,
    /// The last row, in the same column.
    LastRow,
}

/// The cell `motion` leads to from `from`. It stops at the first and last
/// line and passes over zero-size ones. `from` may itself be hidden or past
/// the end (rows went away since); the result never is. `None` when no cell
/// has a size.
///
/// A page is `page_height` along the rows, in the units of
/// [`LineSizes::size`]: the height of the view that scrolls, divided by the
/// zoom. It is at least one row, so a row taller than the view is no trap.
pub fn move_cell<R, C>(
    from: CellPos,
    motion: Motion,
    rows: &R,
    cols: &C,
    page_height: f64,
) -> Option<CellPos>
where
    R: LineSizes + ?Sized,
    C: LineSizes + ?Sized,
{
    let CellPos { row, col } = from;
    let (row, col) = match motion {
        Motion::Up => (before(rows, row), Some(col)),
        Motion::Down => (after(rows, row), Some(col)),
        Motion::Left => (Some(row), before(cols, col)),
        Motion::Right => (Some(row), after(cols, col)),
        Motion::PageUp => {
            let target = rows.at((rows.start(row) - page_height).max(0.0));
            // The nearer of the two for a row taller than the page.
            (target.min(before(rows, row)), Some(col))
        }
        Motion::PageDown => {
            let target = rows
                .at(rows.start(row) + page_height)
                .or_else(|| last(rows));
            (target.max(after(rows, row)), Some(col))
        }
        Motion::RowStart => (Some(row), Some(0)),
        Motion::RowEnd => (Some(row), last(cols)),
        Motion::FirstRow => (Some(0), Some(col)),
        Motion::LastRow => (last(rows), Some(col)),
    };
    Some(CellPos::new(settle(rows, row?)?, settle(cols, col?)?))
}

fn last<L: LineSizes + ?Sized>(lines: &L) -> Option<usize> {
    lines.prev_sized(lines.count().checked_sub(1)?)
}

/// `line` when it has a size, else the next that has one, else the last.
fn settle<L: LineSizes + ?Sized>(lines: &L, line: usize) -> Option<usize> {
    lines.next_sized(line).or_else(|| last(lines))
}

/// The sized line before `line`; the first when there is none.
fn before<L: LineSizes + ?Sized>(lines: &L, line: usize) -> Option<usize> {
    let line = line.min(lines.count());
    line.checked_sub(1)
        .and_then(|l| lines.prev_sized(l))
        .or_else(|| lines.next_sized(0))
}

/// The sized line after `line`; the last when there is none.
fn after<L: LineSizes + ?Sized>(lines: &L, line: usize) -> Option<usize> {
    line.checked_add(1)
        .and_then(|l| lines.next_sized(l))
        .or_else(|| last(lines))
}
