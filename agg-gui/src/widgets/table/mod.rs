//! `Table` — a virtualised data-table widget with header, scrolling body,
//! striping, overlines, row-selection, sort-toggle hooks and
//! `scroll_to_row`.
//!
//! Designed to mirror the shape of `egui_extras::TableBuilder` so the same
//! mental model carries over: configure columns (`auto` / `exact` /
//! `remainder.at_least(...).clip(...)`), describe the row set
//! (`Homogeneous { count, height }` or `Heterogeneous { heights }`), and
//! provide cell + header painters.  Cells are produced lazily — only rows
//! within the visible viewport are painted, so 100 000-row demos remain
//! cheap.
//!
//! The widget intentionally does *not* know about your data: it owns the
//! chrome (backgrounds, separators, scroll, selection bookkeeping) and
//! invokes user-supplied painters for cell content.  Cell painters get a
//! `CellInfo` (rect, row, column, selected, font, visuals) and may use any
//! of the project's draw primitives.
//!
//! Y-up note: agg-gui's coordinate system has its origin at the bottom-
//! left.  Rows are stored top-down in the public API (row 0 visually
//! topmost) and the widget converts to Y-up internally.
//!
//! Columns marked [`TableColumn::resizable`] are resized by dragging their
//! right edge in the header (all but the last column's). A drag pins every
//! column at its present width, so only the dragged one changes.
//!
//! The first columns can be frozen ([`TableBuilder::frozen_columns`]): they
//! stay at the left edge while the others scroll sideways under them.
//!
//! Which row or column is at a position, and which rows are in view, comes
//! from [`crate::grid`]; the scrolling is the inner `ScrollView`'s. Where each
//! column is painted is worked out in `columns.rs` alone, for the header
//! (`header.rs`), the rows (`body.rs`), and clicks and resizing (`resize.rs`).
//!
//! The table takes no focus and ignores keys unless it is given a
//! [`TableKeyboard`] (`keyboard.rs`), which moves the app's current row.
//!
//! Screen readers read the rows once the app says what the cells hold, with
//! [`TableBuilder::cell_text`] and [`TableBuilder::header_text`] (`access.rs`).

mod access;
mod body;

#[derive(Clone, Copy)]
struct RowBands {
    fills: [crate::Color; 2],
    radius: f64,
    extend: bool,
}

mod columns;
mod config;
mod header;
mod keyboard;
mod resize;
mod state;

pub use config::{
    distribute_widths, CellInfo, CellPainter, ColumnSize, HeaderClick, HeaderInfo, HeaderPainter,
    RowPredicate, RowsProvider, TableColumn, TableRows, MIN_COL_W, RESIZE_HIT_HALF,
};

pub use keyboard::{RowMove, TableKeyboard};

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult};
use crate::geometry::{Rect, Size};
use crate::grid::LineSizes;
use crate::layout_props::WidgetBase;
use crate::text::Font;
use crate::widget::Widget;
use crate::widgets::scroll_view::ScrollView;

use access::TableText;
use body::TableBody;
use keyboard::BodyKeyboard;
use state::TableState;

// ── Builder ────────────────────────────────────────────────────────────────

pub struct TableBuilder {
    state: TableState,
    columns: Vec<TableColumn>,
    header_height: f64,
    header_painter: Option<HeaderPainter>,
    header_click: Option<HeaderClick>,
    /// Forwarded to the inner `ScrollView::with_fade_color` so the
    /// scrollbar's edge-fade gradient blends into the table's actual
    /// ancestor background instead of the default `window_fill`.  When
    /// the table sits in a `FlexColumn::with_panel_bg`, pass the same
    /// panel fill colour here.
    fade_color: Option<Color>,
    keyboard: Option<BodyKeyboard>,
    text: TableText,
}

impl Default for TableBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl TableBuilder {
    pub fn new() -> Self {
        Self {
            state: TableState::defaults(),
            columns: Vec::new(),
            header_height: 22.0,
            header_painter: None,
            header_click: None,
            fade_color: None,
            keyboard: None,
            text: TableText::default(),
        }
    }

    /// Set the scroll-fade gradient colour on the body's inner
    /// `ScrollView`.  Pass the visible ancestor background colour
    /// (e.g. `Visuals::panel_fill` when the table sits on a panel) so
    /// the fade dissolves invisibly instead of painting a bright halo
    /// of the default `window_fill`.  See [`ScrollView::with_fade_color`].
    pub fn fade_color(mut self, c: Color) -> Self {
        self.fade_color = Some(c);
        self
    }

    pub fn columns(mut self, cols: Vec<TableColumn>) -> Self {
        self.columns = cols;
        self
    }

