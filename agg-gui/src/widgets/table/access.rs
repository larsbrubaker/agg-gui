//! What a [`Table`] says of itself to a screen reader, and what one can ask of
//! it; the vocabulary is in `access/node.rs`.
//!
//! A table paints its cells with the app's painters, so only the app knows
//! what they say: it gives the text with [`TableBuilder::cell_text`] and
//! [`TableBuilder::header_text`], and how a column is sorted with
//! [`TableBuilder::header_state`]. Without the first only the table itself is
//! told of.
//!
//! The parts are a row of column headers and the rows, each holding its cells:
//! the rows within a page of the view, and the current one. However long the
//! table, the text of a few dozen is asked for, and a reader stepping past the
//! edge asks for the row to be scrolled into view, which brings the next ones.
//! The scroll view and the body are folded into the table. The body takes the
//! focus (`keyboard.rs`), so it is what gets it when the table is asked to.
//!
//! A row is known by the app's id for it ([`TableBuilder::row_id`]), or else by
//! its index and the text of its first cell. The other cells are left out of
//! that, so that the user stays on a row whose numbers change; an action on a
//! row that says anything else than it did, or on a cell in it, is refused
//! (`AccessTree::perform`). So after a sort an old request is not done to the
//! row that is there now, unless the two read alike. An action finds its row
//! again among the rows as they are then.
//!
//! A row and its cells are clicked as with the mouse, a whole row in the column
//! seen in its middle, which is where the platforms' own clicks go; moving to a row, which
//! only a table with a [`TableKeyboard`](super::TableKeyboard) offers, moves
//! the current row there.

use super::keyboard::{current_row, move_to_row};
use super::state::TableState;
use super::{Table, TableBuilder};
use crate::access::{
    clean, AccessAction, AccessActionKind, AccessNode, AccessPosition, AccessRole,
    AccessVirtualChild,
};
use crate::geometry::Rect;
use crate::grid::{lines_in, LineSizes, LineSpan};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

/// What the app says of its table for a screen reader.
#[derive(Default)]
pub(super) struct TableText {
    cell: Option<Box<dyn Fn(usize, usize) -> String>>,
    header: Option<Box<dyn Fn(usize) -> String>>,
    header_state: Option<Box<dyn Fn(usize) -> String>>,
    row_id: Option<Box<dyn Fn(usize) -> u64>>,
}

impl TableBuilder {
    /// Let screen readers read the rows: `text` returns what the cell at a row
    /// and column says, empty for one with nothing to read. Without it they are
    /// told of the table, but not what is in it. Name the table too, with
    /// [`with_access_name`](crate::AccessExt::with_access_name).
    ///
    /// It is called while a screen reader is running, for the rows near the
    /// view, on every frame: return text that is at hand.
    ///
    /// It is also called between two layouts, when the user acts. If the rows
    /// can change, give the table a [`rows_provider`](Self::rows_provider),
    /// which is asked for them first. Without one it goes by the rows it had,
    /// so `text`, [`row_id`](Self::row_id) and the
    /// [`selection_pred`](Self::selection_pred) must then put up with a row
    /// that is gone. A table that sorts or filters should have a `row_id` too.
    ///
    /// ```
    /// use std::cell::RefCell;
    /// use std::rc::Rc;
    /// use agg_gui::{AccessExt, Table, TableColumn, TableRows};
    /// # let font = std::sync::Arc::new(agg_gui::fonts::standard_ui_font());
    ///
    /// struct File { id: u64, name: String, size: String }
    /// let files: Rc<RefCell<Vec<File>>> = Rc::default();
    ///
    /// let (rows, text, ids) = (files.clone(), files.clone(), files.clone());
    /// let table = Table::builder()
    ///     .columns(vec![TableColumn::remainder(), TableColumn::exact(80.0)])
    ///     .rows_provider(Box::new(move || TableRows::Homogeneous {
    ///         count: rows.borrow().len(),
    ///         height: 20.0,
    ///     }))
    ///     .header_text(|col| ["Name", "Size"][col].to_owned())
    ///     .cell_text(move |row, col| {
    ///         let file = &text.borrow()[row];
    ///         [&file.name, &file.size][col].clone()
    ///     })
    ///     .row_id(move |row| ids.borrow()[row].id)
    ///     .build(font)
    ///     .with_access_name("Files");
    /// ```
    pub fn cell_text(mut self, text: impl Fn(usize, usize) -> String + 'static) -> Self {
        self.text.cell = Some(Box::new(text));
        self
    }

    /// Let screen readers read the header: `text` returns what a column is
    /// called. It is read with each cell of that column too. Used only with
    /// [`cell_text`](Self::cell_text).
    pub fn header_text(mut self, text: impl Fn(usize) -> String + 'static) -> Self {
        self.text.header = Some(Box::new(text));
        self
    }

    /// Let screen readers say what a column's header shows besides its title:
    /// `state` returns it, empty for a header with nothing more to say. In a
    /// table the user can sort, return "Sorted ascending" or "Sorted
    /// descending", in the user's language, for the column it is sorted by.
    ///
    /// It is read after the title of the header only, not with each cell of the
    /// column. Used only with [`header_text`](Self::header_text).
    pub fn header_state(mut self, state: impl Fn(usize) -> String + 'static) -> Self {
        self.text.header_state = Some(Box::new(state));
        self
    }

