//! Fixture shared by the `Table` tests (`table`, `table_scroll_columns`,
//! `table_perf`): a real [`Table`] hosted in an [`App`], so layout, hit
//! testing, capture and event routing are the ones an app gets.
//!
//! The window is [`W`] x [`BODY_H`]` + `[`HEADER_H`], so exactly [`BODY_H`]
//! pixels of rows show. Pointer positions are the App's: Y-down, from the
//! window's top left. The cell and header painters draw one text each at
//! their rect's corner, so the recorder also tells where a cell lands in the
//! window.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use super::paint_recorder::{PaintOp, PaintRecorder};
use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::event::{EventResult, Modifiers, MouseButton};
use crate::geometry::{Rect, Size};
use crate::text::Font;
use crate::widget::App;
use crate::widgets::table::{Table, TableBuilder, TableColumn, TableRows};

pub(super) const W: f64 = 300.0;
pub(super) const HEADER_H: f64 = 22.0;
pub(super) const BODY_H: f64 = 200.0;

/// One call of the cell painter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PaintedCell {
    pub row: usize,
    pub col: usize,
    pub rect: Rect,
    pub selected: bool,
}

pub(super) struct TableHarness {
    pub app: App,
    painted: Rc<RefCell<Vec<PaintedCell>>>,
    pub clicks: Rc<RefCell<Vec<(usize, usize)>>>,
    /// `(column, local x, local y)` of every header click.
    pub header_clicks: Rc<RefCell<Vec<(usize, f64, f64)>>>,
    pub offset: Rc<Cell<f64>>,
    pub scroll_to: Rc<Cell<Option<usize>>>,
    pub rows: Rc<RefCell<TableRows>>,
    pub overrides: Rc<RefCell<Vec<Option<f64>>>>,
}

pub(super) fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(super::TEST_FONT).expect("font"))
}

/// Three fixed columns, 100 + 60 + 140, filling the window.
pub(super) fn fitted_columns() -> Vec<TableColumn> {
    [100.0, 60.0, 140.0].map(TableColumn::exact).to_vec()
}

/// Three resizable 200 px columns: twice the window's width.
pub(super) fn wide_columns() -> Vec<TableColumn> {
    vec![TableColumn::exact(200.0).resizable(true); 3]
}

pub(super) fn uniform(count: usize, height: f64) -> TableRows {
    TableRows::Homogeneous { count, height }
}

/// Rows cycling through heights 10, 30, 20, 40: every fourth row starts at a
/// multiple of 100.
pub(super) fn varying(count: usize) -> TableRows {
    TableRows::Heterogeneous {
        heights: (0..count)
            .map(|i| [10.0, 30.0, 20.0, 40.0][i % 4])
            .collect(),
    }
}

/// The fill the cell painter makes, naming its row (`Color` is unclamped).
fn row_marker(row: usize) -> Color {
    Color::rgba(row as f32, 0.0, 0.0, 1.0)
}

/// The fills behind `row`'s cells, in order: those with the row's vertical
/// extent made since the row above, up to its first cell. `None` when the
/// row was not painted.
pub(super) fn fills_behind(rec: &PaintRecorder, row: usize) -> Option<Vec<PaintOp>> {
    let first = rec
        .fills
        .iter()
        .position(|op| op.color == row_marker(row))?;
    let (_, bottom, _, top) = rec.fills[first].bounds?;
    let mut behind: Vec<PaintOp> = rec.fills[..first]
        .iter()
        .rev()
        .take_while(|op| op.bounds.is_some_and(|b| b.1 == bottom && b.3 == top))
        .copied()
        .collect();
    behind.reverse();
    Some(behind)
}

/// Bottom and top of `row` in the window (Y-up), if it was painted.
pub(super) fn row_in_window(rec: &PaintRecorder, row: usize) -> Option<(f64, f64)> {
    let cell = rec.fills.iter().find(|op| op.color == row_marker(row))?;
    cell.bounds.map(|b| (b.1, b.3))
}

impl TableHarness {
    /// Clickable rows in `columns`, laid out.
    pub(super) fn new(rows: TableRows, columns: Vec<TableColumn>) -> Self {
        Self::configured(rows, columns, |b| b)
    }