    /// Use alternating rounded backgrounds in place of striping and body
    /// dividers. Selection and hover follow the same corners. With `extend`,
    /// uniform rows continue visually below the data without adding cells,
    /// hit targets or scroll range. Cell painters still have rectangular clips.
    pub fn row_bands(mut self, fills: [Color; 2], radius: f64, extend: bool) -> Self {
        self.state.bands = Some(RowBands {
            fills,
            radius: radius.max(0.),
            extend,
        });
        self
    }

    pub fn striped(self, on: bool) -> Self {
        self.state.striped.set(on);
        self
    }
    pub fn striped_cell(self, cell: Rc<Cell<bool>>) -> Self {
        Self {
            state: TableState {
                striped: cell,
                ..self.state
            },
            ..self
        }
    }

    pub fn sense_click(self, on: bool) -> Self {
        self.state.sense_click.set(on);
        self
    }
    pub fn sense_click_cell(self, cell: Rc<Cell<bool>>) -> Self {
        Self {
            state: TableState {
                sense_click: cell,
                ..self.state
            },
            ..self
        }
    }

    pub fn rows(self, spec: TableRows) -> Self {
        *self.state.rows.borrow_mut() = spec;
        self
    }
    pub fn rows_cell(self, cell: Rc<RefCell<TableRows>>) -> Self {
        Self {
            state: TableState {
                rows: cell,
                ..self.state
            },
            ..self
        }
    }
    /// Install a closure that produces the current row spec.  The widget
    /// invokes it during each layout pass, before a key moves the current row,
    /// and while a screen reader reads the table or acts on it (then several
    /// times a frame, so keep it cheap), and writes the result into the
    /// internal `rows` cell, so external state changes flow in without the
    /// caller having to manage an observer widget.
    pub fn rows_provider(self, p: RowsProvider) -> Self {
        *self.state.rows_provider.borrow_mut() = Some(Rc::from(p));
        self
    }

    pub fn overline_pred(self, pred: RowPredicate) -> Self {
        *self.state.overline_pred.borrow_mut() = Some(pred);
        self
    }

    /// Use a `HashSet<usize>` as the selection mask (highlights any row
    /// whose internal index is in the set).  Convenience over
    /// [`Self::selection_pred`] for the common case where rows are not
    /// reversed/transformed.
    pub fn selection(self, sel: Rc<RefCell<HashSet<usize>>>) -> Self {
        let pred: RowPredicate = Box::new(move |i| sel.borrow().contains(&i));
        *self.state.selection_pred.borrow_mut() = Some(pred);
        self
    }

    /// Pass an arbitrary predicate to compute "is row N selected?".  Useful
    /// when display indices differ from internal indices (e.g. reversed
    /// order) and the caller wants the highlight to track the display
    /// index rather than the internal one.
    pub fn selection_pred(self, pred: RowPredicate) -> Self {
        *self.state.selection_pred.borrow_mut() = Some(pred);
        self
    }

    pub fn resizable(self, on: bool) -> Self {
        self.state.resizable.set(on);
        self
    }
    pub fn resizable_cell(self, cell: Rc<Cell<bool>>) -> Self {
        Self {
            state: TableState {
                resizable: cell,
                ..self.state
            },
            ..self
        }
    }

    /// Adopt an external `Rc<RefCell<Vec<Option<f64>>>>` as the column
    /// overrides cell.  External code can clear it (e.g. on a Reset
    /// button) to restore the configured widths.
    pub fn column_overrides_cell(self, cell: Rc<RefCell<Vec<Option<f64>>>>) -> Self {
        Self {
            state: TableState {
                column_overrides: cell,
                ..self.state
            },
            ..self
        }
    }

    pub fn scroll_to_row_cell(self, cell: Rc<Cell<Option<usize>>>) -> Self {
        Self {
            state: TableState {
                scroll_to_row: cell,
                ..self.state
            },
            ..self
        }
    }

    pub fn scroll_offset_cell(self, cell: Rc<Cell<f64>>) -> Self {
        Self {
            state: TableState {
                scroll_offset: cell,
                ..self.state
            },
            ..self
        }
    }

    pub fn header_height(mut self, h: f64) -> Self {
        self.header_height = h;
        self
    }
    pub fn header_painter(mut self, p: HeaderPainter) -> Self {
        self.header_painter = Some(p);
        self
    }
    pub fn header_click(mut self, p: HeaderClick) -> Self {
        self.header_click = Some(p);
        self
    }

    pub fn cell_painter(self, p: CellPainter) -> Self {
        *self.state.cell_painter.borrow_mut() = Some(p);
        self
    }

    /// Call `f` with the row and column of a click on a row, while
    /// [`sense_click`](Self::sense_click) is on. When a screen reader clicks a
    /// whole row rather than a cell, the column is the one in the middle of
    /// what shows of the row.
    pub fn on_row_click(self, f: Box<dyn FnMut(usize, usize)>) -> Self {
        *self.state.on_row_click.borrow_mut() = Some(f);
        self
    }

