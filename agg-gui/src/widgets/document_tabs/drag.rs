//! The gestures of [`DocumentTabs`]: press (activate, close, pin, menu),
//! the drag threshold, drag, drop, cancel, the strip's own edge auto-scroll,
//! the slide of the other tabs, the wheel and the keyboard move. The rules
//! are in the header of `document_tabs.rs`; this file is how events carry
//! them out.
//!
//! The strip is a leaf, so a press it consumes holds the pointer capture and
//! every move and the release of that press come to its `on_event`, wherever
//! the pointer goes. Positions along the strip are kept in content
//! coordinates (local x plus the scroll), so the lifted tab stays under the
//! pointer while the strip scrolls beneath it.

use web_time::Instant;

use crate::cursor::{set_cursor_icon, CursorIcon};
use crate::event::{Event, EventResult, Key, Modifiers, MouseButton};
use crate::geometry::Point;
use crate::widgets::reorder_list::{DRAG_THRESHOLD, SLIDE_TIME_CONSTANT};
use crate::widgets::reorder_slots::{
    ease_toward, landing_index, slide_fraction, starts_with_gap_at, FIRST_SLIDE_SECS,
    MAX_SLIDE_SECS,
};
use crate::widgets::scroll_view::edge_scroll::{edge_speed, EdgeScroll};

use super::{contains, DocumentTabs, DocumentTabsEvent};

/// A left press on a tab that may still become a drag.
#[derive(Clone, Copy, Debug)]
pub(super) struct Press {
    id: u64,
    /// Where it went down, in world space, for the threshold.
    start_world: Point,
    /// Where it went down along the strip's content.
    start_x: f64,
}

/// The lifted tab and where it would land.
#[derive(Clone, Copy, Debug)]
pub(super) struct Drag {
    /// Its index as of the last layout.
    pub(super) from: usize,
    id: u64,
    /// Pointer content x minus the tab's left edge at the moment it lifted.
    grab: f64,
    /// The lifted tab's left edge in content coordinates.
    pub(super) lifted_x: f64,
    /// The index it lands at on release.
    target: usize,
    /// The pointer's strip-local x, kept for the edge auto-scroll.
    pointer_x: f64,
}

impl DocumentTabs {
    /// `Widget::on_event` while no menu is open.
    pub(super) fn handle(&mut self, event: &Event) -> EventResult {
        match event {
            Event::MouseMove { pos } => self.pointer_moved(*pos),
            Event::MouseLeave | Event::MouseOut => {
                self.update_hover(None);
                EventResult::Ignored
            }
            Event::MouseDown { pos, button, .. } => self.on_press(*pos, *button),
            Event::MouseUp { pos, button, .. } => self.released(*pos, *button),
            Event::MouseCaptureLost => {
                if self.press.is_none() && self.drag.is_none() {
                    return EventResult::Ignored;
                }
                self.cancel_drag();
                EventResult::Consumed
            }
            Event::MouseWheel {
                delta_x, delta_y, ..
            } => self.on_wheel(*delta_x, *delta_y),
            _ => EventResult::Ignored,
        }
    }

    fn on_press(&mut self, pos: Point, button: MouseButton) -> EventResult {
        if self.drag.is_some() {
            return EventResult::Consumed;
        }
        if button == MouseButton::Left && self.new_button && contains(self.plus_rect(), pos) {
            self.emit(DocumentTabsEvent::New);
            return EventResult::Consumed;
        }
        let Some((index, on_close)) = self.hit(pos) else {
            return EventResult::Ignored;
        };
        let Some(id) = self.id_at(index) else {
            return EventResult::Ignored;
        };
        match button {
            MouseButton::Left if on_close => self.emit(DocumentTabsEvent::Close { index, id }),
            MouseButton::Left => {
                if crate::event::current_click_count() >= 2 {
                    self.emit(DocumentTabsEvent::Pin { index, id });
                } else {
                    self.emit(DocumentTabsEvent::Activate { index, id });
                    // A finger's drag is a pan (the header), never a lift.
                    if !crate::touch_emulation::last_press_was_touch() {
                        self.press = Some(Press {
                            id,
                            start_world: crate::widget::current_mouse_world().unwrap_or(pos),
                            start_x: pos.x + self.scroll_x,
                        });
                    }
                }
            }
            MouseButton::Middle => {
                // Touch emulation's pan press is a finger dragging, not a
                // middle click.
                if crate::touch_emulation::touch_pan_travel().is_some() {
                    return EventResult::Ignored;
                }
                self.emit(DocumentTabsEvent::Close { index, id });
            }
            MouseButton::Right => {
                if !self.open_menu(index, pos) {
                    return EventResult::Ignored;
                }
            }
            MouseButton::Other(_) => return EventResult::Ignored,
        }
        EventResult::Consumed
    }

