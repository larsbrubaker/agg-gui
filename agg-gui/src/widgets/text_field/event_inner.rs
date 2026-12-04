//! Per-event handling for [`TextField`]: hover, pointer presses and drags,
//! focus, keys and text input, once `widget_impl.rs`'s `on_event` has given
//! the context menu, touch selection and suggestion list their turn.

use super::*;

impl TextField {
    pub(super) fn on_event_inner(&mut self, event: &Event) -> EventResult {
        match event {
            Event::MouseMove { pos } => {
                let was = self.hovered;
                self.hovered = self.hit_test(*pos);
                // I-beam over the field and throughout a selection drag
                // (the field holds capture, so the drag may leave it).
                // Read-only fields keep it too: their text is selectable.
                if self.hovered || (self.mouse_down && self.focused) {
                    crate::cursor::set_cursor_icon(crate::cursor::CursorIcon::Text);
                }
                if self.mouse_down && self.focused {
                    let tx = pos.x - self.text_insets().left + self.scroll_x;
                    let text = self.edit.borrow().text.clone();
                    let new_cur = self.click_to_cursor(&text, tx);
                    self.extend_selection_drag(&text, new_cur);
                    crate::animation::request_draw();
                    return EventResult::Consumed;
                }
                if was != self.hovered {
                    crate::animation::request_draw();
                    return EventResult::Consumed;
                }
                EventResult::Ignored
            }

            Event::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: mods,
            } => {
                self.mouse_down = true;
                let tx = pos.x - self.text_insets().left + self.scroll_x;
                let text = self.edit.borrow().text.clone();
                let new_cur = self.click_to_cursor(&text, tx);

                // Distinguish single / double / triple click. A double-click
                // selects the word, a triple-click selects the whole field
                // (a TextField is a single logical line). Shift+click always
                // extends the existing selection to the click point.
                let clicks = self.multi_click.register(*pos);
                use crate::widgets::multi_click::SelectGranularity;

                if mods.shift {
                    self.select_granularity = SelectGranularity::Char;
                    self.select_pivot = (new_cur, new_cur);
                    self.edit.borrow_mut().cursor = new_cur;
                } else if clicks >= 3 {
                    self.select_granularity = SelectGranularity::Line;
                    let len = text.len();
                    self.select_pivot = (0, len);
                    self.edit.borrow_mut().anchor = 0;
                    self.edit.borrow_mut().cursor = len;
                } else if clicks == 2 {
                    self.select_granularity = SelectGranularity::Word;
                    let (ws, we) = word_range_at(&text, new_cur);
                    self.select_pivot = (ws, we);
                    self.edit.borrow_mut().anchor = ws;
                    self.edit.borrow_mut().cursor = we;
                } else {
                    self.select_granularity = SelectGranularity::Char;
                    self.select_pivot = (new_cur, new_cur);
                    self.edit.borrow_mut().cursor = new_cur;
                    self.edit.borrow_mut().anchor = new_cur;
                }
                // The click that focused a `select_all_on_focus` field selects
                // everything on release unless it drags out a range (C#
                // `InternalTextEditWidget.selectAllOnMouseUpIfNoSelection`).
                // Later clicks position the caret as usual.
                self.select_all_on_mouse_up = self.select_all_on_focus
                    && !mods.shift
                    && self.focus_press_epoch == Some(crate::animation::pointer_press_epoch());
                self.focus_press_epoch = None;
                // Reset blink phase on click so cursor is immediately visible.
                self.focus_time = Some(crate::clock::now());
                crate::animation::request_draw();
                EventResult::Consumed
            }

            Event::MouseDown {
                pos,
                button: MouseButton::Right,
                ..
            } => {
                if self.context_menu_enabled {
                    self.open_context_menu(*pos);
                    EventResult::Consumed
                } else {
                    EventResult::Ignored
                }
            }

            Event::MouseUp {
                button: MouseButton::Left,
                ..
            } => {
                self.mouse_down = false;
                if std::mem::take(&mut self.select_all_on_mouse_up) {
                    let mut st = self.edit.borrow_mut();
                    if st.cursor == st.anchor {
                        st.anchor = 0;
                        st.cursor = st.text.len();
                        drop(st);
                        crate::animation::request_draw();
                    }
                }
                EventResult::Ignored
            }

            // The press ended without a release (the window lost activation
            // mid-drag): the selection drag ends where it was. A pending
            // click-to-select-all is dropped: the click never completed.
            Event::MouseCaptureLost => {
                let was = std::mem::take(&mut self.mouse_down);
                self.select_all_on_mouse_up = false;
                if was {
                    EventResult::Consumed
                } else {
                    EventResult::Ignored
                }
            }

            Event::FocusGained => {
                self.focused = true;
                self.focus_time = Some(crate::clock::now());
                self.text_on_focus = self.text();
                self.focus_press_epoch = Some(crate::animation::pointer_press_epoch());
                if self.select_all_on_focus {
                    let len = self.edit.borrow().text.len();
                    self.edit.borrow_mut().anchor = 0;
                    self.edit.borrow_mut().cursor = len;
                }
                crate::animation::request_draw();
                EventResult::Ignored
            }

            Event::TextInput { .. } | Event::ImePreedit { .. } if self.focused => {
                self.handle_ime_event(event).unwrap_or(EventResult::Ignored)
            }

            Event::FocusLost => {
                self.preedit = None;
                let was_focused = self.focused;
                self.focused = false;
                self.focus_time = None;
                self.mouse_down = false;
                self.focus_press_epoch = None;
                self.select_all_on_mouse_up = false;
                self.flush_pending();
                if self.text() != self.text_on_focus {
                    self.notify_edit_complete();
                }
                if was_focused {
                    crate::animation::request_draw();
                }
                EventResult::Ignored
            }

            Event::KeyDown { key, modifiers } if self.focused => {
                // Reset blink on any keypress so cursor is visible immediately.
                self.focus_time = Some(crate::clock::now());
                // The suggestion list takes its keys before anything else
                // (C# `PreviewKeyDown` runs before the `KeyDown` event).
                if self.suggest_preview_key(key, *modifiers) {
                    crate::animation::request_draw();
                    return EventResult::Consumed;
                }
                // A wrapper's interceptor sees the key before the built-in
                // handling (C#'s `KeyDown` event fires before `OnKeyDown`'s body).
                if self.run_key_intercept(key, modifiers) {
                    crate::animation::request_draw();
                    return EventResult::Consumed;
                }
                let result = self.handle_key(key, *modifiers);
                // Any text-editing keystroke that reached the focused field
                // visibly mutates the text / cursor / selection; repaint.
                if result.is_consumed() {
                    crate::animation::request_draw();
                }
                result
            }

            _ => EventResult::Ignored,
        }
    }
}
