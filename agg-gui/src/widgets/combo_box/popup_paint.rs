//! Global ComboBox popup paint pass.
//!
//! Each `ComboBox::paint_global_overlay` enqueues a `ComboPopupRequest` for
//! its open dropdown; `paint_global_combo_popups` is invoked from `App::paint`
//! after the regular tree walk and after `paint_global_overlays`, so popups
//! always paint on top of the rest of the UI (including modals).
//!
//! The panel rounds by the installed popup-menu style's radius
//! (`menu::current_menu_style`), as agg-sharp's DropDownList popup shares
//! `ThemeConfig.MenuPopupRadius` with PopupMenu.
//!
//! The request's `x` / `y` are the list's left at the drawn box edge it
//! hangs from (`combo_box/popup_frame.rs`): the list spans `y..y + popup_h`
//! opening up and `y - popup_h..y` opening down. A list centred on its
//! selection as it opened is scrolled a part row past `first_item`
//! (`scroll_frac`); the part rows at its ends are clipped to the panel. A list
//! with more rows past an end fades there as a `ScrollView` does
//! (`EdgeFades`), with its highlighted rows painted over the fade.
//!
//! Coordinates in the request are root LOGICAL space (unlifted layout
//! space) — the drain pass runs while App's effective-scale CTM and the
//! on-screen keyboard's lift translate are still active, so logical x/y map
//! to on-screen physical pixels naturally (no double-scaling on HiDPI, no
//! double lift). On-screen clamps use
//! [`visible_root_rect`](crate::widget::visible_root_rect).

use super::{
    submit_combo_popup_internal, ComboPopupRequest, COMBO_POPUP_QUEUE, CURRENT_COMBO_VIEWPORT,
    ITEM_H, PAD_X, SCROLLBAR_W,
};
use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::geometry::Size;
use crate::widget::{paint_subtree, Widget};
use crate::widgets::menu::current_menu_style;
use crate::widgets::scrollbar::paint_prepared_scrollbar;
use crate::widgets::{
    current_scroll_style, current_scroll_visibility, Label, ScrollBarVisibility, ScrollView,
};

use super::item_enabled::request_row_disabled;
use super::lazy_fonts::apply_row_font;

/// Corner radius of a highlighted row, inset 2 px inside the panel so the
/// panel's rounded corners never cut it: the radius a popup-menu row's
/// highlight uses (`menu::paint::paint_item_row_bg`).
const ROW_RADIUS: f64 = 3.0;

pub(crate) fn submit_combo_popup(request: ComboPopupRequest) {
    submit_combo_popup_internal(request);
}

pub(crate) fn current_combo_viewport() -> Option<Size> {
    CURRENT_COMBO_VIEWPORT.with(|v| v.get())
}

pub(crate) fn begin_combo_popup_frame(viewport: Size) {
    CURRENT_COMBO_VIEWPORT.with(|v| v.set(Some(viewport)));
    COMBO_POPUP_QUEUE.with(|q| q.borrow_mut().clear());
}

pub(crate) fn paint_global_combo_popups(ctx: &mut dyn DrawCtx) {
    let requests = COMBO_POPUP_QUEUE.with(|q| q.borrow_mut().drain(..).collect::<Vec<_>>());
    if requests.is_empty() {
        return;
    }

    ctx.save();
    ctx.reset_clip();
    for request in requests {
        paint_combo_popup(ctx, request);
    }
    ctx.restore();
}