    fn pointer_moved(&mut self, pos: Point) -> EventResult {
        if self.drag.is_some() {
            set_cursor_icon(CursorIcon::Grabbing);
            self.drag_to(pos.x);
            return EventResult::Consumed;
        }
        let Some(press) = self.press else {
            self.update_hover(Some(pos));
            return EventResult::Ignored;
        };
        let world = crate::widget::current_mouse_world().unwrap_or(pos);
        let travel = (world.x - press.start_world.x).hypot(world.y - press.start_world.y);
        if travel <= DRAG_THRESHOLD {
            return EventResult::ConsumedQuiet;
        }
        self.press = None;
        self.lift(press);
        set_cursor_icon(CursorIcon::Grabbing);
        self.drag_to(pos.x);
        EventResult::Consumed
    }

    fn released(&mut self, pos: Point, button: MouseButton) -> EventResult {
        if self.drag.is_some() {
            if button != MouseButton::Left {
                return EventResult::Consumed;
            }
            self.drop_tab();
            // Hit-tested at the next layout, against the tabs as reordered.
            self.pointer = Some(pos);
            self.forget_hover();
            return EventResult::Consumed;
        }
        if button == MouseButton::Left && self.press.take().is_some() {
            return EventResult::Consumed;
        }
        EventResult::Ignored
    }

    /// Lift the pressed tab (if it is still there).
    fn lift(&mut self, press: Press) {
        let Some(from) = self.tabs.iter().position(|t| t.id == press.id) else {
            return;
        };
        let Some(slot) = self.slots.get(from) else {
            return;
        };
        self.drag = Some(Drag {
            from,
            id: press.id,
            grab: press.start_x - slot.shown_x,
            lifted_x: slot.shown_x,
            target: from,
            pointer_x: press.start_x - self.scroll_x,
        });
        self.forget_hover();
    }

    /// The lifted tab follows the pointer at strip-local `pointer_x`.
    fn drag_to(&mut self, pointer_x: f64) {
        if let Some(d) = self.drag.as_mut() {
            d.pointer_x = pointer_x;
        }
        self.place_lifted();
        crate::animation::request_layout();
        crate::animation::request_draw();
    }

    /// Put the lifted tab under the pointer (within the run of tabs) and
    /// work out its landing slot.
    fn place_lifted(&mut self) {
        let Some(mut d) = self.drag else {
            return;
        };
        let Some(w) = self.slots.get(d.from).map(|s| s.w) else {
            return;
        };
        let max_x = (self.tabs_w - w).max(0.0);
        d.lifted_x = (d.pointer_x + self.scroll_x - d.grab).clamp(0.0, max_x);
        let widths: Vec<f64> = self.slots.iter().map(|s| s.w).collect();
        d.target = landing_index(&widths, 0.0, d.from, d.lifted_x);
        if let Some(slot) = self.slots.get_mut(d.from) {
            slot.shown_x = d.lifted_x;
        }
        self.drag = Some(d);
    }

    /// Drop the lifted tab in its landing slot. `emit` sends the reorder
    /// only if the provider still has the dragged tab at `from`: tabs that
    /// changed with no layout since cancel the drop rather than move another
    /// tab, and the lifted one slides home.
    fn drop_tab(&mut self) {
        let Some(d) = self.drag.take() else {
            return;
        };
        self.settling = true;
        self.last_edge_step = None;
        crate::animation::request_layout();
        if d.from != d.target && d.target < self.tabs.len() {
            self.emit(DocumentTabsEvent::Reorder {
                from: d.from,
                to: d.target,
                id: d.id,
            });
        }
    }

    /// End the press or drag without reordering; a lifted tab slides back.
    pub(super) fn cancel_drag(&mut self) {
        self.press = None;
        if self.drag.take().is_some() {
            self.settling = true;
            self.last_edge_step = None;
            crate::animation::request_layout();
            crate::animation::request_draw();
        }
    }

