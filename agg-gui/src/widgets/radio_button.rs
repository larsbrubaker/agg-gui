//! `RadioButton` — one standalone radio option, exclusive with the radio
//! buttons that share its parent (agg-sharp's `Gui/RadioButton/RadioButton.cs`).
//!
//! [`RadioGroup`](super::RadioGroup) draws all of its options inside one
//! widget, so an option cannot be named, found, laid out or disabled on its
//! own. A `RadioButton` is a widget per option: put several in any container
//! and checking one unchecks the others (C#'s `UncheckSiblings`, which walks
//! `Parent.Children`).
//!
//! # How siblings are unchecked
//!
//! A widget cannot reach its siblings while it handles an event (its parent
//! is borrowed by the dispatch walk). So a click checks the button and
//! *posts* itself ([`WidgetId`]) as the pending check; the dispatch walk in
//! `widget/tree.rs` settles it one level up, where the parent is in hand
//! ([`settle_pending_check`]): every other `RadioButton` child is unchecked,
//! then the clicked button's `checked_state_changed` and `on_click`
//! callbacks run. This is C#'s order (`Checked = true` unchecks the siblings,
//! raises `CheckedStateChanged`, then the `Click` handlers run), and it all
//! happens inside the same dispatch, so a click callback already sees its
//! siblings unchecked.
//!
//! Code that checks a button programmatically uses [`check_child`] on the
//! parent (the counterpart of C#'s `radioButton.Checked = true`);
//! [`RadioButton::set_checked`] changes only the button it is called on.
//!
//! ```text
//! RadioButton (circle drawn via paths)
//!   └── Label (text, backbuffered)
//! ```
//!
//! The circle's size is chosen when the button is built, from
//! [`selection_control_size`]: egui's 14 circle (the default) or agg-sharp's
//! classic 10 circle in an 11 square with a 10 gap before the label
//! (`RadioCircleWidget`, `RadioButtonView`), the row as tall as the larger of
//! the square and the label. The classic border is
//! `max(1, 1.5 * radius / 8)` wide, inset by half of it, as agg-sharp's
//! `SelectionControlStyle.DrawRadio` draws it.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use crate::access::{AccessAction, AccessActionKind, AccessNode, AccessRole};
use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult, Key, MouseButton};
use crate::geometry::{Point, Rect, Size};
use crate::layout_props::{HAnchor, Insets, VAnchor, WidgetBase};
use crate::selection_control_size::{
    selection_control_size, SelectionControlSize, CLASSIC_RADIO_BOX_WIDTH, CLASSIC_RADIO_LABEL_GAP,
};
use crate::text::Font;
use crate::widget::{Widget, WidgetId};
use crate::widgets::label::Label;

/// Outer circle radius (matches `RadioGroup`'s dot).
const DOT_R: f64 = 7.0;
/// Room around the circle for its stroke and the focus ring.
const FOCUS_PAD: f64 = 2.0;
const GAP: f64 = 8.0;

thread_local! {
    /// The radio button whose click is waiting for its parent to uncheck
    /// its siblings and run its callbacks.
    static PENDING_CHECK: Cell<Option<WidgetId>> = const { Cell::new(None) };
}

/// A single radio option with a text label. See the module docs.
pub struct RadioButton {
    bounds: Rect,
    /// `children[0]` is the [`Label`] that renders the text.
    children: Vec<Box<dyn Widget>>,
    base: WidgetBase,
    font: Arc<Font>,
    label_text: String,
    font_size: f64,
    checked: bool,
    /// When set, the authoritative checked state (kept in step both ways).
    state_cell: Option<Rc<Cell<bool>>>,
    enabled: bool,
    hovered: bool,
    focused: bool,
    /// A left press landed on the button; a release on it clicks.
    pressed: bool,
    on_checked_state_changed: Option<Box<dyn FnMut(bool)>>,
    on_click: Option<Box<dyn FnMut()>>,
    /// The classic agg-sharp geometry, chosen at construction.
    classic: bool,
}

