//! What a [`Table`] paints itself: its header, and the bands that go on below
//! the last row. The rows are the body's (`body.rs`).
//!
//! The header paints in content space, moved by the sideways offset and
//! clipped to its strip, so it lines up with the body; `columns.rs` says where
//! each column is.

use super::columns::{ColumnEdge, Columns};
use super::config::{HeaderInfo, TableRows};
use super::Table;
use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::geometry::Rect;
use crate::theme::Visuals;

/// Line width of the frozen edge while columns are scrolled under it.
pub(super) const COVERING_EDGE_WIDTH: f64 = 1.5;
/// Its least opacity.
pub(super) const COVERING_EDGE_ALPHA: f32 = 0.6;

impl Table {
    /// Continue the bands below the last row. They belong to the viewport,
    /// outside the scrollable body.
    pub(super) fn paint_extended_bands(&self, ctx: &mut dyn DrawCtx, columns: &Columns) {
        let Some(bands) = self.state.bands.filter(|b| b.extend) else {
            return;
        };
        let TableRows::Homogeneous { count, height } = *self.state.rows.borrow() else {
            return;
        };
        let header_y = self.bounds.height - self.header_height;
        let vp = self.state.viewport_cell.get();
        let width = columns.total();
        if height >= 1. && width > 0. && height * (count as f64) < vp.height {
            ctx.save();
            ctx.clip_rect(0., header_y - vp.height, vp.width, vp.height);
            for i in count..(vp.height / height).ceil() as usize {
                ctx.begin_path();
                ctx.rounded_rect(
                    -columns.offset(),
                    header_y - (i + 1) as f64 * height,
                    width,
                    height,
                    bands.radius.min(width.min(height) * 0.5),
                );
                ctx.set_fill_color(bands.fills[i % 2]);
                ctx.fill();
            }
            ctx.restore();
        }
    }

    pub(super) fn paint_header(&self, ctx: &mut dyn DrawCtx, columns: &Columns, v: &Visuals) {
        let header_y = self.bounds.height - self.header_height;
        let h = self.header_height;
        let viewport_w = self.bounds.width;

        // Header background spans the visible viewport width — the
        // backdrop is always opaque even when the table content is
        // wider than the viewport.
        ctx.set_fill_color(Color::rgba(0.5, 0.5, 0.5, 0.10));
        ctx.begin_path();
        ctx.rect(0.0, header_y, viewport_w, h);
        ctx.fill();

        // Header bottom border.
        ctx.set_stroke_color(v.separator);
        ctx.set_line_width(1.0);
        ctx.begin_path();
        ctx.move_to(0.0, header_y);
        ctx.line_to(viewport_w, header_y);
        ctx.stroke();

        // Clip and translate so column-cell painters and separators draw
        // in CONTENT space (origin = leftmost column edge) but render
        // only within the visible header strip.
        ctx.save();
        ctx.clip_rect(0.0, header_y, viewport_w, h);
        ctx.translate(-columns.offset(), 0.0);
        self.state.note_scrolled_from(ctx);

        // Per-column header painters.
        if let Some(painter) = self.header_painter.borrow_mut().as_mut() {
            for cell in columns.cells() {
                let info = HeaderInfo {
                    col: cell.col,
                    rect: Rect::new(cell.x, header_y, cell.width, h),
                    visuals: v,
                    font: &self.font,
                };
                ctx.save();
                ctx.clip_rect(cell.clip_x, header_y, cell.clip_width, h);
                painter(&info, ctx);
                ctx.restore();
            }
        }

        // Vertical column separators across the header.
        for edge in columns.edges() {
            self.paint_header_edge(ctx, columns, edge, v);
        }
        ctx.restore();
    }

    /// The separator at a column's edge. A resizable one gets a slightly
    /// stronger line so users can see where to grab.
    fn paint_header_edge(
        &self,
        ctx: &mut dyn DrawCtx,
        columns: &Columns,
        edge: ColumnEdge,
        v: &Visuals,
    ) {
        let header_y = self.bounds.height - self.header_height;
        let is_resizable =
            self.columns.get(edge.col).is_some_and(|c| c.resizable) && self.state.resizable.get();
        let is_active = self.state.drag.get().is_some_and(|d| d.col == edge.col);
        let is_covering = columns.covers_some() && columns.is_frozen_edge(edge);
        let line = |alpha: f32| Color::rgba(v.separator.r, v.separator.g, v.separator.b, alpha);
        let own = if is_resizable { 0.9 } else { v.separator.a };
        ctx.set_stroke_color(if is_active {
            v.accent
        } else if is_covering {
            line(own.max(COVERING_EDGE_ALPHA))
        } else {
            line(own)
        });
        ctx.set_line_width(if is_active {
            2.0
        } else if is_covering {
            COVERING_EDGE_WIDTH
        } else {
            1.0
        });
        ctx.begin_path();
        ctx.move_to(edge.x, header_y);
        ctx.line_to(edge.x, header_y + self.header_height);
        ctx.stroke();
    }
}
