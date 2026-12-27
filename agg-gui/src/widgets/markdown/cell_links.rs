//! Links inside `MarkdownView` table cells (C#'s `TextLinkX` children of an
//! `AggTableCell`): where each linked run of a cell's text sits, for the
//! click and hover hit-test in `links.rs` and for the cell
//! introspection in `introspect.rs`.
//!
//! A cell's links are `link` spans of its `CellSpan`s (`emphasis.rs`,
//! written by `parse.rs`); `paint.rs` draws them in the accent colour,
//! underlined. Geometry follows the table paint: rows from the top, columns
//! shifted by the table's horizontal scroll and clipped to its viewport.

use crate::geometry::Point;

use super::cell_images::images_of;
use super::cell_lines::{CellLine, CellPlace};
use super::links::Link;
use super::{emphasis, point_in_rect, LayoutItem, MarkdownView};

/// The urls a cell's text links to, one per link, in order. The pieces of one
/// link (`[a **b**](u)`) are one.
pub(super) fn cell_link_urls(spans: &[emphasis::CellSpan]) -> Vec<String> {
    let mut links: Vec<&Link> = spans.iter().filter_map(|span| span.link.as_ref()).collect();
    links.dedup();
    links.iter().map(|link| link.url.clone()).collect()
}

impl MarkdownView {
    /// The table-cell link under `pos` (this view's coordinates).
    pub(super) fn table_link_at(&self, pos: Point) -> Option<&Link> {
        let pad = self.padding;
        for item in &self.items {
            let LayoutItem::Table {
                block_idx,
                rows,
                cell_styles,
                cell_images,
                aligns,
                y,
                row_heights,
                col_widths,
                line,
                viewport_width,
                content_width,
                ..
            } = item
            else {
                continue;
            };
            if pos.x < pad || pos.x > pad + viewport_width {
                continue;
            }
            let scroll_x = self.block_scroll_offset(*block_idx);
            let scrollbar_h = if content_width > viewport_width {
                super::BLOCK_SCROLLBAR_H + super::BLOCK_SCROLLBAR_GAP
            } else {
                0.0
            };
            let grid = super::table_grid::TableGrid {
                col_widths,
                row_heights,
                line: *line,
            };
            for (ri, row) in rows.iter().enumerate() {
                let row_h = row_heights.get(ri).copied().unwrap_or(0.0);
                let cy = y + scrollbar_h + grid.row_bottom(ri);
                for (ci, width) in col_widths.iter().enumerate() {
                    let cx = pad - scroll_x + grid.cell_left(ci);
                    if let Some(text) = row.get(ci) {
                        let spans = emphasis::cell_spans(cell_styles, ri, ci);
                        let images = images_of(cell_images, ri, ci);
                        let align = aligns.get(ci).copied().unwrap_or_default();
                        let at = CellPlace {
                            x: cx,
                            y: cy,
                            width: *width,
                            height: row_h,
                            align,
                        };
                        for line in self.cell_lines((text, spans, images), at) {
                            if let Some(start) = self.linked_text_at(&line, pos) {
                                return emphasis::link_at(spans, line.start + start);
                            }
                        }
                    }
                }
            }
        }
        None
    }

    /// Where the linked text of `line` that is under `pos` starts in it. Only a
    /// link is measured: where a span is takes the width of all before it, too
    /// much to ask for every span of a long cell at each move of the pointer.
    fn linked_text_at(&self, line: &CellLine<'_>, pos: Point) -> Option<usize> {
        let (text, spans, images) = line.content();
        let mut links = spans.iter().filter(|span| span.link.is_some());
        let hit = links.find(|span| {
            let x0 = line.x + self.cell_text_x(text, spans, images, span.start);
            let w = self.cell_prefix_width(text, spans, span.end)
                - self.cell_prefix_width(text, spans, span.start);
            point_in_rect(pos, x0, line.y, w, line.height)
        });
        hit.map(|span| span.start)
    }
}
