//! Rows and columns as numbers: where each is, which one is at a position,
//! and where a key moves a cell cursor.
//!
//! This is the arithmetic every grid needs, kept apart from any widget: it
//! holds no app data, draws nothing and handles no events. The widget keeps
//! its scroll position, cursor and data, and asks here.
//!
//! - `lines`: the sizes along one axis ([`LineSizes`]). A grid says how
//!   long each line is; [`UniformLines`] and `[f64]` are ready-made, and an
//!   app with a million rows of which a few differ implements the trait over
//!   its own index.
//! - `view`: one frame of a whole grid ([`GridView`]), with headers,
//!   frozen rows and columns, scroll, zoom and edges on whole device pixels.
//! - `motion`: where arrows, Page Up/Down, Home and End move a cell cursor
//!   ([`move_cell`]).
//!
//! "Line" means a row or a column. Positions run the way lines count: right
//! for columns and **down** for rows. A Y-up widget turns its positions over
//! once, on the way in and out.
//!
//! Everywhere, a line owns its start and not its end, so each position has
//! one owner, the line painted there. A line of size zero (a hidden one) owns
//! nothing: it is never at a position, never in view, and a cursor never
//! stops on it. Lines can be kept apart ([`LineSizes::space_before`]); the
//! space between them is in view and scrolls, and nothing in it is hit.
//!
//! [`Table`](crate::widgets::Table) uses `lines` and `motion`: its body is a widget
//! inside a [`ScrollView`](crate::widgets::ScrollView), which already does
//! the scrolling that [`GridView`] does for a grid that paints itself.

mod lines;
mod motion;
#[cfg(test)]
mod tests;
mod view;

pub use lines::{lines_between, lines_in, LineSizes, LineSpan, LinesIn, UniformLines};
pub use motion::{move_cell, Motion};
pub use view::{Area, CellPos, CellRange, GridHit, GridView, Pane};