    /// Materialise the configured table into a widget.
    pub fn build(self, font: Arc<Font>) -> Table {
        let body = TableBody {
            bounds: Rect::default(),
            children: Vec::new(),
            font: Arc::clone(&font),
            state: self.state.clone(),
            keyboard: self.keyboard,
        };
        let mut scroll = ScrollView::new(Box::new(body))
            .vertical(true)
            .horizontal(true)
            .with_offset_cell(Rc::clone(&self.state.scroll_offset))
            .with_h_offset_cell(Rc::clone(&self.state.h_offset))
            .with_viewport_cell(Rc::clone(&self.state.viewport_cell))
            .with_covered_left_cell(Rc::clone(&self.state.covered_left));
        if let Some(c) = self.fade_color {
            scroll = scroll.with_fade_color(c);
        }
        if let Some(keyboard) = &self.state.keyboard {
            scroll = scroll.with_bars_keeping_focus(Rc::clone(&keyboard.focused));
        }

        let n = self.columns.len();
        self.state.column_overrides.borrow_mut().resize(n, None);
        Table {
            bounds: Rect::default(),
            children: vec![Box::new(scroll)],
            base: WidgetBase::new(),
            font,
            columns: self.columns,
            state: self.state,
            header_height: self.header_height,
            header_painter: RefCell::new(self.header_painter),
            header_click: RefCell::new(self.header_click),
            thawed_by_drag: false,
            text: self.text,
        }
    }
}

// ── Table widget ────────────────────────────────────────────────────────────

pub struct Table {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>, // [0] = ScrollView wrapping the body widget.
    base: WidgetBase,
    font: Arc<Font>,
    columns: Vec<TableColumn>,
    state: TableState,
    header_height: f64,
    header_painter: RefCell<Option<HeaderPainter>>,
    header_click: RefCell<Option<HeaderClick>>,
    /// A drag of a table with columns frozen has ended since the last layout.
    thawed_by_drag: bool,
    text: TableText,
}

impl Table {
    /// Begin configuring a new table.  Convenience for [`TableBuilder::new`].
    pub fn builder() -> TableBuilder {
        TableBuilder::new()
    }

    /// Reset every column's user-resized override back to its configured
    /// `auto`/`exact`/`remainder` width.
    pub fn reset_column_widths(&self) {
        self.state.column_overrides.borrow_mut().clear();
    }

    /// Read-only handle to the column overrides — `None` for the
    /// configured default, `Some(w)` for user-resized columns.  Useful for
    /// persistence layers that want to save and restore the layout.
    pub fn column_overrides(&self) -> Rc<RefCell<Vec<Option<f64>>>> {
        Rc::clone(&self.state.column_overrides)
    }

    /// Replace the row set in place.  Useful for switching between
    /// homogeneous/heterogeneous modes without rebuilding the widget.
    pub fn set_rows(&self, rows: TableRows) {
        *self.state.rows.borrow_mut() = rows;
    }

    /// Read-only access to the current top-down row set spec.
    pub fn rows_handle(&self) -> Rc<RefCell<TableRows>> {
        Rc::clone(&self.state.rows)
    }

    pub fn margin(mut self, m: crate::layout_props::Insets) -> Self {
        self.base.margin = m;
        self
    }
}

impl Widget for Table {
    crate::widgets::widget_as_any!();
    fn type_name(&self) -> &'static str {
        "Table"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, b: Rect) {
        self.bounds = b;
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }

    fn margin(&self) -> crate::layout_props::Insets {
        self.base.margin
    }
    fn widget_base(&self) -> Option<&WidgetBase> {
        Some(&self.base)
    }
    fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
        Some(&mut self.base)
    }

    fn access_node(&self) -> Option<crate::access::AccessNode> {
        Some(self.describe_access())
    }
    fn perform_access_action(
        &mut self,
        action: &crate::access::AccessAction,
        part: Option<u64>,
    ) -> bool {
        self.run_access_action(action, part)
    }

    /// Sorting by a header or resizing a column leaves the rows' focus alone.
    fn keeps_focus_on_press(&self) -> bool {
        let keyboard = self.state.keyboard.as_ref();
        keyboard.is_some_and(|k| k.focused.get())
    }

    fn layout(&mut self, available: Size) -> Size {
        let w = available.width.max(40.0);
        let h = available.height.max(40.0);
        self.bounds = Rect::new(0.0, 0.0, w, h);

        // Pull live row spec from the provider closure (if any) before any
        // measurement that depends on row count or heights.
        self.state.update_rows();

        // Apply any pending scroll-to-row before laying out the scroll view.
        if let Some(target) = self.state.scroll_to_row.get() {
            self.state.scroll_to_row.set(None);
            let rows = self.state.rows.borrow();
            if let Some(last) = rows.count().checked_sub(1) {
                self.state.scroll_offset.set(rows.start(target.min(last)));
            }
        }

        // Compute column widths & publish.  The natural content width
        // (sum of column widths) may exceed the table's own width when
        // the user has resized columns wider than the viewport — the
        // body's ScrollView handles horizontal panning in that case.
        let overrides = self.state.column_overrides.borrow().clone();
        let widths = distribute_widths(&self.columns, w, &overrides);
        *self.state.widths.borrow_mut() = widths;

        // Body / scroll view fills the area below the header.
        let body_h = (h - self.header_height).max(0.0);
        let scroll = &mut self.children[0];
        scroll.layout(Size::new(w, body_h));
        scroll.set_bounds(Rect::new(0.0, 0.0, w, body_h));
        self.settle_after_resize(Size::new(w, body_h));
        self.reveal_current_row(Size::new(w, body_h));

        Size::new(w, h)
    }

    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        let v = ctx.visuals();
        self.state.note_paint_scale(ctx);
        let columns = self.state.columns();
        self.state.covered_left.set(columns.frozen_width());
        self.paint_extended_bands(ctx, &columns);
        self.paint_header(ctx, &columns, &v);
    }

    fn on_event(&mut self, event: &Event) -> EventResult {
        self.on_header_event(event)
    }
}