    /// After the tabs were read again: a press or drag whose tab went away
    /// ends; a drag whose tab is still there follows it to its index.
    pub(super) fn refit_drag(&mut self) {
        if let Some(p) = self.press {
            if !self.tabs.iter().any(|t| t.id == p.id) {
                self.press = None;
            }
        }
        let Some(d) = self.drag else {
            return;
        };
        match self.tabs.iter().position(|t| t.id == d.id) {
            Some(from) => {
                self.drag = Some(Drag { from, ..d });
                self.place_lifted();
            }
            None => self.cancel_drag(),
        }
    }

    /// One layout's edge auto-scroll while dragging: the strip scrolls
    /// toward the edge the pointer holds, and the lifted tab follows.
    pub(super) fn step_edge_scroll(&mut self) {
        let Some(d) = self.drag else {
            self.last_edge_step = None;
            return;
        };
        let speed = edge_speed(d.pointer_x, 0.0, self.bounds.width, EdgeScroll::default());
        if speed == 0.0 || self.max_scroll() <= 0.0 {
            self.last_edge_step = None;
            return;
        }
        let now = crate::clock::now();
        let dt = self.last_edge_step.map_or(FIRST_SLIDE_SECS, |t: Instant| {
            now.saturating_duration_since(t)
                .as_secs_f64()
                .min(MAX_SLIDE_SECS)
        });
        self.last_edge_step = Some(now);
        let before = self.scroll_x;
        self.scroll_x = (self.scroll_x + speed * dt).clamp(0.0, self.max_scroll());
        if self.scroll_x != before {
            self.place_lifted();
            crate::animation::request_layout();
            crate::animation::request_draw();
        } else {
            self.last_edge_step = None;
        }
    }

    /// One layout's slide: every tab eases toward its slot (the lifted tab
    /// stays under the pointer); tabs snap when nothing is sliding.
    pub(super) fn slide(&mut self) {
        let targets: Vec<f64> = match self.drag {
            Some(d) => {
                let widths: Vec<f64> = self.slots.iter().map(|s| s.w).collect();
                starts_with_gap_at(&widths, 0.0, d.from, d.target)
            }
            None => self.slots.iter().map(|s| s.x).collect(),
        };
        let animating = self.drag.is_some() || self.settling;
        let now = crate::clock::now();
        let dt = match (animating, self.last_slide) {
            (false, _) => 0.0,
            (true, None) => FIRST_SLIDE_SECS,
            (true, Some(t)) => now
                .saturating_duration_since(t)
                .as_secs_f64()
                .min(MAX_SLIDE_SECS),
        };
        self.last_slide = animating.then_some(now);
        let k = slide_fraction(dt, SLIDE_TIME_CONSTANT);
        let lifted = self.drag.map(|d| (d.from, d.lifted_x));
        let mut moving = false;
        for (i, (slot, &target)) in self.slots.iter_mut().zip(&targets).enumerate() {
            slot.shown_x = match lifted {
                Some((from, x)) if from == i => x,
                _ if animating => {
                    let (next, on_its_way) = ease_toward(slot.shown_x, target, k);
                    moving |= on_its_way;
                    next
                }
                _ => target,
            };
        }
        if self.drag.is_none() && !moving {
            self.settling = false;
            self.last_slide = None;
        }
        if moving || self.drag.is_some() {
            crate::animation::request_layout();
            crate::animation::request_draw();
        }
    }

    /// `Widget::on_unconsumed_key`: Escape cancels a drag; Ctrl+Shift+PageUp
    /// / PageDown (Cmd on macOS) moves the active tab one place.
    pub(super) fn unconsumed_key(&mut self, key: &Key, modifiers: Modifiers) -> EventResult {
        if *key == Key::Escape && (self.drag.is_some() || self.press.is_some()) {
            self.cancel_drag();
            return EventResult::Consumed;
        }
        let command = modifiers.ctrl || modifiers.meta;
        if !command || !modifiers.shift || modifiers.alt || self.drag.is_some() {
            return EventResult::Ignored;
        }
        let Some((from, id)) = self
            .tabs
            .iter()
            .position(|t| t.active)
            .map(|i| (i, self.tabs[i].id))
        else {
            return EventResult::Ignored;
        };
        let to = match key {
            Key::PageUp if from > 0 => from - 1,
            Key::PageDown if from + 1 < self.tabs.len() => from + 1,
            _ => return EventResult::Ignored,
        };
        self.settling = true;
        self.emit(DocumentTabsEvent::Reorder { from, to, id });
        EventResult::Consumed
    }
}