fn paint_combo_popup(ctx: &mut dyn DrawCtx, request: ComboPopupRequest) {
    let v = ctx.visuals();
    // agg-sharp rounds a DropDownList popup by the same theme radius a
    // PopupMenu panel uses (`ThemeConfig.MenuPopupRadius`); here that is the
    // popup-menu style the host installed.
    let radius = current_menu_style().radius;
    let popup_y = if request.opens_up {
        request.y
    } else {
        request.y - request.popup_h
    };

    // Opaque backing first. Some widget fills are intentionally subtle; the
    // popup itself must always obscure the content underneath.
    ctx.set_fill_color(v.window_fill);
    ctx.begin_path();
    ctx.rounded_rect(request.x, popup_y, request.width, request.popup_h, radius);
    ctx.fill();

    let st = request.state_style;
    ctx.set_fill_color(st.popup_fill.unwrap_or(v.widget_bg));
    ctx.begin_path();
    ctx.rounded_rect(request.x, popup_y, request.width, request.popup_h, radius);
    ctx.fill();

    let has_scroll = request.item_count > request.visible_count;
    let text_w = if has_scroll {
        (request.width - SCROLLBAR_W - 4.0).max(0.0)
    } else {
        request.width
    };

    // Borrow the shared item-label vec for the duration of the popup
    // paint.  Painting through `paint_subtree(label, ctx)` keeps each
    // Label's backbuffer cache hot — text is rasterised once and the
    // bitmap is blitted on subsequent frames, instead of the prior
    // raw `ctx.fill_text` per item per frame.
    let mut labels = request.item_labels.borrow_mut();
    // A part row shows at each end of a list scrolled off the row grid.
    let part_row = request.scroll_frac > 0.0;
    if part_row {
        ctx.save();
        ctx.clip_rect(request.x, popup_y, request.width, request.popup_h);
    }
    let last =
        (request.first_item + request.visible_count + usize::from(part_row)).min(labels.len());
    let rows = request.first_item..last;
    let fades = EdgeFades::of(&request);
    // Stepping with the arrow keys keeps the highlighted row at the list's
    // edge, so a faded list paints its highlighted rows over the fade: the row
    // a click or Enter picks always reads at full strength.
    let over_fades = |idx: usize| fades.is_some() && row_highlighted(&request, idx);
    for idx in rows.clone().filter(|&idx| !over_fades(idx)) {
        paint_row(ctx, &request, &mut labels[idx], idx, popup_y, text_w);
    }
    if let Some(fades) = &fades {
        fades.paint(ctx, &request, popup_y, radius, text_w);
        for idx in rows.filter(|&idx| over_fades(idx)) {
            paint_row(ctx, &request, &mut labels[idx], idx, popup_y, text_w);
        }
    }
    if part_row {
        ctx.restore();
    }
    drop(labels);

    if let Some(scrollbar) = request.scrollbar {
        paint_prepared_scrollbar(ctx, scrollbar);
    }

    ctx.set_stroke_color(v.widget_stroke);
    ctx.set_line_width(1.0);
    ctx.begin_path();
    ctx.rounded_rect(request.x, popup_y, request.width, request.popup_h, radius);
    ctx.stroke();

    paint_item_hover_tooltip(ctx, &request, popup_y);
}

/// Whether row `idx` is painted as the selected or the hovered one; the arrow
/// keys' highlight is the hovered row (`combo_box/keyboard.rs`).
fn row_highlighted(request: &ComboPopupRequest, idx: usize) -> bool {
    !request_row_disabled(&request.disabled_items, idx)
        && (request.selected == Some(idx) || request.hovered_item == Some(idx))
}

/// Paint option `idx`: its highlight, if it has one, and its `label`.
fn paint_row(
    ctx: &mut dyn DrawCtx,
    request: &ComboPopupRequest,
    label: &mut Label,
    idx: usize,
    popup_y: f64,
    text_w: f64,
) {
    let v = ctx.visuals();
    let st = request.state_style;
    let item_y = row_y(request, popup_y, idx - request.first_item);
    let disabled = request_row_disabled(&request.disabled_items, idx);
    let is_selected = !disabled && request.selected == Some(idx);
    let is_hovered = !disabled && request.hovered_item == Some(idx);
    if is_selected || is_hovered {
        let bg = if is_selected {
            v.accent
        } else {
            st.item_hover_fill.unwrap_or(v.widget_bg_hovered)
        };
        ctx.set_fill_color(bg);
        ctx.begin_path();
        ctx.rounded_rect(
            request.x + 2.0,
            item_y + 1.0,
            text_w - 4.0,
            ITEM_H - 2.0,
            ROW_RADIUS,
        );
        ctx.fill();
    }

    // The first paint of a row (and its first after a refresh) is what
    // asks for its own font, so rows never scrolled into view never cost
    // one (`combo_box/lazy_fonts.rs`).
    if let Some(change) = request.lazy_fonts.as_ref().and_then(|l| l.resolve(idx)) {
        apply_row_font(
            label,
            change,
            &request.font,
            request.font_size,
            request.label_w,
        );
    }
    let item_text = st.item_text.unwrap_or(v.text_color);
    label.set_color(if disabled {
        item_text.with_alpha(request.disabled_label_alpha as f32 / 255.0)
    } else if is_selected {
        Color::white()
    } else if is_hovered {
        st.item_hover_text.unwrap_or(item_text)
    } else {
        item_text
    });
    // Translate the ctx so the Label paints at its desired global
    // popup position.  Label's own paint routes through its
    // backbuffer cache via `paint_subtree`, so glyph rasterisation
    // is shared across frames and per-item-font preview combos
    // stay snappy.
    let lh = label.bounds().height;
    let ly = item_y + (ITEM_H - lh) * 0.5;
    ctx.save();
    ctx.translate(request.x + PAD_X, ly);
    paint_subtree(label, ctx);
    ctx.restore();
}

/// The fewest rows in view that still fade: with fewer, a fade would cover
/// most of what shows.
const MIN_FADED_ROWS: usize = 3;

/// The fades that dissolve the rows into the panel at each end with more rows
/// past it, in the installed scroll style's `fade_size` and `fade_strength`,
/// as `ScrollView` does.
struct EdgeFades {
    above: bool,
    below: bool,
    size: f64,
    strength: f32,
}