impl RadioButton {
    /// An unchecked, enabled radio button labelled `label`.
    pub fn new(label: impl Into<String>, font: Arc<Font>) -> Self {
        let font_size = crate::font_settings::default_font_size_or(14.0);
        let label_text: String = label.into();
        let label_widget = Label::new(&label_text, Arc::clone(&font)).with_font_size(font_size);
        Self {
            bounds: Rect::default(),
            children: vec![Box::new(label_widget)],
            base: WidgetBase::new(),
            font,
            label_text,
            font_size,
            checked: false,
            state_cell: None,
            enabled: true,
            hovered: false,
            focused: false,
            pressed: false,
            on_checked_state_changed: None,
            on_click: None,
            classic: selection_control_size() == SelectionControlSize::Classic,
        }
    }

    /// Start checked or unchecked, without unchecking siblings or calling
    /// back (use it on a freshly built set, one checked).
    pub fn with_checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        if let Some(cell) = &self.state_cell {
            cell.set(checked);
        }
        self
    }

    /// Mirror the checked state in `cell`: the button reads it when it paints
    /// and answers [`checked`](Self::checked), and writes every change to it.
    pub fn with_state_cell(mut self, cell: Rc<Cell<bool>>) -> Self {
        self.checked = cell.get();
        self.state_cell = Some(cell);
        self
    }

    /// Enable or disable this option alone (C#'s `Enabled`). A disabled
    /// radio button ignores the pointer and keys and paints dimmed.
    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// C#'s `CheckedStateChanged`: called with the new state whenever it
    /// changes, including when a sibling's check unchecks this one.
    pub fn on_checked_state_changed(mut self, cb: impl FnMut(bool) + 'static) -> Self {
        self.on_checked_state_changed = Some(Box::new(cb));
        self
    }

    /// C#'s `Click`: called after a click has checked this button and
    /// unchecked its siblings.
    pub fn on_click(mut self, cb: impl FnMut() + 'static) -> Self {
        self.on_click = Some(Box::new(cb));
        self
    }

    pub fn with_font_size(mut self, size: f64) -> Self {
        self.font_size = size;
        self.children[0] =
            Box::new(Label::new(&self.label_text, Arc::clone(&self.font)).with_font_size(size));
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

    /// The width of the square the circle sits in (C#'s
    /// `RadioCircle.MinimumSize.X`): the circle's diameter plus one.
    pub fn circle_slot_width(&self) -> f64 {
        if self.classic {
            CLASSIC_RADIO_BOX_WIDTH + 1.0
        } else {
            (DOT_R + FOCUS_PAD) * 2.0
        }
    }

    /// The circle's radius.
    pub fn circle_radius(&self) -> f64 {
        if self.classic {
            CLASSIC_RADIO_BOX_WIDTH / 2.0
        } else {
            DOT_R
        }
    }

    /// The circle's centre in widget-local coordinates (Y-up), as laid out.
    pub fn circle_center(&self) -> Point {
        let cx = if self.classic {
            self.circle_slot_width() / 2.0
        } else {
            FOCUS_PAD + DOT_R
        };
        Point::new(cx, self.bounds.height * 0.5)
    }

    /// Whether this option is checked (C#'s `Checked`).
    pub fn checked(&self) -> bool {
        match &self.state_cell {
            Some(cell) => cell.get(),
            None => self.checked,
        }
    }

    /// Set this button's checked state, calling `checked_state_changed` when
    /// it changes. Siblings are untouched; [`check_child`] checks one option
    /// of a parent and unchecks the rest.
    pub fn set_checked(&mut self, checked: bool) {
        if self.store_checked(checked) {
            self.notify_checked_state();
        }
    }

    /// Enable or disable this option (C#'s `Enabled`).
    pub fn set_enabled(&mut self, enabled: bool) {
        if self.enabled != enabled {
            self.enabled = enabled;
            if !enabled {
                self.hovered = false;
                self.pressed = false;
            }
            crate::animation::request_draw();
        }
    }

    /// Store `checked` without calling back; `true` when it changed.
    fn store_checked(&mut self, checked: bool) -> bool {
        if self.checked() == checked {
            return false;
        }
        self.checked = checked;
        if let Some(cell) = &self.state_cell {
            cell.set(checked);
        }
        crate::animation::request_draw();
        true
    }

    fn notify_checked_state(&mut self) {
        let checked = self.checked();
        if let Some(cb) = self.on_checked_state_changed.as_mut() {
            cb(checked);
        }
    }

    /// A click (or Space): check, and leave the siblings and callbacks to
    /// the parent's settle step.
    fn activate(&mut self) {
        PENDING_CHECK.with(|p| p.set(Some(WidgetId::of(&*self))));
    }

    fn label_color(&self, v: &crate::theme::Visuals) -> Color {
        let c = v.text_color;
        if self.enabled {
            c
        } else {
            Color::rgba(c.r, c.g, c.b, c.a * 0.4)
        }
    }
}