    /// Tell a screen reader which row is which when the app sorts, filters or
    /// adds rows: `id` returns a number that stays with the row's data and that
    /// no other row has. The user then keeps their place on the row wherever it
    /// goes, and what they ask for is done to it even if it has just moved.
    ///
    /// Without it a row that moved, or whose first cell changed, is a new one
    /// to them, and two rows that read alike can be taken for each other. Give
    /// ids to any table that sorts or filters.
    ///
    /// `id` is asked when [`cell_text`](Self::cell_text) is, and like it only
    /// about rows that are there if the table has a `rows_provider`.
    pub fn row_id(mut self, id: impl Fn(usize) -> u64 + 'static) -> Self {
        self.text.row_id = Some(Box::new(id));
        self
    }
}

/// A row a screen reader is told of.
struct ToldRow {
    key: u64,
    span: LineSpan,
}

/// What a virtual child's key stands for.
enum Part {
    Header(usize),
    Row(usize),
    Cell(usize, usize),
}

const HEADER_ROW: &str = "header row";

/// The key of a part: what kind it is, and what tells it from others of that.
fn key(kind: &str, of: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    (kind, of).hash(&mut hasher);
    hasher.finish()
}

fn header_key(col: usize) -> u64 {
    key("header", col)
}

fn cell_key(row: u64, col: usize) -> u64 {
    key("cell", (row, col))
}

/// The texts that say something, one after the other.
fn joined<'a>(texts: impl Iterator<Item = &'a String>) -> String {
    let said: Vec<String> = texts.filter_map(|text| clean(text)).collect();
    said.join(", ")
}

impl Table {
    pub(super) fn describe_access(&self) -> AccessNode {
        let mut node = AccessNode::new(AccessRole::Table).with_children_folded();
        let Some(cell_text) = &self.text.cell else {
            return node;
        };
        // Left end and width in the view, by column.
        let places: Vec<(f64, f64)> = self.state.columns().in_view().collect();
        let headers = self.text.header.as_ref().map(|text| {
            let headers: Vec<String> = (0..places.len()).map(text).collect();
            headers
        });
        if let Some(headers) = headers.as_ref().filter(|_| self.header_height > 0.0) {
            node.virtual_children
                .push(self.describe_header(headers, &places));
        }
        let told = self.told_rows();
        let count = self.state.rows.borrow().count();
        let current = current_row(&self.state);
        for ToldRow { key, span } in told {
            if current == Some(span.line) {
                node.active_child = Some(key);
            }
            let texts: Vec<String> = (0..places.len())
                .map(|col| cell_text(span.line, col))
                .collect();
            let mut row = self
                .describe_row(span.line)
                .with_name(joined(texts.iter()))
                .with_position(AccessPosition::new(span.line, count));
            let band = self.row_band(span);
            for (col, (text, place)) in texts.into_iter().zip(&places).enumerate() {
                let mut cell = AccessNode::new(AccessRole::Cell)
                    .with_name(text)
                    .with_position(AccessPosition::new(col, places.len()))
                    .with_action(AccessActionKind::ScrollIntoView);
                cell.description = headers.as_ref().map(|headers| headers[col].clone());
                if self.rows_take_clicks() {
                    cell = cell.with_action(AccessActionKind::Click);
                }
                let at = Rect::new(place.0, band.y, place.1, band.height);
                row = row.with_virtual_child(AccessVirtualChild::new(cell_key(key, col), at, cell));
            }
            node.virtual_children
                .push(AccessVirtualChild::new(key, band, row));
        }
        node
    }

    fn describe_header(&self, headers: &[String], places: &[(f64, f64)]) -> AccessVirtualChild {
        let y = self.bounds.height - self.header_height;
        let frozen = self.state.columns().frozen();
        let mut row = AccessNode::new(AccessRole::Row).with_name(joined(headers.iter()));
        for (col, (title, place)) in headers.iter().zip(places).enumerate() {
            // The state goes into the name: a description is not always spoken,
            // and of a header's sort direction only AccessKit's Windows adapter
            // tells. Not into the row's: it could be taken for that of the next
            // column, and a new one would make the other headers refuse a press.
            let name = match &self.text.header_state {
                Some(state) => joined([title, &state(col)].into_iter()),
                None => title.clone(),
            };
            let mut header = AccessNode::new(AccessRole::ColumnHeader)
                .with_name(name)
                .with_position(AccessPosition::new(col, headers.len()));
            if self.header_click.borrow().is_some() {
                header = header.with_action(AccessActionKind::Click);
            }
            // The header scrolls sideways only.
            if col >= frozen {
                header = header.with_action(AccessActionKind::ScrollIntoView);
            }
            let at = Rect::new(place.0, y, place.1, self.header_height);
            row = row.with_virtual_child(AccessVirtualChild::new(header_key(col), at, header));
        }
        let at = Rect::new(0.0, y, self.bounds.width, self.header_height);
        AccessVirtualChild::new(key(HEADER_ROW, 0), at, row)
    }

