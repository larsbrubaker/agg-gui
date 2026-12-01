//! The gestures of [`ReorderList`]: press, threshold, drag, drop, cancel,
//! tap, and the Alt+Up / Alt+Down key move. The rules are in the header of
//! `reorder_list.rs`; this file is how events carry them out.
//!
//! The list takes a press only after its rows have passed on it (bubbling,
//! `on_event`). Once it holds a press, the moves and the release of that
//! press go to the deepest widget under the press (the pointer capture), so
//! the list takes them on their way down (`preview_event`) instead: a row's
//! leaf that happens to consume moves cannot hide the drag from the list,
//! and the rows do not react to a pointer that is dragging one of them. When
//! the press landed on the list itself (between rows) there is no way down,
//! and `on_event` handles them.

use crate::cursor::{set_cursor_icon, CursorIcon};
use crate::event::{Event, EventResult, Key, MouseButton};
use crate::geometry::Point;
use crate::widgets::scroll_view::edge_scroll::{end_edge_scroll, request_edge_scroll, EdgeScroll};

use super::{landing_index, Drag, Press, ReorderList, DEFAULT_TOUCH_HANDLE_WIDTH, DRAG_THRESHOLD};

impl ReorderList {
    /// `Widget::preview_event`: remember which row a key is going to, and
    /// take the moves and release of a press the list holds.
    pub(super) fn preview(&mut self, event: &Event) -> EventResult {
        if matches!(event, Event::KeyDown { .. }) {
            // Tagged with this dispatch, so a key a row's control consumes
            // cannot leave its row behind for a later key.
            let serial = crate::widget::event_root::dispatch_serial();
            self.key_row
                .set(crate::widget::previewed_child().zip(serial));
        }
        if self.press.is_none() && self.drag.is_none() {
            return EventResult::Ignored;
        }
        match event {
            Event::MouseMove { .. } | Event::MouseUp { .. } | Event::MouseCaptureLost => {
                self.handle(event)
            }
            _ => EventResult::Ignored,
        }
    }

