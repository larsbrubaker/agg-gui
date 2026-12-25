//! `Checkbox` — a boolean toggle with a label.
//!
//! # Composition
//!
//! The checkbox label is rendered through a [`Label`] child with backbuffer
//! caching enabled (the default).  The box + checkmark are drawn directly via
//! path commands; only the text goes through the Label path.
//!
//! ```text
//! Checkbox (box + checkmark drawn via paths)
//!   └── Label (text, backbuffered)
//! ```
//!
//! # Size
//!
//! The geometry is chosen when the box is built, from
//! [`selection_control_size`]: egui's 16 box (the default) or agg-sharp's
//! classic 12 box in a 20 wide slot, sized to its label's height
//! (`CheckBoxViewText`). The classic box draws the same look scaled to its
//! size, as agg-sharp's `SelectionControlStyle.DrawCheckBox` does: radius,
//! border and tick widths are the 16 box's times `box / 16`, the border and
//! tick never thinner than 1.
//!
//! A disabled box ([`Checkbox::with_enabled`]) ignores input and draws its
//! box at 40% opacity (agg-gui's non-interactive dim, which
//! `SelectionControlStyle` copies).
//!
//! The values a user can tune live in [`CheckboxProps`], which the inspector
//! lists and edits through reflection (the companion-props pattern on
//! `Widget::as_reflect`, with the `reflect` feature). A box bound with
//! [`Checkbox::with_state_cell`] reads the cell instead, so an inspector edit
//! of `checked` shows only on an unbound box.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use crate::access::{AccessAction, AccessActionKind, AccessNode, AccessRole, AccessToggled};
use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult, Key, MouseButton};
use crate::geometry::{Rect, Size};
use crate::layout_props::{HAnchor, Insets, VAnchor, WidgetBase};
use crate::selection_control_size::{
    selection_control_size, SelectionControlSize, CLASSIC_CHECK_BOX_WIDTH, LEADING_PAD,
};
use crate::text::Font;
use crate::widget::Widget;
use crate::widgets::label::Label;

const BOX_SIZE: f64 = 16.0;
const FOCUS_PAD: f64 = 2.0;
const GAP: f64 = 8.0;
const BOX_STROKE_WIDTH: f64 = 1.5;
/// agg-gui's opacity for a control that is not interactive.
const DISABLED_OPACITY: f32 = 0.4;

/// Inspector-visible properties of a [`Checkbox`]: its companion props (the
/// pattern on `Widget::as_reflect`).
#[cfg_attr(feature = "reflect", derive(bevy_reflect::Reflect))]
#[derive(Clone, Debug, Default)]
pub struct CheckboxProps {
    pub checked: bool,
    pub font_size: f64,
    /// Explicit label colour override; `None` → follow active visuals.
    pub label_color: Option<Color>,
}

/// A boolean toggle with a square box and a text label.
pub struct Checkbox {
    bounds: Rect,
    /// `children[0]` is the [`Label`] that renders the text — composed as a
    /// real child so the framework's paint walk handles it.
    children: Vec<Box<dyn Widget>>,
    base: WidgetBase,
    font: Arc<Font>,
    pub props: CheckboxProps,
    /// When set, this cell is the authoritative checked state.  `paint` reads
    /// from it and `toggle` writes to it so the checkbox stays in sync with
    /// external state changes (e.g. a window's close button setting it to false).
    state_cell: Option<Rc<Cell<bool>>>,
    hovered: bool,
    focused: bool,
    on_change: Option<Box<dyn FnMut(bool)>>,
    /// When set and it returns `true`, the box renders a horizontal dash
    /// (egui's indeterminate/tri-state look) instead of a checkmark. This only
    /// affects appearance; clicking still toggles `checked`. Used for
    /// "check/uncheck all" controls whose state depends on a group of boxes.
    indeterminate_fn: Option<Box<dyn Fn() -> bool>>,
    /// Tracked label text — used for empty-check during layout and to rebuild
    /// the Label child when font size changes.
    label_text: String,
    /// The classic agg-sharp geometry, chosen at construction.
    classic: bool,
    enabled: bool,
}

impl Checkbox {
    pub fn new(label: impl Into<String>, font: Arc<Font>, checked: bool) -> Self {
        let label_text: String = label.into();
        let font_size = crate::font_settings::default_font_size_or(14.0);
        let label_widget = Label::new(&label_text, Arc::clone(&font)).with_font_size(font_size);
        Self {
            bounds: Rect::default(),
            children: vec![Box::new(label_widget)],
            base: WidgetBase::new(),
            font,
            props: CheckboxProps {
                checked,
                font_size,
                label_color: None,
            },
            state_cell: None,
            hovered: false,
            focused: false,
            on_change: None,
            indeterminate_fn: None,
            label_text,
            classic: selection_control_size() == SelectionControlSize::Classic,
            enabled: true,
        }
    }