// ── Helpers exposed to users for cell painters ──────────────────────────────

/// Trim `text` from the end with an ellipsis until it fits `max_w`, using
/// the current font/size on `ctx`.
pub fn clip_text_to_width(ctx: &dyn DrawCtx, text: &str, max_w: f64) -> String {
    if let Some(m) = ctx.measure_text(text) {
        if m.width <= max_w {
            return text.to_string();
        }
    }
    let mut out = text.to_string();
    let ell = "…";
    while !out.is_empty() {
        out.pop();
        let candidate = format!("{out}{ell}");
        if let Some(m) = ctx.measure_text(&candidate) {
            if m.width <= max_w {
                return candidate;
            }
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distribute_widths_splits_remainders_equally() {
        let cols = vec![
            TableColumn::auto(50.0),
            TableColumn::remainder().at_least(40.0),
            TableColumn::auto(60.0),
            TableColumn::remainder(),
            TableColumn::remainder(),
        ];
        let widths = distribute_widths(&cols, 410.0, &[]);
        assert_eq!(widths[0], 50.0);
        assert_eq!(widths[2], 60.0);
        assert!((widths[1] - 100.0).abs() < 0.001);
        assert!((widths[3] - 100.0).abs() < 0.001);
        assert!((widths[4] - 100.0).abs() < 0.001);
    }

    #[test]
    fn distribute_widths_respects_at_least() {
        let cols = vec![
            TableColumn::auto(200.0),
            TableColumn::remainder().at_least(40.0),
        ];
        let widths = distribute_widths(&cols, 100.0, &[]);
        assert!(widths[1] >= 40.0);
    }

    #[test]
    fn distribute_widths_pins_overrides_and_redistributes_remainders() {
        let cols = vec![
            TableColumn::auto(50.0),
            TableColumn::remainder().at_least(20.0),
            TableColumn::remainder().at_least(20.0),
            TableColumn::remainder().at_least(20.0),
        ];
        // User dragged column 1 to 200 px wide.
        let overrides = vec![None, Some(200.0), None, None];
        let widths = distribute_widths(&cols, 500.0, &overrides);
        assert_eq!(widths[0], 50.0);
        assert!((widths[1] - 200.0).abs() < 0.001);
        // Remaining 250 split between cols 2 and 3 = 125 each.
        assert!((widths[2] - 125.0).abs() < 0.001);
        assert!((widths[3] - 125.0).abs() < 0.001);
    }

    #[test]
    fn distribute_widths_clamps_override_min() {
        let cols = vec![
            TableColumn::auto(100.0),
            TableColumn::remainder().at_least(20.0),
        ];
        let widths = distribute_widths(&cols, 200.0, &[Some(2.0), None]);
        assert!(widths[0] >= MIN_COL_W);
    }

    #[test]
    fn rows_homogeneous_total() {
        let r = TableRows::Homogeneous {
            count: 5,
            height: 10.0,
        };
        assert_eq!(r.total_height(), 50.0);
        assert_eq!(r.height_at(3), 10.0);
        assert_eq!(r.top_down_y_at(2), 20.0);
    }

    #[test]
    fn rows_heterogeneous_total() {
        let r = TableRows::Heterogeneous {
            heights: vec![10.0, 20.0, 30.0],
        };
        assert_eq!(r.total_height(), 60.0);
        assert_eq!(r.top_down_y_at(2), 30.0);
    }
}