fn as_radio(widget: &mut dyn Widget) -> Option<&mut RadioButton> {
    widget.as_any_mut()?.downcast_mut::<RadioButton>()
}

/// Check the child at `index` of `parent` and uncheck every other
/// `RadioButton` child (C#'s `radioButton.Checked = true`), calling back
/// each button whose state changed: the siblings first, then the checked one.
/// Does nothing when that child is not a `RadioButton`.
pub fn check_child(parent: &mut dyn Widget, index: usize) {
    check_child_then(parent, index, false);
}

/// [`check_child`], and run the checked button's click callback last when
/// `clicked`.
fn check_child_then(parent: &mut dyn Widget, index: usize, clicked: bool) {
    let changed = {
        let Some(radio) = parent
            .children_mut()
            .get_mut(index)
            .and_then(|c| as_radio(c.as_mut()))
        else {
            return;
        };
        radio.store_checked(true)
    };
    for (i, sibling) in parent.children_mut().iter_mut().enumerate() {
        if i != index {
            if let Some(radio) = as_radio(sibling.as_mut()) {
                radio.set_checked(false);
            }
        }
    }
    if let Some(radio) = as_radio(parent.children_mut()[index].as_mut()) {
        if changed {
            radio.notify_checked_state();
        }
        if clicked {
            if let Some(cb) = radio.on_click.as_mut() {
                cb();
            }
        }
    }
}

/// Settle a click posted by the radio button at child `index` of `parent`:
/// called by the dispatch walk once that child's event has been handled.
pub(crate) fn settle_pending_check(parent: &mut dyn Widget, index: usize) {
    let Some(pending) = PENDING_CHECK.with(Cell::get) else {
        return;
    };
    let is_child = parent
        .children()
        .get(index)
        .is_some_and(|c| WidgetId::of(c.as_ref()) == pending);
    if is_child {
        PENDING_CHECK.with(|p| p.set(None));
        check_child_then(parent, index, true);
    }
}

/// Settle a click posted by the dispatch root itself (a radio button with no
/// parent in this tree): it has no siblings, so it only checks and calls back.
pub(crate) fn settle_pending_check_at_root(root: &mut dyn Widget) {
    let Some(pending) = PENDING_CHECK.with(Cell::get) else {
        return;
    };
    if WidgetId::of(&*root) != pending {
        return;
    }
    PENDING_CHECK.with(|p| p.set(None));
    if let Some(radio) = as_radio(root) {
        if radio.store_checked(true) {
            radio.notify_checked_state();
        }
        if let Some(cb) = radio.on_click.as_mut() {
            cb();
        }
    }
}