    pub fn with_font_size(mut self, size: f64) -> Self {
        self.props.font_size = size;
        self.children[0] =
            Box::new(Label::new(&self.label_text, Arc::clone(&self.font)).with_font_size(size));
        self
    }
    pub fn with_label_color(mut self, c: Color) -> Self {
        self.props.label_color = Some(c);
        self
    }

    /// Bind checked state to a shared cell.
    ///
    /// When set, `paint` reads from the cell (so external changes — e.g. a
    /// window's close button — are reflected immediately), and `toggle` writes
    /// to it so both directions stay in sync.
    pub fn with_state_cell(mut self, cell: Rc<Cell<bool>>) -> Self {
        self.state_cell = Some(cell);
        self
    }

    pub fn with_margin(mut self, m: Insets) -> Self {
        self.base.margin = m;
        self
    }
    pub fn with_h_anchor(mut self, h: HAnchor) -> Self {
        self.base.h_anchor = h;
        self
    }
    pub fn with_v_anchor(mut self, v: VAnchor) -> Self {
        self.base.v_anchor = v;
        self
    }
    pub fn with_min_size(mut self, s: Size) -> Self {
        self.base.min_size = s;
        self
    }
    pub fn with_max_size(mut self, s: Size) -> Self {
        self.base.max_size = s;
        self
    }

    /// Enable or disable the box (C#'s `Enabled`). A disabled box ignores
    /// the pointer and keys and draws its box dimmed.
    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Whether the box takes input.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Enable or disable the box; see [`with_enabled`](Self::with_enabled).
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.hovered = false;
        }
    }

    /// The box's rect in widget-local coordinates (Y-up), as laid out.
    pub fn box_rect(&self) -> Rect {
        let h = self.bounds.height;
        if self.classic {
            let size = 1.2 * CLASSIC_CHECK_BOX_WIDTH;
            // C#'s Math.Round is banker's rounding.
            let bottom = ((h - size) / 2.0).round_ties_even();
            Rect::new(LEADING_PAD, bottom, size, size)
        } else {
            Rect::new(FOCUS_PAD, (h - BOX_SIZE) * 0.5, BOX_SIZE, BOX_SIZE)
        }
    }

    pub fn on_change(mut self, cb: impl FnMut(bool) + 'static) -> Self {
        self.on_change = Some(Box::new(cb));
        self
    }

    /// Drive the indeterminate (tri-state) appearance from a closure.
    ///
    /// When the closure returns `true` the box shows a horizontal dash instead
    /// of a checkmark, mirroring egui's `Checkbox::indeterminate`. The closure
    /// is evaluated every paint, so it can reflect live aggregate state (e.g. a
    /// "check all" box that is indeterminate when only some children are set).
    pub fn with_indeterminate_fn(mut self, f: impl Fn() -> bool + 'static) -> Self {
        self.indeterminate_fn = Some(Box::new(f));
        self
    }

    /// Returns whether the box should currently render as indeterminate.
    #[inline]
    fn is_indeterminate(&self) -> bool {
        self.indeterminate_fn.as_ref().is_some_and(|f| f())
    }

    pub fn checked(&self) -> bool {
        self.props.checked
    }
    pub fn set_checked(&mut self, v: bool) {
        self.props.checked = v;
    }

    fn toggle(&mut self) {
        let new_val = !self.effective_checked();
        self.props.checked = new_val;
        if let Some(ref cell) = self.state_cell {
            cell.set(new_val);
        }
        if let Some(cb) = self.on_change.as_mut() {
            cb(new_val);
        }
    }

    /// Returns the authoritative checked state: the cell value if bound, else
    /// the internal `checked` field.
    #[inline]
    fn effective_checked(&self) -> bool {
        if let Some(ref cell) = self.state_cell {
            cell.get()
        } else {
            self.props.checked
        }
    }

    /// agg-sharp's `CheckBoxViewText` layout: a slot twice
    /// `CheckBoxWidth` wide, then the label, the whole as tall as the label.
    fn layout_classic(&mut self, available: Size) -> Size {
        let slot = CLASSIC_CHECK_BOX_WIDTH * 2.0;
        let label_avail_w = (available.width - slot).max(0.0);
        let s = self.children[0].layout(Size::new(label_avail_w, available.height));
        self.children[0].set_bounds(Rect::new(slot, 0.0, s.width, s.height));
        let w = slot + s.width;
        let h = s.height;
        self.bounds = Rect::new(0.0, 0.0, w, h);
        Size::new(w, h)
    }

    fn unchecked_colors(v: &crate::theme::Visuals, hovered: bool) -> (Color, Color) {
        let luma = v.bg_color.r * 0.299 + v.bg_color.g * 0.587 + v.bg_color.b * 0.114;
        if luma < 0.5 {
            let fill = if hovered { v.widget_bg } else { v.window_fill };
            (fill, Color::rgba(1.0, 1.0, 1.0, 0.34))
        } else {
            let fill = if hovered {
                v.widget_bg_hovered
            } else {
                v.widget_bg
            };
            (fill, v.widget_stroke)
        }
    }
}

