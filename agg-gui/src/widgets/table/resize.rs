//! The pointer in a [`Table`]'s header: dragging a column's edge, and clicks.
//!
//! While an edge is dragged, two things that would follow from the widths are
//! held, so that the edge stays under the pointer: as many columns stay frozen
//! as at the press, though the drag may take or make the room that decides it,
//! and the content reaches at least as far as the view does
//! ([`TableState::content_width`]), so that narrowing a column at the end of
//! the scroll range does not shorten the range and move the columns. Both are
//! settled in the layout after the drag, which ends with the release or when
//! the pointer is lost. When that ends the freezing, the table goes back to
//! its left end, where the columns that were frozen are painted at the same
//! place.

use super::config::MIN_COL_W;
use super::state::TableState;
use super::Table;
use crate::cursor::{set_cursor_icon, CursorIcon};
use crate::event::{Event, EventResult, MouseButton};
use crate::geometry::{Point, Size};

/// An edge being dragged.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ColumnDrag {
    pub(super) col: usize,
    /// Where the pointer was at the press, as [`Columns::along`] has it.
    ///
    /// [`Columns::along`]: super::columns::Columns::along
    from: f64,
    /// The column's width at the press.
    width: f64,
    /// How many columns are frozen until the release.
    pub(super) frozen: usize,
}

impl TableState {
    /// How wide the body is with columns of `total` width. While an edge is
    /// dragged it reaches to the end of the view wherever that is scrolled to.
    pub(super) fn content_width(&self, total: f64) -> f64 {
        if self.drag.get().is_none() {
            return total;
        }
        total.max(self.h_offset.get() + self.viewport_cell.get().width)
    }
}

impl Table {
    pub(super) fn on_header_event(&mut self, event: &Event) -> EventResult {
        // Active resize drag — must be checked first so MouseMove stays
        // routed to us via the framework's mouse-capture path.
        if let Some(drag) = self.state.drag.get() {
            match event {
                Event::MouseMove { pos } => {
                    self.drag_edge(drag, *pos);
                    return EventResult::Consumed;
                }
                Event::MouseUp {
                    button: MouseButton::Left,
                    ..
                }
                | Event::MouseCaptureLost => {
                    self.state.drag.set(None);
                    self.thawed_by_drag = drag.frozen > 0;
                    crate::animation::request_draw();
                    return EventResult::Consumed;
                }
                _ => {}
            }
        }

        match event {
            // Hover affordance for resize handles.
            Event::MouseMove { pos } if self.edge_at(*pos).is_some() => {
                set_cursor_icon(CursorIcon::ResizeHorizontal);
                // Quiet: this only sets the OS cursor, which is applied by the
                // host outside the widget's backbuffer — nothing repaints, so
                // consuming every hover move here must NOT schedule a frame.
                EventResult::ConsumedQuiet
            }
            Event::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } => match self.edge_at(*pos) {
                Some(col) => {
                    self.begin_drag(col, *pos);
                    EventResult::Consumed
                }
                None => EventResult::Ignored,
            },
            Event::MouseUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.in_header(*pos) => self.click_header(*pos),
            _ => EventResult::Ignored,
        }
    }

    fn in_header(&self, pos: Point) -> bool {
        let header_y = self.bounds.height - self.header_height;
        pos.y >= header_y && pos.y <= header_y + self.header_height
    }

    /// `pos` in content x.
    fn content_x(&self, pos: Point) -> f64 {
        pos.x + self.state.h_offset.get()
    }

    /// The column whose edge can be grabbed at `pos`.
    fn edge_at(&self, pos: Point) -> Option<usize> {
        if !self.in_header(pos) || !self.state.resizable.get() {
            return None;
        }
        let resizable = |col: usize| self.columns.get(col).is_some_and(|c| c.resizable);
        self.state.columns().grab(self.content_x(pos), resizable)
    }

    fn begin_drag(&mut self, col: usize, pos: Point) {
        let columns = self.state.columns();
        let widths = self.state.widths.borrow().clone();
        // SNAPSHOT every column's current width into overrides at
        // drag-start.  Without this, dragging one Remainder column
        // would leak space taken/given into the other Remainder
        // columns via re-distribution; the user expects only the
        // dragged edge to move.  Sized columns already had their
        // override (or are fixed) — pinning everything ensures
        // distribute_widths returns the same vector after the
        // drag for non-target columns.
        {
            let mut overs = self.state.column_overrides.borrow_mut();
            overs.resize(widths.len(), None);
            for (over, &w) in overs.iter_mut().zip(&widths) {
                over.get_or_insert(w);
            }
        }
        self.state.drag.set(Some(ColumnDrag {
            col,
            from: columns.along(col, self.content_x(pos)),
            width: widths[col],
            frozen: columns.frozen(),
        }));
        set_cursor_icon(CursorIcon::ResizeHorizontal);
        crate::animation::request_draw();
    }

    fn drag_edge(&mut self, drag: ColumnDrag, pos: Point) {
        set_cursor_icon(CursorIcon::ResizeHorizontal);
        let col = drag.col;
        let at = self.state.columns().along(col, self.content_x(pos));
        let mut overs = self.state.column_overrides.borrow_mut();
        if overs.len() <= col {
            overs.resize(col + 1, None);
        }
        overs[col] = Some((drag.width + (at - drag.from)).max(MIN_COL_W));
        crate::animation::request_draw();
    }

    fn click_header(&mut self, pos: Point) -> EventResult {
        let Some((col, local_x)) = self.state.columns().hit(self.content_x(pos)) else {
            return EventResult::Ignored;
        };
        let local_y = pos.y - (self.bounds.height - self.header_height);
        self.click_header_cell(col, local_x, local_y)
    }

    /// Tell the app that the header of `col` was clicked at this place in it.
    pub(super) fn click_header_cell(&self, col: usize, x: f64, y: f64) -> EventResult {
        let Some(clicked) = &mut *self.header_click.borrow_mut() else {
            return EventResult::Ignored;
        };
        let result = clicked(col, x, y);
        if result.is_consumed() {
            crate::animation::request_draw();
        }
        result
    }

    /// In the layout after a drag of a table that was frozen: when the drag
    /// left too little room to freeze any longer, go back to the left end.
    /// Runs once the scroll view is laid out in `area`, so the view's width is
    /// known, and lays it out again when it has to scroll.
    pub(super) fn settle_after_resize(&mut self, area: Size) {
        if std::mem::take(&mut self.thawed_by_drag)
            && self.state.columns().frozen() == 0
            && self.state.h_offset.replace(0.0) != 0.0
        {
            self.children[0].layout(area);
        }
    }
}