    /// [`Self::new`] with `configure` applied last to the builder.
    pub(super) fn configured(
        rows: TableRows,
        columns: Vec<TableColumn>,
        configure: impl FnOnce(TableBuilder) -> TableBuilder,
    ) -> Self {
        let painted = Rc::new(RefCell::new(Vec::new()));
        let clicks = Rc::new(RefCell::new(Vec::new()));
        let header_clicks = Rc::new(RefCell::new(Vec::new()));
        let offset = Rc::new(Cell::new(0.0));
        let scroll_to = Rc::new(Cell::new(None));
        let rows = Rc::new(RefCell::new(rows));
        let overrides = Rc::new(RefCell::new(Vec::new()));

        let paint_sink = Rc::clone(&painted);
        let click_sink = Rc::clone(&clicks);
        let header_sink = Rc::clone(&header_clicks);
        let builder = Table::builder()
            .columns(columns)
            .header_height(HEADER_H)
            .rows_cell(Rc::clone(&rows))
            .scroll_offset_cell(Rc::clone(&offset))
            .scroll_to_row_cell(Rc::clone(&scroll_to))
            .column_overrides_cell(Rc::clone(&overrides))
            .sense_click(true)
            .on_row_click(Box::new(move |r, c| click_sink.borrow_mut().push((r, c))))
            .header_click(Box::new(move |c, x, y| {
                header_sink.borrow_mut().push((c, x, y));
                EventResult::Consumed
            }))
            .header_painter(Box::new(|info, ctx| {
                ctx.fill_text(&format!("H{}", info.col), info.rect.x, info.rect.y);
            }))
            .cell_painter(Box::new(move |info, ctx| {
                paint_sink.borrow_mut().push(PaintedCell {
                    row: info.row,
                    col: info.col,
                    rect: info.rect,
                    selected: info.selected,
                });
                let r = info.rect;
                ctx.set_fill_color(row_marker(info.row));
                ctx.begin_path();
                ctx.rect(r.x, r.y, r.width, r.height);
                ctx.fill();
                ctx.fill_text(&format!("r{}c{}", info.row, info.col), r.x, r.y);
            }));
        let table = configure(builder).build(font());
        let mut harness = Self {
            app: App::new(Box::new(table)),
            painted,
            clicks,
            header_clicks,
            offset,
            scroll_to,
            rows,
            overrides,
        };
        harness.layout();
        harness
    }

    pub(super) fn layout(&mut self) {
        self.app.layout(Size::new(W, HEADER_H + BODY_H));
    }

    /// Scroll the rows to `offset` and lay out.
    pub(super) fn scroll_to_offset(&mut self, offset: f64) {
        self.offset.set(offset);
        self.layout();
        assert_eq!(self.offset.get(), offset, "the offset is in range");
    }

    /// Scroll `px` to the right with the wheel (40 px a notch) and lay out.
    pub(super) fn scroll_right(&mut self, px: f64) {
        self.app
            .on_mouse_wheel_xy(50.0, 100.0, -px / crate::wheel::PIXELS_PER_NOTCH, 0.0);
        self.layout();
    }

    /// Paint once without laying out again.
    pub(super) fn record(&mut self) -> PaintRecorder {
        self.painted.borrow_mut().clear();
        let mut rec = PaintRecorder::new();
        self.app.paint(&mut rec);
        rec
    }

    /// Every cell painter call of one paint, in order.
    pub(super) fn paint(&mut self) -> Vec<PaintedCell> {
        self.record();
        self.painted.borrow().clone()
    }

    /// The rows one paint calls the cell painter for, in order. Checks that
    /// each row's cells come together, one per column from the left.
    pub(super) fn painted_rows(&mut self, columns: usize) -> Vec<usize> {
        let cells = self.paint();
        cells
            .chunks(columns)
            .map(|row| {
                let cols: Vec<usize> = row.iter().map(|c| c.col).collect();
                assert_eq!(cols, (0..columns).collect::<Vec<_>>());
                assert!(row.iter().all(|c| c.row == row[0].row));
                row[0].row
            })
            .collect()
    }

    /// Column widths as painted in the first visible row.
    pub(super) fn painted_widths(&mut self) -> Vec<f64> {
        let cells = self.paint();
        let first = cells[0].row;
        cells
            .iter()
            .filter(|c| c.row == first)
            .map(|c| c.rect.width)
            .collect()
    }

    /// The row painted with the hover tint, if any: the tint is filled right
    /// before the row's cells.
    pub(super) fn hovered_row(&mut self) -> Option<usize> {
        let rec = self.record();
        let accent = rec.visuals().accent;
        let tint = Color::rgba(accent.r, accent.g, accent.b, 0.10);
        let mut tinted = rec
            .fills
            .iter()
            .enumerate()
            .filter(|(_, op)| op.color == tint)
            .map(|(i, _)| rec.fills[i + 1].color.r as usize);
        let row = tinted.next();
        assert_eq!(tinted.next(), None, "at most one row is tinted");
        row
    }

    pub(super) fn move_to(&mut self, x: f64, y: f64) {
        self.app.on_mouse_move(x, y);
    }

    /// Move `y` below the header's bottom edge.
    pub(super) fn move_in_body(&mut self, x: f64, y: f64) {
        self.move_to(x, HEADER_H + y);
    }

    pub(super) fn press(&mut self, x: f64, y: f64) {
        self.app
            .on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
    }

    pub(super) fn release(&mut self, x: f64, y: f64) {
        self.app
            .on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
    }

    pub(super) fn click(&mut self, x: f64, y: f64) {
        self.press(x, y);
        self.release(x, y);
    }

    /// Click `y` below the header's bottom edge; the clicks that reported.
    pub(super) fn click_in_body(&mut self, x: f64, y: f64) -> Vec<(usize, usize)> {
        self.click(x, HEADER_H + y);
        std::mem::take(&mut *self.clicks.borrow_mut())
    }
}