impl Widget for Checkbox {
    crate::widgets::widget_as_any!();
    fn is_enabled(&self) -> bool {
        self.enabled
    }
    /// The inspector's `enabled` row: [`Checkbox::set_enabled`].
    fn try_set_enabled(&mut self, enabled: bool) -> bool {
        self.set_enabled(enabled);
        true
    }
    fn type_name(&self) -> &'static str {
        "Checkbox"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, b: Rect) {
        self.bounds = b;
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }

    #[cfg(feature = "reflect")]
    fn as_reflect(&self) -> Option<&dyn bevy_reflect::Reflect> {
        Some(&self.props)
    }
    #[cfg(feature = "reflect")]
    fn as_reflect_mut(&mut self) -> Option<&mut dyn bevy_reflect::Reflect> {
        Some(&mut self.props)
    }

    fn margin(&self) -> Insets {
        self.base.margin
    }
    fn widget_base(&self) -> Option<&WidgetBase> {
        Some(&self.base)
    }
    fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
        Some(&mut self.base)
    }
    fn h_anchor(&self) -> HAnchor {
        self.base.h_anchor
    }
    fn v_anchor(&self) -> VAnchor {
        self.base.v_anchor
    }
    fn min_size(&self) -> Size {
        self.base.min_size
    }
    fn max_size(&self) -> Size {
        self.base.max_size
    }

    fn is_focusable(&self) -> bool {
        self.enabled
    }

    fn access_node(&self) -> Option<AccessNode> {
        let toggled = if self.is_indeterminate() {
            AccessToggled::Mixed
        } else {
            crate::widgets::access_toggled(self.effective_checked())
        };
        Some(
            AccessNode::new(AccessRole::CheckBox)
                .with_name(self.label_text.as_str())
                .with_toggled(toggled)
                .with_children_folded()
                .with_action(AccessActionKind::Click),
        )
    }
    fn perform_access_action(&mut self, action: &AccessAction, _part: Option<u64>) -> bool {
        if *action != AccessAction::Click {
            return false;
        }
        self.toggle();
        true
    }

    fn layout(&mut self, available: Size) -> Size {
        if self.classic {
            return self.layout_classic(available);
        }
        let box_slot_w = BOX_SIZE + FOCUS_PAD * 2.0;
        // On a phone the row is at least a finger's height; the box and
        // label centre in it.
        let h = (BOX_SIZE + FOCUS_PAD * 2.0)
            .max(self.props.font_size * 1.25)
            .max(crate::input_profile::touch_target_min());
        let label_avail_w = (available.width - box_slot_w - GAP).max(0.0);
        let s = self.children[0].layout(Size::new(label_avail_w, h));
        let lx = if self.label_text.is_empty() {
            box_slot_w
        } else {
            box_slot_w + GAP
        };
        let ly = (h - s.height) * 0.5;
        self.children[0].set_bounds(Rect::new(lx, ly, s.width, s.height));
        let natural_w = if self.label_text.is_empty() {
            box_slot_w
        } else {
            box_slot_w + GAP + s.width
        };
        let w = natural_w.min(available.width);
        self.bounds = Rect::new(0.0, 0.0, w, h);
        Size::new(w, h)
    }

    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        let v = ctx.visuals();
        let r = self.box_rect();
        let (box_x, box_y, size) = (r.x, r.y, r.width);
        // The 16 box's lengths scaled to this one (1 for egui's box).
        let unit = size / BOX_SIZE;
        let dim = |c: Color| {
            if self.enabled {
                c
            } else {
                c.with_alpha(c.a * DISABLED_OPACITY)
            }
        };

        // Focus ring
        if self.focused && self.enabled {
            ctx.set_stroke_color(v.accent_focus);
            ctx.set_line_width(2.0);
            ctx.begin_path();
            ctx.rounded_rect(box_x - 1.5, box_y - 1.5, size + 3.0, size + 3.0, 4.0);
            ctx.stroke();
        }

        let checked = self.effective_checked();
        let indeterminate = self.is_indeterminate();
        // The indeterminate state renders with the "on" (accent) fill, matching
        // our checked look, so it reads as a partial selection rather than empty.
        let filled = checked || indeterminate;
        let radius = 3.0 * unit;

        // Box background
        let (unchecked_bg, unchecked_border) = Self::unchecked_colors(&v, self.hovered);
        let bg = if filled { v.accent } else { unchecked_bg };
        ctx.set_fill_color(dim(bg));
        ctx.begin_path();
        ctx.rounded_rect(box_x, box_y, size, size, radius);
        ctx.fill();

        // Box border
        let border = if filled {
            v.widget_stroke_active
        } else {
            unchecked_border
        };
        let border_width = (BOX_STROKE_WIDTH * unit).max(1.0);
        // egui's box keeps its 3 radius on the border; the classic box takes
        // the half stroke off it, as SelectionControlStyle does.
        let border_radius = if self.classic {
            radius - border_width * 0.5
        } else {
            radius
        };
        ctx.set_stroke_color(dim(border));
        ctx.set_line_width(border_width);
        ctx.begin_path();
        let stroke_inset = border_width * 0.5;
        ctx.rounded_rect(
            box_x + stroke_inset,
            box_y + stroke_inset,
            size - border_width,
            size - border_width,
            border_radius,
        );
        ctx.stroke();

        // Mark — coordinates in Y-up space (origin = box bottom-left).
        // Indeterminate takes visual priority: draw a horizontal dash rather
        // than the checkmark, matching egui's tri-state look.
        let mark_width = (2.0 * unit).max(1.0);
        if indeterminate {
            ctx.set_stroke_color(dim(Color::white()));
            ctx.set_line_width(mark_width);
            ctx.begin_path();
            ctx.move_to(box_x + 3.0 * unit, box_y + size * 0.5);
            ctx.line_to(box_x + size - 3.0 * unit, box_y + size * 0.5);
            ctx.stroke();
        } else if checked {
            ctx.set_stroke_color(dim(Color::white()));
            ctx.set_line_width(mark_width);
            ctx.begin_path();
            ctx.move_to(box_x + 3.0 * unit, box_y + size * 0.55);
            ctx.line_to(box_x + size * 0.42, box_y + size * 0.28);
            ctx.line_to(box_x + size - 3.0 * unit, box_y + size * 0.75);
            ctx.stroke();
        }

        // Label colour — child paints itself via the framework's tree walk.
        let label_color = self.props.label_color.unwrap_or(v.text_color);
        self.children[0].set_label_color(label_color);
    }

    fn on_event(&mut self, event: &Event) -> EventResult {
        if !self.enabled {
            return EventResult::Ignored;
        }
        match event {
            Event::MouseMove { pos } => {
                let was = self.hovered;
                self.hovered = self.hit_test(*pos);
                if was != self.hovered {
                    crate::animation::request_draw();
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }
            Event::MouseDown {
                button: MouseButton::Left,
                ..
            } => EventResult::Consumed,
            Event::MouseUp {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                if self.hit_test(*pos) {
                    self.toggle();
                    crate::animation::request_draw();
                }
                EventResult::Consumed
            }
            Event::KeyDown {
                key: Key::Char(' '),
                ..
            } => {
                self.toggle();
                crate::animation::request_draw();
                EventResult::Consumed
            }
            Event::FocusGained => {
                let was = self.focused;
                self.focused = true;
                if !was {
                    crate::animation::request_draw();
                    EventResult::Consumed
                } else {
                    EventResult::Ignored
                }
            }
            Event::FocusLost => {
                let was = self.focused;
                self.focused = false;
                if was {
                    crate::animation::request_draw();
                    EventResult::Consumed
                } else {
                    EventResult::Ignored
                }
            }
            _ => EventResult::Ignored,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FONT_BYTES: &[u8] = include_bytes!("../../../demo/assets/CascadiaCode.ttf");

    fn test_font() -> Arc<Font> {
        Arc::new(Font::from_slice(FONT_BYTES).expect("font"))
    }

    #[test]
    fn no_indeterminate_fn_reads_false() {
        let cb = Checkbox::new("x", test_font(), false);
        assert!(!cb.is_indeterminate());
    }

    #[test]
    fn indeterminate_fn_drives_visual_state() {
        let flag = Rc::new(Cell::new(true));
        let f = Rc::clone(&flag);
        let cb = Checkbox::new("x", test_font(), false).with_indeterminate_fn(move || f.get());
        assert!(cb.is_indeterminate());
        flag.set(false);
        assert!(!cb.is_indeterminate());
    }

    #[test]
    fn click_still_toggles_while_indeterminate() {
        // Indeterminate only affects appearance; toggling must still work.
        let cb = Checkbox::new("x", test_font(), false).with_indeterminate_fn(|| true);
        let mut cb = cb;
        assert!(!cb.effective_checked());
        cb.toggle();
        assert!(cb.effective_checked());
    }
}