    /// `row` without its name, place and cells.
    fn describe_row(&self, row: usize) -> AccessNode {
        let mut node =
            AccessNode::new(AccessRole::Row).with_action(AccessActionKind::ScrollIntoView);
        let is_selected = self.state.selection_pred.borrow();
        node.selected = is_selected.as_ref().map(|is_selected| is_selected(row));
        if self.rows_take_clicks() {
            node = node.with_action(AccessActionKind::Click);
        }
        if self.state.keyboard.is_some() {
            node = node.with_action(AccessActionKind::Focus);
        }
        node
    }

    fn rows_take_clicks(&self) -> bool {
        self.state.sense_click.get() && self.state.on_row_click.borrow().is_some()
    }

    /// Where a row is painted: across the view, as far as its columns go.
    /// Above or below the view it is where it would be.
    fn row_band(&self, row: LineSpan) -> Rect {
        let view = self.state.viewport_cell.get();
        let columns = self.state.columns();
        let width = (columns.total() - columns.offset()).clamp(0.0, view.width);
        let top = self.bounds.height - self.header_height + view.y - row.start;
        Rect::new(0.0, top - row.size, width, row.size)
    }

    /// The rows to tell of, from the top: those within a page of the view, and
    /// the current one. None without columns.
    fn told_rows(&self) -> Vec<ToldRow> {
        let Some(cell_text) = self.text.cell.as_ref() else {
            return Vec::new();
        };
        if self.state.columns().is_empty() {
            return Vec::new();
        }
        // The app may have changed its rows since the last layout, and its
        // text goes by what it has now.
        self.state.update_rows();
        let current = current_row(&self.state);
        let view = self.state.viewport_cell.get();
        let mut spans: Vec<LineSpan> = {
            let rows = self.state.rows.borrow();
            let page = view.height;
            let mut spans: Vec<_> = lines_in(&*rows, view.y - page, view.y + 2.0 * page).collect();
            if let Some(line) = current {
                if let Err(at) = spans.binary_search_by_key(&line, |span| span.line) {
                    let (start, size) = (rows.start(line), rows.size(line));
                    spans.insert(at, LineSpan { line, start, size });
                }
            }
            spans
        };
        // Nothing is borrowed while the app is asked.
        spans
            .drain(..)
            .map(|span| {
                let key = match &self.text.row_id {
                    Some(id) => key("row", id(span.line)),
                    None => key("row", (span.line, cell_text(span.line, 0))),
                };
                ToldRow { key, span }
            })
            .collect()
    }

    /// The part with this key; `None` when it is gone, or when the app gave two
    /// rows the same id, so that nobody can say which is meant.
    fn find_part(&self, part: u64) -> Option<Part> {
        let columns = self.state.widths.borrow().len();
        if let Some(col) = (0..columns).find(|&col| header_key(col) == part) {
            return Some(Part::Header(col));
        }
        let told = self.told_rows();
        let mut found = told.iter().filter_map(|row| {
            let line = row.span.line;
            if row.key == part {
                return Some(Part::Row(line));
            }
            let col = (0..columns).find(|&col| cell_key(row.key, col) == part)?;
            Some(Part::Cell(line, col))
        });
        found.next().filter(|_| found.next().is_none())
    }

    /// Do `action` on the part with this key as the mouse and the keyboard do.
    pub(super) fn run_access_action(&mut self, action: &AccessAction, part: Option<u64>) -> bool {
        let Some(part) = part.and_then(|part| self.find_part(part)) else {
            return false;
        };
        let state = &self.state;
        match (action, part) {
            (AccessAction::Click, Part::Header(col)) => {
                // In its middle, as the platforms' own clicks go.
                let width = state.widths.borrow().get(col).copied().unwrap_or(0.0);
                let middle = (width / 2.0, self.header_height / 2.0);
                return self
                    .click_header_cell(col, middle.0, middle.1)
                    .is_consumed();
            }
            (AccessAction::Click, Part::Row(row)) if self.rows_take_clicks() => {
                let view = state.viewport_cell.get().width;
                state.click_row(row, state.columns().in_the_middle(view));
            }
            (AccessAction::Click, Part::Cell(row, col)) if self.rows_take_clicks() => {
                state.click_row(row, col);
            }
            (AccessAction::Focus, Part::Row(row)) => return move_to_row(state, row),
            (AccessAction::ScrollIntoView, part) => {
                match part {
                    Part::Header(col) => state.show_column(col),
                    Part::Row(row) => {
                        state.show_row(row);
                    }
                    Part::Cell(row, col) => {
                        state.show_row(row);
                        state.show_column(col);
                    }
                }
                crate::animation::request_layout();
            }
            _ => return false,
        }
        true
    }
}

impl TableState {
    /// Scroll sideways as little as shows column `col` beside the frozen ones,
    /// from the next layout on. A frozen one is always shown.
    fn show_column(&self, col: usize) {
        let view = self.viewport_cell.get().width;
        self.h_offset.set(self.columns().offset_showing(col, view));
    }
}
