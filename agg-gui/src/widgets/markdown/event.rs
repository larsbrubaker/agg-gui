//! Event handling for `MarkdownView`.
//!
//! Kept separate from the main widget type so selection, copy, link activation,
//! and image context-menu interactions do not push `markdown.rs` over the
//! project file-length limit.

use crate::cursor::{set_cursor_icon, CursorIcon};
use crate::event::{current_click_count, Event, EventResult, Key, MouseButton};

use super::MarkdownView;

impl MarkdownView {
    pub(super) fn handle_markdown_event(&mut self, event: &Event) -> EventResult {
        match event {
            Event::MouseMove { pos } => {
                if self.context_menu.is_some() {
                    set_cursor_icon(CursorIcon::ContextMenu);
                    if self.update_context_menu_hover(*pos) {
                        return EventResult::Consumed;
                    }
                }
                if let Some(block_idx) = self.dragging_block() {
                    if self.drag_block_scrollbar(block_idx, *pos) {
                        crate::animation::request_draw();
                    }
                    return EventResult::Consumed;
                }
                if self.selecting_drag {
                    if let Some(start) = self.selection_drag_start {
                        let dx = pos.x - start.x;
                        let dy = pos.y - start.y;
                        if dx * dx + dy * dy > 9.0 {
                            self.selection_dragged = true;
                            // A drag selects; it does not click.
                            self.pressed_link = None;
                        }
                    }
                    if let Some(text_pos) = self.text_pos_at(*pos) {
                        self.selection_cursor = Some(text_pos);
                        crate::animation::request_draw();
                    }
                    set_cursor_icon(CursorIcon::Text);
                    return EventResult::Consumed;
                }
                if self.hit_scrollbar(*pos).is_some() {
                    set_cursor_icon(CursorIcon::ResizeHorizontal);
                }
                if self.hit_image(*pos).is_some() {
                    set_cursor_icon(CursorIcon::ContextMenu);
                } else if self.link_at(*pos).is_some() {
                    set_cursor_icon(CursorIcon::PointingHand);
                } else if self.text_pos_at(*pos).is_some() {
                    set_cursor_icon(CursorIcon::Text);
                }
                EventResult::Ignored
            }
            Event::MouseWheel {
                pos,
                delta_x,
                delta_y,
                modifiers,
            } => {
                let Some((block_idx, viewport, content)) = self.point_over_scrollable_block(*pos)
                else {
                    return EventResult::Ignored;
                };
                self.wheel_over_block(
                    block_idx,
                    viewport,
                    content,
                    *delta_x,
                    *delta_y,
                    modifiers.shift,
                )
            }
            Event::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } => self.handle_left_mouse_down(*pos),
            Event::MouseDown {
                pos,
                button: MouseButton::Right,
                ..
            } => {
                if self.open_context_menu(*pos) {
                    crate::animation::request_draw();
                    EventResult::Consumed
                } else {
                    EventResult::Ignored
                }
            }
            Event::MouseUp {
                pos,
                button: MouseButton::Left,
                ..
            } => self.handle_left_mouse_up(*pos),
            Event::FocusGained => {
                self.focused = true;
                crate::animation::request_draw();
                EventResult::Ignored
            }
            // The image context menu closes when the window deactivates,
            // as every agg-gui popup does.
            Event::WindowDeactivated if self.context_menu.is_some() => {
                self.context_menu = None;
                crate::animation::request_draw();
                EventResult::Consumed
            }
            // The press ended without a release (the window lost activation
            // mid-drag): end a block scroll-bar drag or a selection drag
            // where it was. The selection stays; no link activates, since
            // the press was never released over it.
            Event::MouseCaptureLost => {
                let was =
                    self.selecting_drag || self.block_scrolls.iter().any(|scroll| scroll.dragging);
                for scroll in &mut self.block_scrolls {
                    scroll.dragging = false;
                }
                self.selecting_drag = false;
                self.selection_drag_start = None;
                self.selection_dragged = false;
                self.pressed_link = None;
                if was {
                    crate::animation::request_draw();
                    EventResult::Consumed
                } else {
                    EventResult::Ignored
                }
            }
            Event::FocusLost => {
                self.focused = false;
                self.selecting_drag = false;
                self.selection_drag_start = None;
                self.context_menu = None;
                crate::animation::request_draw();
                EventResult::Ignored
            }
            Event::KeyDown { key, modifiers } => {
                if self.handle_context_menu_key(event) {
                    return EventResult::Consumed;
                }
                let cmd = modifiers.ctrl || modifiers.meta;
                match key {
                    // These close an open menu, as in the text widgets: its
                    // rows were enabled for the selection before the key.
                    Key::Char('a') | Key::Char('A') if cmd => {
                        self.close_context_menu();
                        self.select_all_text();
                        crate::animation::request_draw();
                        EventResult::Consumed
                    }
                    Key::Char('c') | Key::Char('C') if cmd => {
                        self.close_context_menu();
                        self.copy_selection();
                        EventResult::Consumed
                    }
                    Key::Insert if modifiers.ctrl => {
                        self.close_context_menu();
                        self.copy_selection();
                        EventResult::Consumed
                    }
                    _ => EventResult::Ignored,
                }
            }
            _ => EventResult::Ignored,
        }
    }

    /// A wheel over a block that scrolls sideways. The block takes only the
    /// horizontal axis, and only when it is the gesture's main direction
    /// (more sideways than vertical): a vertical two-finger trackpad scroll
    /// carries a little sideways drift, and that must still scroll the page
    /// the block sits in. A vertical part left over bubbles to the enclosing
    /// scroll view, with the horizontal axis marked as taken. Shift turns a
    /// purely vertical wheel sideways, and then the block takes all of it.
    fn wheel_over_block(
        &mut self,
        block_idx: usize,
        viewport: f64,
        content: f64,
        delta_x: f64,
        delta_y: f64,
        shift: bool,
    ) -> EventResult {
        let shifted = shift && delta_x == 0.0 && delta_y != 0.0;
        let sideways = if shifted {
            delta_y
        } else if delta_x != 0.0 && delta_x.abs() > delta_y.abs() {
            delta_x
        } else {
            return EventResult::Ignored;
        };
        // Convention: a positive sideways delta (wheel-left) shows the content
        // to the left, which decreases the offset.
        let old = self.block_scroll_offset(block_idx);
        let target = old - sideways * crate::wheel::PIXELS_PER_NOTCH;
        if self.scroll_block_to(block_idx, target, viewport, content) {
            crate::animation::request_draw();
        }
        if shifted || delta_y == 0.0 {
            EventResult::Consumed
        } else {
            crate::wheel_axes::take_wheel_axes(true, false);
            EventResult::Ignored
        }
    }

    fn handle_left_mouse_down(&mut self, pos: crate::geometry::Point) -> EventResult {
        self.pressed_link = None;
        // A press in between that this view did not get went to another
        // widget: the series of clicks began there, not with the last one here.
        let epoch = crate::animation::pointer_press_epoch();
        if current_click_count() <= 1 || epoch.wrapping_sub(self.press_epoch) > 1 {
            self.reported_link = None;
        }
        self.press_epoch = epoch;
        if self.context_menu.is_some() && self.handle_context_menu_mouse_down(pos) {
            return EventResult::Consumed;
        }
        if let Some(hit) = self.hit_scrollbar(pos) {
            let drag_thumb_offset = pos.x - self.padding - hit.thumb.x;
            let scroll = self.block_scroll_mut(hit.block_idx);
            if hit.on_thumb {
                scroll.dragging = true;
                scroll.drag_thumb_offset = drag_thumb_offset;
            } else {
                let center = pos.x - self.padding - hit.thumb.width * 0.5;
                let travel = (hit.bar.width - hit.thumb.width).max(1.0);
                let frac = ((center - hit.bar.x) / travel).clamp(0.0, 1.0);
                self.scroll_block_to(
                    hit.block_idx,
                    frac * (hit.content_width - hit.viewport_width).max(0.0),
                    hit.viewport_width,
                    hit.content_width,
                );
            }
            crate::animation::request_draw();
            return EventResult::Consumed;
        }

        self.context_menu = None;
        // A double click reports a link once. Fast clicks on several links, or
        // on one that each click changes, are clicks of their own.
        self.pressed_link = self
            .placed_link_at(pos)
            .filter(|link| {
                let reported = self.reported_link.as_ref();
                reported.is_none_or(|reported| *reported != self.shown(link))
            })
            .cloned();
        if let Some(text_pos) = self.text_pos_at(pos) {
            self.selection_anchor = Some(text_pos);
            self.selection_cursor = Some(text_pos);
            self.selection_drag_start = Some(pos);
            self.selection_dragged = false;
            self.selecting_drag = true;
            crate::animation::request_draw();
            EventResult::Consumed
        } else if self.link_at(pos).is_some() {
            EventResult::Consumed
        } else {
            self.clear_selection();
            EventResult::Ignored
        }
    }

    fn handle_left_mouse_up(&mut self, pos: crate::geometry::Point) -> EventResult {
        let pressed = self.pressed_link.take();
        if self.suppress_next_left_mouse_up {
            self.suppress_next_left_mouse_up = false;
            return EventResult::Consumed;
        }
        let was_dragging = self.block_scrolls.iter().any(|scroll| scroll.dragging);
        if was_dragging {
            for scroll in &mut self.block_scrolls {
                scroll.dragging = false;
            }
            crate::animation::request_draw();
            return EventResult::Consumed;
        }
        if self.selecting_drag {
            self.selecting_drag = false;
            self.selection_drag_start = None;
            let was_drag = self.selection_dragged;
            self.selection_dragged = false;
            if !was_drag {
                self.clear_selection();
                self.click_link(pressed, pos);
            }
            crate::animation::request_draw();
            return EventResult::Consumed;
        }

        if self.click_link(pressed, pos) {
            EventResult::Consumed
        } else {
            EventResult::Ignored
        }
    }
}
