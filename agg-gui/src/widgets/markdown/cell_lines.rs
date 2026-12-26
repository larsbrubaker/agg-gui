//! The lines of a `MarkdownView` table cell. A cell has one, or more where its
//! text has a line break (`line_breaks.rs`): each is then a cell of its own to
//! the code that draws it (`paint.rs`), hits its links (`cell_links.rs`) and
//! makes its fragments ([`MarkdownView::push_table_cell`]), with its own part
//! of the text, spans and images, aligned in the column by its own width.
//!
//! The lines are stacked in the middle of the row. The row is as tall as its
//! tallest cell, and a column as wide as its widest line.

use std::borrow::Cow;

use crate::geometry::Rect;
use crate::text::{measure_advance, measure_text_metrics};

use super::alignment::MarkdownAlign;
use super::cell_images::{LaidCellImage, CELL_IMAGE_PAD_Y};
use super::emphasis::CellSpan;
use super::html_form::image_label;
use super::selection::{FragmentPlace, SelectableFragment, SelectableKind};
use super::table_style::cell_content_x;
use super::{MarkdownRunStyle, MarkdownView};

/// A cell's text with its spans and images, or one line of it.
pub(super) type CellContent<'a> = (&'a str, &'a [CellSpan], &'a [LaidCellImage]);

/// [`CellContent`] of one line, whose spans and images are cut from the
/// cell's.
type LineContent<'a> = (&'a str, Cow<'a, [CellSpan]>, Cow<'a, [LaidCellImage]>);

/// Where a cell is, between its grid lines.
#[derive(Clone, Copy)]
pub(super) struct CellPlace {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) width: f64,
    pub(super) height: f64,
    pub(super) align: MarkdownAlign,
}

/// One line of a cell and where its content is.
pub(super) struct CellLine<'a> {
    /// Where it starts in the cell's text.
    pub(super) start: usize,
    text: &'a str,
    spans: Cow<'a, [CellSpan]>,
    images: Cow<'a, [LaidCellImage]>,
    /// The left edge of the content.
    pub(super) x: f64,
    /// The bottom and the height of the line, the whole row for a cell's only
    /// one.
    pub(super) y: f64,
    pub(super) height: f64,
}

impl CellLine<'_> {
    pub(super) fn content(&self) -> CellContent<'_> {
        (self.text, &self.spans, &self.images)
    }
}

