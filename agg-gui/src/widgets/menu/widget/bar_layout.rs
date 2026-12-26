//! Where a [`MenuBar`] puts its titles: side by side in a horizontal bar,
//! stacked in a vertical one. `bar.rs` calls this from `layout` and
//! `set_bounds`; painting, hit-testing, the open menu's anchor, the
//! [`MenuTitle`](super::MenuTitle) children and what a screen reader is told
//! all read the title rects placed here.
//!
//! A vertical bar stacks its titles from the top of its own bounds. The height
//! a parent offers says nothing about where that top is: the bar asks for only
//! the height its titles need, and a parent may give it that, or more, without
//! laying it out again.

use super::super::super::geometry::{effective_metrics, DEFAULT_FONT_SIZE};
use super::super::MenuOrientation;
use super::MenuBar;
use crate::geometry::{Rect, Size};

impl MenuBar {
    /// Sizes and places the titles, and returns the size the bar asks for.
    pub(super) fn layout_titles(&mut self, available: Size) -> Size {
        match self.orientation {
            MenuOrientation::Horizontal | MenuOrientation::HorizontalBottom => {
                // Scale each button's width by the same factor the text
                // grew, so the label keeps the same slack on touch as on
                // desktop and the button hit-rect always contains its text.
                let wscale = self.effective_font_size() / DEFAULT_FONT_SIZE;
                let bar_h = self.bar_height();
                let mut x = 0.0;
                for menu in &mut self.menus {
                    let width = (menu.label.chars().count() as f64 * 8.0 + 22.0).max(52.0) * wscale;
                    menu.rect = Rect::new(x, 0.0, width, bar_h);
                    x += width;
                }
                self.sync_title_children();
                // Fit-width mode leaves room for sibling chrome.
                let report_w = if self.fit_width { x } else { available.width };
                Size::new(report_w, bar_h)
            }
            MenuOrientation::Vertical => {
                let row_h = effective_metrics().vertical_row_h;
                for menu in &mut self.menus {
                    menu.rect.height = row_h;
                }
                let used_h = self.menus.len() as f64 * row_h;
                // Most parents set the bounds after this, which places the
                // titles again. The `App` sets its root's bounds first and
                // leaves them, so bounds already set count here, even ones too
                // short for all the titles: the last fall off the bottom.
                let top = match self.bounds.height > 0.0 {
                    true => self.bounds.height,
                    false => used_h,
                };
                self.stack_titles(top, available.width);
                Size::new(available.width, used_h)
            }
        }
    }

    /// Places a vertical bar's titles again for the bounds just set. They keep
    /// the row height `layout_titles` chose; a horizontal bar's titles stay.
    pub(super) fn place_titles_in_bounds(&mut self) {
        if self.orientation == MenuOrientation::Vertical {
            self.stack_titles(self.bounds.height, self.bounds.width);
        }
    }

    /// Stacks the titles down from `top` (Y-up: highest local Y first), each
    /// `width` wide and as tall as its rect already is, with their children.
    fn stack_titles(&mut self, top: f64, width: f64) {
        let mut y = top;
        for menu in &mut self.menus {
            y -= menu.rect.height;
            menu.rect = Rect::new(0.0, y, width, menu.rect.height);
        }
        self.sync_title_children();
    }
}