    /// `Widget::on_event` (and the held press's events from `preview`).
    pub(super) fn handle(&mut self, event: &Event) -> EventResult {
        match event {
            Event::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } => self.left_press(*pos),
            Event::MouseDown {
                pos,
                button: MouseButton::Middle,
                ..
            } => self.touch_drag_press(*pos),
            Event::MouseMove { pos } => self.pointer_moved(*pos),
            Event::MouseUp { pos, button, .. } => self.released(*pos, *button),
            Event::MouseCaptureLost => {
                if self.press.is_none() && self.drag.is_none() {
                    return EventResult::Ignored;
                }
                self.cancel_drag();
                EventResult::Consumed
            }
            Event::KeyDown { key, modifiers } => {
                let row = self
                    .key_row
                    .take()
                    .filter(|&(_, s)| Some(s) == crate::widget::event_root::dispatch_serial())
                    .map(|(row, _)| row);
                if *key == Key::Escape && (self.drag.is_some() || self.press.is_some()) {
                    self.cancel_drag();
                    return EventResult::Consumed;
                }
                if !modifiers.alt || self.drag.is_some() {
                    return EventResult::Ignored;
                }
                match (key, row) {
                    (Key::ArrowUp, Some(i)) if i > 0 => self.key_move(i, i - 1),
                    (Key::ArrowDown, Some(i)) if i + 1 < self.children.len() => {
                        self.key_move(i, i + 1)
                    }
                    _ => EventResult::Ignored,
                }
            }
            _ => EventResult::Ignored,
        }
    }

    /// The x of the handle strip's right edge for a mouse press (`None`: the
    /// whole row) and for a finger.
    fn handle_for_touch(&self) -> f64 {
        self.handle_width.unwrap_or(DEFAULT_TOUCH_HANDLE_WIDTH)
    }

    /// A left press no row took: a possible drag (a mouse on the handle) and
    /// a possible tap. A finger's left press is a tap or, when no
    /// `ScrollView` took its drag, a drag the emulator will end by cancelling
    /// the press, so it never lifts a row (see the list's header).
    fn left_press(&mut self, pos: Point) -> EventResult {
        if self.press.is_some() || self.drag.is_some() {
            return EventResult::Ignored;
        }
        let depth = self.depth_of(pos);
        let Some(row) = self.row_at_depth(depth) else {
            return EventResult::Ignored;
        };
        let touch = crate::touch_emulation::last_press_was_touch();
        let on_handle = self.handle_width.map_or(true, |w| pos.x <= w);
        let can_drag = !touch && on_handle;
        if !can_drag && self.on_tap.is_none() {
            return EventResult::Ignored;
        }
        self.press = Some(Press {
            row,
            start_world: crate::widget::current_mouse_world().unwrap_or(pos),
            start_depth: depth,
            can_drag,
        });
        EventResult::ConsumedQuiet
    }

    /// The middle press of a finger drag on the handle strip lifts the row at
    /// once (the finger is already past the tap tolerance). Any other middle
    /// press, a real mouse's included, is left to the `ScrollView` to pan.
    fn touch_drag_press(&mut self, pos: Point) -> EventResult {
        if crate::touch_emulation::touch_pan_travel().is_none()
            || self.drag.is_some()
            || pos.x > self.handle_for_touch()
        {
            return EventResult::Ignored;
        }
        let depth = self.depth_of(pos);
        let Some(row) = self.row_at_depth(depth) else {
            return EventResult::Ignored;
        };
        self.press = None;
        self.lift(row, depth, MouseButton::Middle);
        self.drag_to(pos);
        EventResult::Consumed
    }

    fn pointer_moved(&mut self, pos: Point) -> EventResult {
        if self.drag.is_some() {
            set_cursor_icon(CursorIcon::Grabbing);
            self.drag_to(pos);
            return EventResult::Consumed;
        }
        let Some(press) = self.press else {
            // Hovering a handle strip shows the row can be grabbed.
            if let Some(w) = self.handle_width {
                if pos.x <= w && self.row_at_depth(self.depth_of(pos)).is_some() {
                    set_cursor_icon(CursorIcon::Grab);
                }
            }
            return EventResult::Ignored;
        };
        if !press.can_drag {
            return EventResult::ConsumedQuiet;
        }
        let world = crate::widget::current_mouse_world().unwrap_or(pos);
        let travel = (world.x - press.start_world.x).hypot(world.y - press.start_world.y);
        if travel <= DRAG_THRESHOLD {
            return EventResult::ConsumedQuiet;
        }
        self.press = None;
        self.lift(press.row, press.start_depth, MouseButton::Left);
        set_cursor_icon(CursorIcon::Grabbing);
        self.drag_to(pos);
        EventResult::Consumed
    }

    fn released(&mut self, pos: Point, button: MouseButton) -> EventResult {
        if let Some(drag) = self.drag {
            if button != drag.button {
                return EventResult::Ignored;
            }
            // A finger drag ends in a middle release; only a lift drops (a
            // second finger or a cancelled touch releases it too).
            let lifted =
                button != MouseButton::Middle || crate::touch_emulation::fling::lift_may_fling();
            if lifted {
                self.drop_row();
            } else {
                self.cancel_drag();
            }
            return EventResult::Consumed;
        }
        let Some(press) = self.press.take() else {
            return EventResult::Ignored;
        };
        if button != MouseButton::Left {
            self.press = Some(press);
            return EventResult::Ignored;
        }
        // A click: the release must still be on the pressed row.
        if self.row_at_depth(self.depth_of(pos)) == Some(press.row) {
            if let Some(cb) = self.on_tap.as_mut() {
                cb(press.row);
            }
        }
        EventResult::Consumed
    }

    /// Lift row `row`, grabbed at `depth` below the list's top.
    fn lift(&mut self, row: usize, depth: f64, button: MouseButton) {
        let top = self.tops.get(row).copied().unwrap_or(0.0);
        self.drag = Some(Drag {
            from: row,
            grab: depth - top,
            lifted_top: top,
            target: row,
            button,
        });
        if let Some(w) = self.wrapper_mut(row) {
            w.raised = true;
        }
    }

    /// The lifted row follows the pointer at `pos` (local), within the list.
    fn drag_to(&mut self, pos: Point) {
        let Some(mut drag) = self.drag else {
            return;
        };
        let height = self.heights.get(drag.from).copied().unwrap_or(0.0);
        let max_top = (self.content_h - height).max(0.0);
        drag.lifted_top = (self.depth_of(pos) - drag.grab).clamp(0.0, max_top);
        drag.target = landing_index(&self.heights, self.gap, drag.from, drag.lifted_top);
        self.drag = Some(drag);
        self.place(drag.from, drag.lifted_top);
        request_edge_scroll(EdgeScroll::default());
        crate::animation::request_layout();
        crate::animation::request_draw();
    }

    /// Drop the lifted row in its landing slot.
    fn drop_row(&mut self) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        end_edge_scroll();
        self.settling = true;
        crate::animation::request_layout();
        let (from, to) = (drag.from, drag.target);
        // Rows the caller removed since the last layout can leave either
        // index past the end: the drop then puts nothing anywhere.
        if from == to || !self.move_child(from, to) {
            return;
        }
        if let Some(cb) = self.on_reorder.as_mut() {
            cb(from, to);
        }
    }

    /// End the press or drag without reordering; a lifted row slides back.
    pub(super) fn cancel_drag(&mut self) {
        self.press = None;
        if self.drag.take().is_some() {
            end_edge_scroll();
            self.settling = true;
            crate::animation::request_layout();
            crate::animation::request_draw();
        }
    }

    /// Alt+Up / Alt+Down: move row `from` to `to` (a neighbour).
    fn key_move(&mut self, from: usize, to: usize) -> EventResult {
        if !self.move_child(from, to) {
            return EventResult::Ignored;
        }
        self.settling = true;
        crate::animation::request_layout();
        if let Some(cb) = self.on_reorder.as_mut() {
            cb(from, to);
        }
        EventResult::Consumed
    }

    /// Remove the child at `from` and insert it at `to`, with its measured
    /// height and top, so the rows keep their sizes until the next layout.
    /// `false` (and nothing moves) when either index is past the end.
    fn move_child(&mut self, from: usize, to: usize) -> bool {
        let len = self.children.len();
        if from >= len || to >= len {
            return false;
        }
        let child = self.children.remove(from);
        self.children.insert(to, child);
        if from < self.heights.len() && to < self.heights.len() {
            let h = self.heights.remove(from);
            self.heights.insert(to, h);
            let mut cursor = 0.0;
            for (top, h) in self.tops.iter_mut().zip(&self.heights) {
                *top = cursor;
                cursor += h + self.gap;
            }
        }
        true
    }
}
