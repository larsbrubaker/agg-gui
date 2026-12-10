//! Painting [`DocumentTabs`]: the strip's background, each tab where it is
//! shown (the lifted one last, above the others), and the + button. The look
//! is described in the header of `document_tabs.rs`.

use std::sync::Arc;

use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::geometry::Rect;
use crate::icon_font::{PLUS, XMARK};
use crate::text::Font;
use crate::theme::Visuals;

use super::{document_surface, DocumentTabs, PAD_X};

/// Font Awesome 4.7 `circle`: the unsaved-changes dot.
const DOT: char = '\u{F111}';
/// Size of the × and + glyphs.
const ICON_SIZE: f64 = 12.0;
/// Size of the unsaved-changes dot.
const DOT_SIZE: f64 = 8.0;

impl DocumentTabs {
    pub(super) fn paint_strip(&mut self, ctx: &mut dyn DrawCtx) {
        if let Some(menu) = &mut self.menu {
            menu.sync_root_origin(ctx);
        }
        let v = ctx.visuals();
        let (w, h) = (self.bounds.width, self.bounds.height);
        fill_rect(ctx, Rect::new(0.0, 0.0, w, h), v.top_bar_bg);
        fill_rect(ctx, Rect::new(0.0, 0.0, w, 1.0), v.separator);
        ctx.save();
        ctx.clip_rect(0.0, 0.0, w, h);
        let lifted = self.drag.map(|d| d.from);
        for i in 0..self.slots.len() {
            // Tabs scrolled out of sight cost nothing.
            let seen = self
                .tab_rect(i)
                .is_some_and(|r| r.x + r.width > 0.0 && r.x < w);
            if seen && Some(i) != lifted {
                self.paint_tab(ctx, &v, i, false);
            }
        }
        if let Some(i) = lifted {
            self.paint_tab(ctx, &v, i, true);
        }
        if self.new_button {
            self.paint_plus(ctx, &v);
        }
        ctx.restore();
    }

    fn paint_tab(&self, ctx: &mut dyn DrawCtx, v: &Visuals, index: usize, lifted: bool) {
        let (Some(r), Some(tab), Some(slot)) = (
            self.tab_rect(index),
            self.tabs.get(index),
            self.slots.get(index),
        ) else {
            return;
        };
        let hovered = self.hover == Some(index);
        if lifted {
            // Opaque, so the tabs it passes over do not show through.
            fill_rect(ctx, r, v.top_bar_bg);
        }
        if tab.active {
            fill_rect(ctx, r, document_surface(v));
            fill_rect(ctx, Rect::new(r.x, r.height - 2.0, r.width, 2.0), v.accent);
        } else if hovered || lifted {
            fill_rect(ctx, r, v.widget_bg_hovered.with_alpha(0.5));
        }
        // A hairline between tabs.
        fill_rect(
            ctx,
            Rect::new(r.x + r.width - 1.0, 6.0, 1.0, r.height - 12.0),
            v.separator,
        );
        let color = if tab.active && !tab.preview {
            v.text_color
        } else {
            v.text_dim
        };
        ctx.set_fill_color(color);
        let font = if tab.preview {
            &self.italic_font
        } else {
            &self.font
        };
        let drawn_w = text_left(
            ctx,
            font,
            self.font_size,
            &slot.title,
            r.x + PAD_X,
            r.height / 2.0,
        );
        if tab.missing {
            // Struck through: the file is gone from disk.
            fill_rect(
                ctx,
                Rect::new(r.x + PAD_X, (r.height / 2.0).round(), drawn_w, 1.0),
                color,
            );
        }
        let Some(c) = self.close_rect(index) else {
            return;
        };
        let (cx, cy) = (c.x + c.width / 2.0, c.y + c.height / 2.0);
        if hovered && self.hover_close {
            ctx.set_fill_color(v.widget_bg_hovered);
            ctx.begin_path();
            ctx.rounded_rect(c.x, c.y, c.width, c.height, 4.0);
            ctx.fill();
        }
        if tab.dirty && !hovered {
            ctx.set_fill_color(v.text_color);
            text_centered(ctx, &self.font, DOT_SIZE, DOT, cx, cy);
        } else if hovered || tab.active || tab.dirty {
            ctx.set_fill_color(if hovered { v.text_color } else { v.text_dim });
            text_centered(ctx, &self.font, ICON_SIZE, XMARK, cx, cy);
        }
    }

    fn paint_plus(&self, ctx: &mut dyn DrawCtx, v: &Visuals) {
        let plus = self.plus_rect();
        if self.hover_plus {
            fill_rect(ctx, plus, v.widget_bg_hovered.with_alpha(0.5));
        }
        ctx.set_fill_color(if self.hover_plus {
            v.text_color
        } else {
            v.text_dim
        });
        text_centered(
            ctx,
            &self.font,
            ICON_SIZE,
            PLUS,
            plus.x + plus.width / 2.0,
            plus.height / 2.0,
        );
    }
}

/// Fill a plain rectangle.
fn fill_rect(ctx: &mut dyn DrawCtx, rect: Rect, color: Color) {
    ctx.set_fill_color(color);
    ctx.begin_path();
    ctx.rect(rect.x, rect.y, rect.width, rect.height);
    ctx.fill();
}

/// Draw `text` with its left edge at `x`, its glyphs vertically centred on
/// `cy`; returns the width drawn.
fn text_left(
    ctx: &mut dyn DrawCtx,
    font: &Arc<Font>,
    size: f64,
    text: &str,
    x: f64,
    cy: f64,
) -> f64 {
    ctx.set_font(Arc::clone(font));
    ctx.set_font_size(size);
    match ctx.measure_text(text) {
        Some(m) => {
            ctx.fill_text(text, x, cy - (m.ascent - m.descent) / 2.0);
            m.width
        }
        None => 0.0,
    }
}

/// Draw the glyph `icon` centred on `(cx, cy)`.
fn text_centered(ctx: &mut dyn DrawCtx, font: &Arc<Font>, size: f64, icon: char, cx: f64, cy: f64) {
    let text = icon.to_string();
    ctx.set_font(Arc::clone(font));
    ctx.set_font_size(size);
    if let Some(m) = ctx.measure_text(&text) {
        ctx.fill_text(&text, cx - m.width / 2.0, cy - (m.ascent - m.descent) / 2.0);
    }
}
