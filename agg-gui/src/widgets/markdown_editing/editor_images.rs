//! The rich editor's images as a host meets them: which one is under a point
//! ([`RichMarkdownEditWidget::image_at`]), asking for one again
//! ([`RichMarkdownEditWidget::reload_image`]) and the icon one shows until it
//! loads ([`RichMarkdownEditWidget::set_link_placeholder_icon`]).  With the
//! host's own loader (`set_remote_image_loader`) these let a host load a
//! picture only once the user has clicked it: its loader refuses the rest, and
//! a click asks again for the one under it.  They cover an image in a text
//! block, in a table cell and in a Raw block, which its rendered host shows
//! (`raw_hosts`).  The images themselves are `image_cache`'s.

use crate::geometry::Point;
use crate::icon_image::IconImage;

use super::block::RichBlockKind;
use super::block_painter::{RichImage, RichLayout};
use super::document_view::placeholder_line;
use super::edit_widget::RichMarkdownEditWidget;
use super::inline::{InlineAtom, InlineAtomKind};
use crate::widgets::markdown::gray_to_color;

impl RichMarkdownEditWidget {
    /// The url, as the markdown writes it, of the image drawn at `position`
    /// (the widget's own coordinates), loaded or still a placeholder.
    pub fn image_at(&self, position: Point) -> Option<String> {
        let view = &self.state.view;
        if view.laid_out_count() != self.state.document().blocks.len() {
            return None;
        }
        let point = self.state.to_view(position);
        let index = (0..view.laid_out_count()).find(|&i| {
            view.block_bounds(i)
                .is_some_and(|b| point.y >= b.y && point.y <= b.y + b.height)
        })?;
        if self.state.document().blocks[index].kind == RichBlockKind::Raw {
            let host = self.shared.hosts.borrow().placed_at(index)?;
            return host.image_at(point);
        }
        let in_block = Point::new(point.x, point.y - view.origin_of(index)?);
        let lines = match view.layout_of(index)? {
            RichLayout::Table(table) => {
                let caret = table.hit_test(in_block);
                &table.cell(caret.row, caret.column).ok()?.lines
            }
            RichLayout::Text(layout) => &layout.lines,
        };
        let atom: &InlineAtom = lines
            .iter()
            .flat_map(|line| &line.fragments)
            .filter(|f| {
                in_block.x >= f.x
                    && in_block.x <= f.x + f.width
                    && in_block.y >= f.baseline
                    && in_block.y <= f.baseline + f.ascent
            })
            .find_map(|f| f.atom.as_ref())
            .filter(|atom| atom.kind == InlineAtomKind::Image)?;
        let url = self.shared.images.borrow().url_of(atom);
        (!url.trim().is_empty()).then_some(url)
    }

    /// Forgets what came of loading the image the markdown writes as `url` and
    /// asks for it again when it is next drawn, wherever the document shows it;
    /// the other images keep theirs.  A failed load is otherwise final.  The
    /// document, its selection and its undo history are untouched.
    pub fn reload_image(&mut self, url: &str) {
        self.shared.images.borrow_mut().forget(url);
        self.shared.hosts.borrow().reload_image(url);
        crate::animation::request_draw();
    }

    /// Shows `icon` for an image until it loads (the viewer's
    /// `with_link_placeholder_icon`), in the text's colour, instead of a
    /// shaded box.  Set it before the document: a Raw block already rendered
    /// keeps what it has until its host is next rebuilt.
    pub fn set_link_placeholder_icon(&mut self, icon: Option<IconImage>) {
        self.shared
            .hosts
            .borrow_mut()
            .set_placeholder_icon(icon.clone());
        *self.shared.placeholder_icon.borrow_mut() = icon;
        crate::animation::request_draw();
    }

    /// The placeholder icon as an image filling the square an unloaded image
    /// takes, centred at its own size so it draws pixel for pixel.
    pub(super) fn placeholder_image(&self) -> Option<RichImage> {
        let icon = self.shared.placeholder_icon.borrow().clone()?;
        let scale = crate::device_scale::device_scale();
        let (raster, width, height) = icon.raster_at_scale(scale)?;
        let mut pixels = raster.as_ref().clone();
        gray_to_color(&mut pixels, self.colors.caret);
        // `as` saturates; a text line is far below u32's range.
        let line = (placeholder_line(self.state.style()?) * scale).round() as u32;
        let side = line.max(width).max(height);
        let (left, top) = ((side - width) / 2, (side - height) / 2);
        let mut square = vec![0; side as usize * side as usize * 4];
        for (row, source) in pixels.chunks_exact(width as usize * 4).enumerate() {
            let start = ((top as usize + row) * side as usize + left as usize) * 4;
            square[start..start + source.len()].copy_from_slice(source);
        }
        Some(RichImage {
            data: std::sync::Arc::new(square),
            width: side,
            height: side,
        })
    }
}
