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
use super::links::Link;
use super::table_style::cell_content_x;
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
                        let content_w = self.cell_content_width(text, spans, images);
                        let tx = cx + cell_content_x(*width, content_w, align);
                        for span in spans {
                            let Some(link) = span.link.as_ref() else {
                                continue;
                            };
                            let x0 = tx + self.cell_text_x(text, spans, images, span.start);
                            let w = self.cell_prefix_width(text, spans, span.end)
                                - self.cell_prefix_width(text, spans, span.start);
                            if point_in_rect(pos, x0, cy, w, row_h) {
                                return Some(link);
                            }
                        }
                    }
                }
            }
        }
        None
    }
}