impl MarkdownView {
    /// The parts of a cell's `content` between its line breaks. Only a view
    /// that shows HTML as text has a newline for a break.
    fn split_cell<'a>(&self, (text, spans, images): CellContent<'a>) -> Vec<LineContent<'a>> {
        if !self.html_as_text || !text.contains('\n') {
            return vec![(text, spans.into(), images.into())];
        }
        let mut start = 0;
        let mut lines = Vec::new();
        for line in text.split('\n') {
            let end = start + line.len();
            let cut = |span: &CellSpan| CellSpan {
                start: span.start.clamp(start, end) - start,
                end: span.end.clamp(start, end) - start,
                ..span.clone()
            };
            let spans = spans.iter().filter(|s| s.start < end && s.end > start);
            let mut images: Vec<_> = images
                .iter()
                .filter(|laid| (start..=end).contains(&laid.image.at))
                .cloned()
                .collect();
            for laid in &mut images {
                laid.image.at -= start;
            }
            lines.push((line, spans.map(cut).collect(), images.into()));
            start = end + 1;
        }
        lines
    }

    /// How far apart the text of two lines of a cell is, as in a paragraph.
    fn cell_line_step(&self) -> f64 {
        measure_text_metrics(&self.active_font(), "", self.font_size).line_height * 1.3
    }

    /// The height of one of several lines of a cell with `images` in it.
    fn cell_line_height(&self, images: &[LaidCellImage]) -> f64 {
        images
            .iter()
            .map(|image| image.height + CELL_IMAGE_PAD_Y * 2.0)
            .fold(self.cell_line_step(), f64::max)
    }

    /// The width of a cell's widest line.
    pub(super) fn cell_width(&self, content: CellContent<'_>) -> f64 {
        self.split_cell(content)
            .iter()
            .map(|(text, spans, images)| self.cell_content_width(text, spans, images))
            .fold(0.0, f64::max)
    }

    /// The height a cell needs: a row of text, or its tallest image with
    /// padding above and below, or its lines.
    pub(super) fn cell_height(&self, content: CellContent<'_>) -> f64 {
        let text_row_h = self.table_text_row_height();
        let lines = self.split_cell(content);
        if let [(_, _, images)] = lines.as_slice() {
            return images.iter().fold(text_row_h, |height, image| {
                height.max(image.height + CELL_IMAGE_PAD_Y * 2.0)
            });
        }
        let lines_h: f64 = lines
            .iter()
            .map(|(_, _, images)| self.cell_line_height(images))
            .sum();
        // The same room above and below as a row of one line has.
        lines_h + text_row_h - self.cell_line_step()
    }

    /// Each line of the cell at `place`, from the top.
    pub(super) fn cell_lines<'a>(
        &self,
        content: CellContent<'a>,
        place: CellPlace,
    ) -> Vec<CellLine<'a>> {
        let lines = self.split_cell(content);
        let several = lines.len() > 1;
        let heights: Vec<f64> = lines
            .iter()
            .map(|(_, _, images)| {
                if several {
                    self.cell_line_height(images)
                } else {
                    place.height
                }
            })
            .collect();
        let mut top = place.y + (place.height + heights.iter().sum::<f64>()) * 0.5;
        let mut next = 0;
        lines
            .into_iter()
            .zip(heights)
            .map(|((text, spans, images), height)| {
                top -= height;
                let start = next;
                next += text.len() + 1;
                let width = self.cell_content_width(text, &spans, &images);
                CellLine {
                    start,
                    text,
                    spans,
                    images,
                    x: place.x + cell_content_x(place.width, width, place.align),
                    y: if several { top } else { place.y },
                    height,
                }
            })
            .collect()
    }

    /// A table cell's selectable fragments, a newline between its lines.
    pub(super) fn push_table_cell(
        &mut self,
        content: CellContent<'_>,
        at: CellPlace,
        clip: Rect,
        place: FragmentPlace,
    ) {
        for (i, line) in self.cell_lines(content, at).iter().enumerate() {
            if i > 0 {
                self.selectable_text.push('\n');
            }
            self.push_cell_line(line, clip, place);
        }
    }

    /// One line's fragments: its text between its images and the images,
    /// separated by a space where the text has none.
    fn push_cell_line(&mut self, line: &CellLine<'_>, clip: Rect, place: FragmentPlace) {
        let (text, spans, images) = line.content();
        let mut pieces: Vec<(usize, Option<usize>)> = Vec::new();
        for range in MarkdownView::cell_text_pieces(text, images) {
            pieces.push((range.start, None));
        }
        for (k, image) in images.iter().enumerate() {
            pieces.push((image.image.at, Some(k)));
        }
        // An image sits before the text at its offset.
        pieces.sort_by_key(|(at, image)| (*at, image.is_none()));
        let text_pieces = MarkdownView::cell_text_pieces(text, images);
        let mut first = true;
        for (at, image) in pieces {
            if !first {
                self.push_word_gap();
            }
            first = false;
            match image {
                Some(k) => {
                    let image = &images[k];
                    let alt = &image.image.alt;
                    let label = image_label(alt);
                    self.push_fragment(SelectableFragment {
                        range: 0..0,
                        text: label.to_string(),
                        kind: SelectableKind::Image {
                            url: image.image.url.clone(),
                            alt: alt.clone(),
                            cache_idx: image.cache_idx,
                        },
                        text_x: line.x + self.cell_image_x(text, spans, images, k),
                        y: line.y + (line.height - image.height) * 0.5,
                        height: image.height,
                        width: image.width,
                        font_size: self.font_size,
                        run_style: MarkdownRunStyle::default(),
                        clip: Some(clip),
                        place,
                    });
                }
                None => {
                    let Some(range) = text_pieces.iter().find(|r| r.start == at) else {
                        continue;
                    };
                    let piece = &text[range.clone()];
                    self.push_fragment(SelectableFragment {
                        range: 0..0,
                        text: piece.to_string(),
                        kind: SelectableKind::TableCell,
                        text_x: line.x + self.cell_text_x(text, spans, images, range.start),
                        y: line.y,
                        height: line.height,
                        width: measure_advance(&self.active_font(), piece, self.font_size),
                        font_size: self.font_size,
                        run_style: MarkdownRunStyle::default(),
                        clip: Some(clip),
                        place,
                    });
                }
            }
        }
    }
}
