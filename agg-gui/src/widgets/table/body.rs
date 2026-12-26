//! `TableBody` — the virtualised, scrollable body of a `Table`.
//!
//! This private widget is wrapped in a `ScrollView` by `TableBuilder::build`
//! and registered as the single child of `Table`.  It renders only the rows
//! visible in the current scroll viewport, keeping large row counts cheap.
//! Which row is where comes from [`crate::grid`], and where the columns are
//! painted from `columns.rs`.

use std::sync::Arc;

use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult, MouseButton};
use crate::geometry::{Point, Rect, Size};
use crate::grid::{lines_in, LineSizes};
use crate::layout_props::WidgetBase;
use crate::text::Font;
use crate::widget::Widget;

use super::columns::Columns;
use super::config::CellInfo;
use super::header::{COVERING_EDGE_ALPHA, COVERING_EDGE_WIDTH};
use super::keyboard::{outline_row, BodyKeyboard};
use super::state::TableState;

// ── TableBody (private, virtualised) ────────────────────────────────────────

pub(super) struct TableBody {
    pub(super) bounds: Rect,
    pub(super) children: Vec<Box<dyn Widget>>,
    pub(super) font: Arc<Font>,
    pub(super) state: TableState,
    pub(super) keyboard: Option<BodyKeyboard>,
}

impl TableBody {
    /// The row and column at a body position (Y-up); `None` past the last of
    /// either, and without columns. An edge belongs to the row below it and
    /// the column right of it, whose pixels are painted there.
    fn cell_at(&self, pos: Point) -> Option<(usize, usize)> {
        let row = self.state.rows.borrow().at(self.bounds.height - pos.y)?;
        let (col, _) = self.state.columns().hit(pos.x)?;
        Some((row, col))
    }

    fn paint_rows(&self, ctx: &mut dyn DrawCtx, columns: &Columns) {
        let v = ctx.visuals();
        if columns.is_empty() {
            return;
        }
        let total_h = self.bounds.height;
        let total_w = columns.total();
        // Asked before anything is borrowed: it is the app's.
        let outlined = self.state.keyboard.as_ref().and_then(|k| k.outlined());
        let rows = self.state.rows.borrow();
        if rows.count() == 0 {
            return;
        }

        let vp = self.state.viewport_cell.get();
        let visible_top = vp.y.max(0.0);
        let visible_bottom = (vp.y + vp.height).min(total_h);

        let striped = self.state.striped.get();
        let overline_pred = self.state.overline_pred.borrow();
        let selection_pred = self.state.selection_pred.borrow();
        let hovered_row = self.state.hovered_row.get();

        let mut painter_opt = self.state.cell_painter.borrow_mut();

        // Half a pixel past the bottom edge, so a row starting right on it is
        // painted too.
        for row in lines_in(&*rows, visible_top, visible_bottom + 0.5) {
            let (i, h) = (row.line, row.size);
            let row_y_yup = total_h - row.start - h;
            let selected = selection_pred.as_ref().map(|p| p(i)).unwrap_or(false);

            let fill = |ctx: &mut dyn DrawCtx, color: Color| {
                ctx.set_fill_color(color);
                ctx.begin_path();
                if let Some(bands) = self.state.bands {
                    ctx.rounded_rect(
                        0.,
                        row_y_yup,
                        total_w,
                        h,
                        bands.radius.min(total_w.min(h) * 0.5),
                    );
                } else {
                    ctx.rect(0., row_y_yup, total_w, h);
                }
                ctx.fill();
            };
            if selected {
                fill(ctx, v.selection_bg);
            } else if let Some(bands) = self.state.bands {
                fill(ctx, bands.fills[i % 2]);
            } else if striped && i % 2 == 0 {
                fill(ctx, Color::rgba(0.5, 0.5, 0.5, 0.07));
            }
            // Hover highlight — drawn ON TOP of striping so the user sees
            // the affordance even on a striped row, but UNDER selection
            // so the selection colour wins when both apply (it would be
            // visually noisy to mix a hover tint into a selected row).
            if !selected && hovered_row == Some(i) {
                fill(ctx, Color::rgba(v.accent.r, v.accent.g, v.accent.b, 0.10));
            }

            if let Some(pred) = overline_pred.as_ref() {
                if pred(i) {
                    ctx.set_stroke_color(v.accent);
                    ctx.set_line_width(1.5);
                    ctx.begin_path();
                    ctx.move_to(0.0, row_y_yup + h);
                    ctx.line_to(total_w, row_y_yup + h);
                    ctx.stroke();
                }
            }

            if let Some(painter) = painter_opt.as_mut() {
                for cell in columns.cells() {
                    let info = CellInfo {
                        row: i,
                        col: cell.col,
                        rect: Rect::new(cell.x, row_y_yup, cell.width, h),
                        selected,
                        visuals: &v,
                        font: &self.font,
                    };
                    ctx.save();
                    ctx.clip_rect(cell.clip_x, row_y_yup, cell.clip_width, h);
                    painter(&info, ctx);
                    ctx.restore();
                }
            }

            if outlined == Some(i) {
                let corner = |b: super::RowBands| b.radius.min(total_w.min(h) * 0.5);
                let radius = self.state.bands.map_or(0.0, corner);
                outline_row(ctx, Rect::new(0.0, row_y_yup, total_w, h), radius);
            }
        }

        // Vertical column dividers spanning the visible band. A banded table
        // has none but the frozen edge, while columns are scrolled under it.
        let line = |alpha: f32| Color::rgba(v.separator.r, v.separator.g, v.separator.b, alpha);
        let visible_top_yup = total_h - visible_bottom;
        let visible_bot_yup = total_h - visible_top;
        for edge in columns.edges() {
            let covering = columns.covers_some() && columns.is_frozen_edge(edge);
            if self.state.bands.is_some() && !covering {
                continue;
            }
            let (alpha, width) = if covering {
                (COVERING_EDGE_ALPHA, COVERING_EDGE_WIDTH)
            } else {
                (0.4, 1.0)
            };
            ctx.set_stroke_color(line(alpha));
            ctx.set_line_width(width);
            ctx.begin_path();
            ctx.move_to(edge.x, visible_top_yup);
            ctx.line_to(edge.x, visible_bot_yup);
            ctx.stroke();
        }
    }
}