impl EdgeFades {
    /// The fades `request`'s list shows, or `None`. Only while scroll bars are
    /// always visible: the fade stops at the gutter the bar stands in.
    fn of(request: &ComboPopupRequest) -> Option<Self> {
        let style = current_scroll_style();
        let fades = Self {
            // A list at its end is always on the row grid (`centre_index`
            // clamps to it), so a last row in view only in part still counts
            // as more below.
            above: request.first_item > 0 || request.scroll_frac > 0.0,
            below: request.first_item + request.visible_count < request.item_count,
            // Two fades longer than half the list meet in its middle.
            size: style.fade_size.min(request.popup_h * 0.5),
            strength: style.fade_strength.clamp(0.0, 1.0) as f32,
        };
        let shows = current_scroll_visibility() == ScrollBarVisibility::AlwaysVisible
            && request.visible_count >= MIN_FADED_ROWS
            && (fades.above || fades.below)
            && fades.size > 0.5
            && fades.strength > 0.001;
        shows.then_some(fades)
    }

    /// Paint them across the list's first `text_w`, up to the scroll bar.
    fn paint(
        &self,
        ctx: &mut dyn DrawCtx,
        request: &ComboPopupRequest,
        popup_y: f64,
        radius: f64,
        text_w: f64,
    ) {
        let (x, size, strength) = (request.x, self.size, self.strength);
        // The colour the panel shows: its fill over the opaque backing.
        let v = ctx.visuals();
        let fill = request.state_style.popup_fill.unwrap_or(v.widget_bg);
        let shown = v.window_fill.lerp(fill, fill.a).with_alpha(1.0);

        ctx.save();
        // The fade's strips are square; the panel's corners are not.
        ctx.begin_path();
        ctx.rounded_rect(x, popup_y, request.width, request.popup_h, radius);
        ctx.clip_path();
        if self.above {
            let y = popup_y + request.popup_h - size;
            ScrollView::fill_v_gradient(ctx, shown, strength, x, y, text_w, size, false);
        }
        if self.below {
            ScrollView::fill_v_gradient(ctx, shown, strength, x, popup_y, text_w, size, true);
        }
        ctx.restore();
    }
}

/// Bottom of the `row`th row from the top of the list's rows in view.
fn row_y(request: &ComboPopupRequest, popup_y: f64, row: usize) -> f64 {
    popup_y + request.popup_h - (row as f64 + 1.0) * ITEM_H + request.scroll_frac
}

/// Paint the per-item hover tooltip (from `ComboBox::with_item_tooltips`)
/// beside the hovered row.  Painted immediately (no hover delay) because the
/// dropdown is already an explicit, transient interaction — unlike the
/// wander-prone main canvas the `Tooltip` widget's 500 ms delay protects.
fn paint_item_hover_tooltip(ctx: &mut dyn DrawCtx, request: &ComboPopupRequest, popup_y: f64) {
    let Some((text, font)) = &request.hover_tooltip else {
        return;
    };
    let Some(hovered) = request.hovered_item else {
        return;
    };
    // Only rows currently scrolled into view can anchor a tooltip.
    let in_view = request.visible_count + usize::from(request.scroll_frac > 0.0);
    if hovered < request.first_item || hovered >= request.first_item + in_view {
        return;
    }
    let v = ctx.visuals();
    const FONT_SIZE: f64 = 12.0;
    const PAD: f64 = 7.0;
    const GAP: f64 = 6.0;
    ctx.set_font(std::sync::Arc::clone(font));
    ctx.set_font_size(FONT_SIZE);
    let text_w = ctx.measure_text(text).map(|m| m.width).unwrap_or(0.0);
    let panel_w = text_w + PAD * 2.0;
    let panel_h = FONT_SIZE * 1.5 + PAD * 2.0 - 4.0;

    let row = hovered - request.first_item;
    let item_y = row_y(request, popup_y, row);
    let mut px = request.x + request.width + GAP;
    let mut py = item_y + (ITEM_H - panel_h) * 0.5;
    // Keep on-screen (the visible part of root space, which the keyboard
    // lift shifts): fall back to the popup's left side, clamp vertically.
    if let Some(viewport) = current_combo_viewport() {
        let vis = crate::widget::visible_root_rect(viewport);
        let (left, bottom) = (vis.x + 4.0, vis.y + 4.0);
        if px + panel_w > vis.x + vis.width - 4.0 {
            px = (request.x - GAP - panel_w).max(left);
        }
        py = py.clamp(bottom, (vis.y + vis.height - panel_h - 4.0).max(bottom));
    }

    ctx.set_fill_color(Color::rgba(0.0, 0.0, 0.0, 0.20));
    ctx.begin_path();
    ctx.rounded_rect(px + 1.0, py - 1.0, panel_w, panel_h, 4.0);
    ctx.fill();
    ctx.set_fill_color(v.window_fill);
    ctx.begin_path();
    ctx.rounded_rect(px, py, panel_w, panel_h, 4.0);
    ctx.fill();
    ctx.set_stroke_color(v.widget_stroke);
    ctx.set_line_width(1.0);
    ctx.begin_path();
    ctx.rounded_rect(px, py, panel_w, panel_h, 4.0);
    ctx.stroke();
    ctx.set_fill_color(v.text_color);
    ctx.fill_text(text, px + PAD, py + PAD - 1.0);
}