impl Widget for RadioButton {
    crate::widgets::widget_as_any!();
    fn type_name(&self) -> &'static str {
        "RadioButton"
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
    fn is_enabled(&self) -> bool {
        self.enabled
    }
    /// The inspector's `enabled` row: [`RadioButton::set_enabled`].
    fn try_set_enabled(&mut self, enabled: bool) -> bool {
        self.set_enabled(enabled);
        true
    }
    fn is_focusable(&self) -> bool {
        self.enabled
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

    /// The label is part of the option, not a separate target: the pointer
    /// anywhere on the row belongs to the radio button.
    fn claims_pointer_exclusively(&self, _local_pos: Point) -> bool {
        true
    }

    fn access_node(&self) -> Option<AccessNode> {
        Some(
            AccessNode::new(AccessRole::RadioButton)
                .with_name(self.label_text.as_str())
                .with_toggled(crate::widgets::access_toggled(self.checked()))
                .with_children_folded()
                .with_action(AccessActionKind::Click),
        )
    }
    fn perform_access_action(&mut self, action: &AccessAction, _part: Option<u64>) -> bool {
        if *action != AccessAction::Click {
            return false;
        }
        self.activate();
        true
    }

    fn layout(&mut self, available: Size) -> Size {
        let dot_slot = self.circle_slot_width();
        let gap = if self.classic {
            CLASSIC_RADIO_LABEL_GAP
        } else {
            GAP
        };
        let (h, s) = if self.classic {
            // C#'s RadioButtonView is a fit flow row: as tall as its tallest
            // child, the circle's square or the label.
            let s = self.children[0].layout(Size::new(
                (available.width - dot_slot - gap).max(0.0),
                available.height,
            ));
            (dot_slot.max(s.height), s)
        } else {
            // On a phone the row is at least a finger's height.
            let h = dot_slot
                .max(self.font_size * 1.25)
                .max(crate::input_profile::touch_target_min());
            let label_avail = (available.width - dot_slot - gap).max(0.0);
            (h, self.children[0].layout(Size::new(label_avail, h)))
        };
        self.children[0].set_bounds(Rect::new(
            dot_slot + gap,
            (h - s.height) * 0.5,
            s.width,
            s.height,
        ));
        let w = (dot_slot + gap + s.width).min(available.width.max(dot_slot));
        self.bounds = Rect::new(self.bounds.x, self.bounds.y, w, h);
        Size::new(w, h)
    }

    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        let v = ctx.visuals();
        let Point { x: cx, y: cy } = self.circle_center();
        let radius = self.circle_radius();
        let checked = self.checked();

        if self.focused && self.enabled {
            ctx.set_stroke_color(v.accent_focus);
            ctx.set_line_width(2.0);
            ctx.begin_path();
            ctx.circle(cx, cy, radius + 1.5);
            ctx.stroke();
        }

        // The same circle RadioGroup draws for each of its options.
        let border = if !self.enabled {
            v.widget_stroke.with_alpha(0.4)
        } else if checked {
            v.accent
        } else if self.hovered {
            v.widget_bg_hovered
        } else {
            v.widget_stroke
        };
        let bg = if checked && self.enabled {
            v.accent
        } else if checked {
            v.accent.with_alpha(0.4)
        } else {
            v.widget_bg
        };
        ctx.set_fill_color(bg);
        ctx.begin_path();
        ctx.circle(cx, cy, radius);
        ctx.fill();
        let (border_width, border_radius) = if self.classic {
            let w = (1.5 * radius / 8.0).max(1.0);
            (w, radius - w / 2.0)
        } else {
            (1.5, radius)
        };
        ctx.set_stroke_color(border);
        ctx.set_line_width(border_width);
        ctx.begin_path();
        ctx.circle(cx, cy, border_radius);
        ctx.stroke();
        if checked {
            ctx.set_fill_color(v.widget_bg);
            ctx.begin_path();
            ctx.circle(cx, cy, radius * 0.45);
            ctx.fill();
        }

        let label_color = self.label_color(&v);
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
                }
                EventResult::Ignored
            }
            Event::MouseDown {
                button: MouseButton::Left,
                ..
            } => {
                self.pressed = true;
                EventResult::Consumed
            }
            Event::MouseUp {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                // C#'s click: the press and the release both on the button.
                if std::mem::take(&mut self.pressed) && self.hit_test(*pos) {
                    self.activate();
                }
                EventResult::Consumed
            }
            // The press ended without a release: no click.
            Event::MouseCaptureLost => {
                if std::mem::take(&mut self.pressed) {
                    crate::animation::request_draw();
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }
            Event::KeyDown {
                key: Key::Char(' '),
                ..
            } => {
                self.activate();
                EventResult::Consumed
            }
            Event::FocusGained | Event::FocusLost => {
                let focused = matches!(event, Event::FocusGained);
                if self.focused != focused {
                    self.focused = focused;
                    crate::animation::request_draw();
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }
            _ => EventResult::Ignored,
        }
    }
}
