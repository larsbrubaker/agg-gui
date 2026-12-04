//! Where the suggestion strip sits and how it draws; its content is
//! [`super::strip`].
//!
//! - **Gboard**: the strip takes the toolbar row above the keys (the row
//!   that holds the microphone, `voice_paint.rs`). While the field has a
//!   strip the row is there whether or not a voice provider is registered.
//!   The microphone keeps its slot at the row's right end, as on Gboard,
//!   so voice input stays one tap away while words are suggested; the three
//!   word slots share the rest. While a dictation has something to say
//!   (its status line), the status line takes the row instead of the words.
//! - **iPhone**: the predictive bar above the keys, three equal slots
//!   across the full width with thin dividers between them; the microphone
//!   stays in the strip below the keys.
//!
//! The slots tile the row with no gap between them or the keys below (the
//! keys' hit areas fill the panel under the row, `hit.rs`), so every touch
//! in the row belongs to a slot. An empty slot takes the touch and does
//! nothing. Words that don't fit shrink to the slot, as the status line
//! does. Called from [`super::layout_paint`], which records the slots as
//! painted keys for the hit-tester.

use crate::draw_ctx::DrawCtx;
use crate::geometry::Rect;

use super::key::{KeyAction, KeyCap, PaintedKey};
use super::layouts::LayoutFamily;
use super::strip::Slot;
use super::style::Style;

/// The three slot rectangles, left to right, filling `area` (the row less
/// the microphone's slot, where it has one).
pub(super) fn slot_rects(area: Rect) -> [Rect; 3] {
    let w = area.width / 3.0;
    [0.0, 1.0, 2.0].map(|i| {
        // The last slot ends exactly on the area's right edge.
        let x = area.x + w * i;
        let right = if i < 2.0 {
            area.x + w * (i + 1.0)
        } else {
            area.x + area.width
        };
        Rect::new(x, area.y, right - x, area.height)
    })
}

/// Paint the strip's slots into `area` and return them as painted keys,
/// the first at index `first_index` of the painted keys (to tell which one
/// is pressed).
pub(super) fn paint_strip(
    ctx: &mut dyn DrawCtx,
    area: Rect,
    slots: &[Slot; 3],
    family: LayoutFamily,
    pressed: Option<usize>,
    first_index: usize,
    style: &Style,
) -> Vec<PaintedKey> {
    let rects = slot_rects(area);
    let mut painted = Vec::with_capacity(3);
    for (i, (rect, slot)) in rects.iter().zip(slots).enumerate() {
        let is_pressed = pressed == Some(first_index + i) && *slot != Slot::Empty;
        if is_pressed {
            let inset = (rect.height * 0.12).min(4.0);
            ctx.set_fill_color(style.key_face_bg_pressed);
            ctx.begin_path();
            ctx.rounded_rect(
                rect.x + inset,
                rect.y + inset,
                rect.width - 2.0 * inset,
                rect.height - 2.0 * inset,
                style.key_corner_radius,
            );
            ctx.fill();
        }
        if let Some(label) = slot.label() {
            paint_label(ctx, *rect, &label, slot.bold(), style);
        }
        // An empty slot is a slot too: its tap does nothing (`strip::tap`).
        painted.push(PaintedKey {
            rect: *rect,
            hit: *rect,
            action: KeyAction::Suggestion(i as u8),
            cap: KeyCap::Text(slot.label().unwrap_or_default()),
        });
    }
    paint_dividers(ctx, &rects, family, style);
    painted
}

/// The thin lines between slots: the iPhone's, and Gboard's fainter ones.
fn paint_dividers(ctx: &mut dyn DrawCtx, rects: &[Rect; 3], family: LayoutFamily, style: &Style) {
    let (fraction, color) = match family {
        LayoutFamily::Ios => (0.5, style.util_key_bg),
        LayoutFamily::Gboard => (0.4, style.panel_top_border),
    };
    ctx.set_stroke_color(color);
    ctx.set_line_width(1.0);
    for rect in &rects[1..] {
        let h = rect.height * fraction;
        let y = rect.y + (rect.height - h) / 2.0;
        ctx.begin_path();
        ctx.move_to(rect.x, y);
        ctx.line_to(rect.x, y + h);
        ctx.stroke();
    }
}

/// Draw `label` centred in `rect`, in bold for the pending autocorrect,
/// shrunk to fit.
fn paint_label(ctx: &mut dyn DrawCtx, rect: Rect, label: &str, bold: bool, style: &Style) {
    ctx.save();
    if bold {
        if let Some(font) = crate::font_settings::current_system_bold_font() {
            ctx.set_font(font);
        }
    }
    let room = rect.width * 0.9;
    let mut size = style.utility_font_size;
    ctx.set_font_size(size);
    if let Some(width) = ctx.measure_text(label).map(|m| m.width) {
        let width = if width > room && width > 0.0 {
            size *= room / width;
            ctx.set_font_size(size);
            room
        } else {
            width
        };
        ctx.set_fill_color(style.key_face_text);
        ctx.fill_text(
            label,
            rect.x + (rect.width - width) / 2.0,
            rect.y + rect.height / 2.0 - size * 0.3,
        );
    }
    ctx.restore();
}
