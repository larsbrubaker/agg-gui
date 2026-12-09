//! Stock vector icons: small line-art icons agg-gui draws with paths, for the
//! few toolbar symbols Font Awesome 4.7 lacks.
//!
//! The UI's icons are Font Awesome glyphs (see the crate's icon rule); an icon
//! here exists only because the font has no equivalent.  Each one is a free
//! function `paint_*_icon(ctx, rect, color)` that fills `rect` (logical units,
//! agg-gui's Y-up space) in `color`, so it fits wherever a glyph would: a
//! `Button` shows one through [`Button::with_icon_painter`], which hands the
//! painter the button's text colour (theme text, its disabled fade included),
//! so the icon follows light and dark themes and every button state exactly
//! like a glyph label beside it.
//!
//! Like the Markdown toolbar's icons (`widgets/markdown_editing/toolbar_icons`),
//! straight edges are placed on whole device pixels at any scale: the device
//! scale is read from the context's transform, the origin is snapped, and every
//! coordinate is rounded in device units, with one line weight (one logical
//! pixel, rounded to whole device pixels) so the icon is crisp at 1x and 2x.
//!
//! [`Button::with_icon_painter`]: crate::widgets::Button::with_icon_painter

use crate::color::Color;
use crate::draw_ctx::{DrawCtx, FillRule};
use crate::geometry::Rect;

/// Where the "panel left" divider sits, as a fraction of the box's width.
const PANEL_LEFT_DIVIDER: f64 = 1.0 / 3.0;
/// Corner radius of the "panel left" box, in logical units.
const PANEL_LEFT_RADIUS: f64 = 2.0;

/// Draws the "panel left" icon (the sidebar toggle of VS Code and similar
/// editors): a rounded-rectangle outline filling `rect`, split by a vertical
/// divider a third of the way from its left edge, all in `color`.
///
/// `rect` is in the context's logical units (Y up).  The outline and the
/// divider are one logical pixel thick, rounded to whole device pixels, and
/// every straight edge lands on the device-pixel grid, so the icon stays sharp
/// at any device scale.  Nothing is drawn outside `rect` (beyond the at most
/// half-pixel shift of snapping to the grid), and nothing for an empty `rect`.
pub fn paint_panel_left_icon(ctx: &mut dyn DrawCtx, rect: Rect, color: Color) {
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return;
    }
    let t = ctx.transform();
    let s = if t.sx.abs() > 1e-6 {
        t.sx.abs()
    } else {
        crate::ux_scale::effective_scale()
    };
    ctx.save();
    // Whole device pixels from here on: snap the origin, then count in device units.
    ctx.snap_to_pixel();
    ctx.scale(1.0 / s, 1.0 / s);
    let x0 = (rect.x * s).round();
    let y0 = (rect.y * s).round();
    let w = ((rect.x + rect.width) * s).round() - x0;
    let h = ((rect.y + rect.height) * s).round() - y0;
    // One logical pixel, at least one device pixel (1x -> 1, 1.5x -> 2, 2x -> 2).
    let line = (s * 1.2).round().max(1.0);
    if w < 2.0 * line + 1.0 || h < 2.0 * line + 1.0 {
        // Too small for an outline with a hole: a solid box still reads as the icon's place.
        ctx.set_fill_color(color);
        ctx.begin_path();
        ctx.rect(x0, y0, w.max(0.0), h.max(0.0));
        ctx.fill();
        ctx.restore();
        return;
    }
    let radius = (PANEL_LEFT_RADIUS * s).round().min(w / 2.0).min(h / 2.0);
    ctx.set_fill_color(color);
    // The outline: the outer box with the inner box punched out.
    ctx.set_fill_rule(FillRule::EvenOdd);
    ctx.begin_path();
    ctx.rounded_rect(x0, y0, w, h, radius);
    ctx.rounded_rect(
        x0 + line,
        y0 + line,
        w - 2.0 * line,
        h - 2.0 * line,
        (radius - line).max(0.0),
    );
    ctx.fill();
    // The divider, between the inner top and bottom edges.
    ctx.set_fill_rule(FillRule::NonZero);
    let divider_x = x0 + (w * PANEL_LEFT_DIVIDER).round();
    ctx.begin_path();
    ctx.rect(divider_x, y0 + line, line, h - 2.0 * line);
    ctx.fill();
    ctx.restore();
}