impl Widget for TableBody {
    fn type_name(&self) -> &'static str {
        "TableBody"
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

    // The body, not the `Table`, takes focus: see `keyboard.rs`.
    fn is_focusable(&self) -> bool {
        self.keyboard.is_some()
    }
    fn focus_id(&self) -> Option<crate::focus::FocusId> {
        self.keyboard.as_ref().and_then(|k| k.focus_id())
    }
    fn widget_base(&self) -> Option<&WidgetBase> {
        self.keyboard.as_ref().map(|k| &k.base)
    }
    fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
        self.keyboard.as_mut().map(|k| &mut k.base)
    }

    fn layout(&mut self, available: Size) -> Size {
        // Body content width = sum of column widths.  When that exceeds
        // the viewport width, the ScrollView wrapping us turns on
        // horizontal scrolling.  Falling back to `available.width` keeps
        // the body sensible on the very first frame before
        // `Table::layout` has had a chance to publish widths.
        let widths = self.state.widths.borrow();
        let sum_w: f64 = widths.iter().sum();
        drop(widths);
        let w = if sum_w > 0.0 { sum_w } else { available.width };
        let w = self.state.drag.get().map_or(w, |d| w.max(d.content_w));
        let total_h = self.state.rows.borrow().total_height().max(1.0);
        self.bounds = Rect::new(0.0, 0.0, w, total_h);
        Size::new(w, total_h)
    }

    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        let columns = self.state.columns();
        ctx.save();
        self.state.paint_scrolled_from(ctx);
        self.paint_rows(ctx, &columns);
        ctx.restore();
    }

    fn on_event(&mut self, event: &Event) -> EventResult {
        let keyboard = self.keyboard.as_mut();
        if let Some(result) = keyboard.and_then(|k| k.on_event(event, &self.state)) {
            return result;
        }

        // Always track hover, even when sense_click is off — the hover
        // tint is a visual affordance that works independently of click
        // handling (matches how rows in egui glow on hover regardless
        // of sense).
        if let Event::MouseMove { pos } = event {
            let new_hover = self.cell_at(*pos).map(|(row, _)| row);
            let prev = self.state.hovered_row.get();
            if prev != new_hover {
                self.state.hovered_row.set(new_hover);
                crate::animation::request_draw();
            }
            // Don't consume — allow ScrollView wheel handling etc. to
            // continue receiving the event.
        }

        if !self.state.sense_click.get() {
            return EventResult::Ignored;
        }
        if let Event::MouseUp {
            pos,
            button: MouseButton::Left,
            ..
        } = event
        {
            if let Some((row, col)) = self.cell_at(*pos) {
                if let Some(cb) = self.state.on_row_click.borrow_mut().as_mut() {
                    cb(row, col);
                }
                // Selection / "checked" toggles drive visual changes
                // a layer above us; we cannot tell from here whether
                // anything changed, so always schedule a frame.  This
                // mirrors the `request_draw` policy other interactive
                // widgets in the project follow.
                crate::animation::request_draw();
                return EventResult::Consumed;
            }
        }
        EventResult::Ignored
    }
}
