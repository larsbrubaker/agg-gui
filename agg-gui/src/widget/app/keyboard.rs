//! Keyboard-input methods on [`App`] — key down / up routing through the
//! modal path, the focused widget, focus traversal, unconsumed-key
//! accelerators, the root-level default / cancel action and finally the
//! legacy global handler, and the on-screen keyboard's synthesized keys.
//! Ctrl/Meta+Tab is the exception: it skips the widgets and goes to the
//! global handler first, then to focus traversal.
//! Focus traversal (`advance_focus`, also behind `App::focus_first`) lives
//! here too. Split out of `app.rs` (800-line guardrail);
//! pointer input lives in `pointer.rs`, wheel routing stays in `app.rs`.

use super::tree_paths::{collect_focusable, widget_at_path_ref};
use crate::event::{Event, EventResult, Key, Modifiers};
use crate::geometry::Point;
use crate::widget::tree::{
    activate_action_at, active_modal_path, cancel_action_path, default_action_path, dispatch_event,
    dispatch_unconsumed_key, focus_scope_path,
};
use crate::widget::App;

impl App {
    /// The platform reported a change in held modifier keys (winit
    /// `WindowEvent::ModifiersChanged`, or a browser key event carrying a
    /// new modifier state).
    ///
    /// Records the state for [`crate::event::current_modifiers`] and, when it
    /// actually changed, delivers [`Event::ModifiersChanged`] to the widget
    /// holding mouse capture (so a drag sees Shift pressed/released mid-drag
    /// even though keys normally go only to the focused widget). With no
    /// capture it goes to the focused widget instead. `on_key_down` /
    /// `on_key_up` / `on_mouse_down` / `on_mouse_up` call this with their
    /// modifiers too, so delivery doesn't depend on which of a key event or
    /// a modifiers event the platform sends first.
    pub fn on_modifiers_changed(&mut self, mods: Modifiers) {
        // Every key and button entry point starts here: follow any child
        // reorder before the focus / capture paths are used.
        self.resolve_tracked_paths();
        // Only a change is input: platforms repeat the held set unprompted
        // (an empty set as the window loses focus).
        if !crate::event::set_current_modifiers(mods) {
            return;
        }
        crate::animation::note_user_input();
        let target = self.captured.clone().or_else(|| self.focus.clone());
        if let Some(path) = target {
            let event = Event::ModifiersChanged { modifiers: mods };
            dispatch_event(&mut self.root, &path, &event, Point::ORIGIN);
        }
    }

    /// Key pressed. Delivered to the focused widget first, then to the visible
    /// widget tree as an unconsumed key if focus ignores it.
    pub fn on_key_down(&mut self, key: Key, mods: Modifiers) {
        self.deliver_key_down(key, mods);
        // The app may rebuild the field before the next layout: keep the
        // caret the key left for its replacement (`focus_change.rs`).
        self.remember_told_selection();
    }

    fn deliver_key_down(&mut self, key: Key, mods: Modifiers) {
        crate::animation::note_user_input();
        self.on_modifiers_changed(mods);
        self.note_key_for_suggestions();
        // A typed key ends a dictation first, its tail committed before it.
        self.end_voice_input_for_key(&key);
        // Ctrl/Meta+Tab is a *direct* focus-traversal escape hatch: it advances
        // focus without ever offering the event to the focused widget, so a
        // widget that consumes plain Tab (e.g. the rich-text editor indenting)
        // can never trap keyboard focus. Plain Tab / Shift+Tab are instead
        // dispatched to the focused widget first (below) and only fall through
        // to traversal when it Ignores them — that "consume Tab to opt out" is
        // the established way for an editor to keep Tab for itself.
        if key == Key::Tab && (mods.ctrl || mods.meta) {
            if !self.global_handler_claims_ctrl_tab(mods) {
                self.advance_focus(!mods.shift);
            }
            return;
        }
        let event = Event::KeyDown {
            key: key.clone(),
            modifiers: mods,
        };
        let modal = active_modal_path(self.root.as_ref());
        let to_focus = self.focus.as_ref().is_some_and(|focus| {
            let modal = modal.as_ref();
            modal.map_or(true, |modal| focus.starts_with(modal))
        });
        let result = if let Some(path) = modal.clone() {
            // A focused widget INSIDE the modal (a dialog's text field)
            // gets keys first; the modal subtree handles the rest (Esc).
            let target = match self.focus.clone() {
                Some(focus) if focus.starts_with(&path) => focus,
                _ => path,
            };
            dispatch_event(&mut self.root, &target, &event, Point::ORIGIN)
        } else if let Some(path) = self.focus.clone() {
            dispatch_event(&mut self.root, &path, &event, Point::ORIGIN)
        } else {
            EventResult::Ignored
        };
        if result.is_consumed() && key == Key::Tab && !mods.alt && to_focus {
            self.show_focus_moved_within();
        }
        if !result.is_consumed() {
            // A plain Tab / Shift+Tab the focused widget didn't consume falls
            // back to focus traversal — the default — instead of the
            // unconsumed-key / global-handler path other keys take.
            if key == Key::Tab {
                self.advance_focus(!mods.shift);
                return;
            }
            let result = dispatch_unconsumed_key(self.root.as_mut(), &key, mods);
            if !result.is_consumed() {
                // Root-level default / cancel action (`Button::with_default_action`
                // / `with_cancel_action`) — only when NO modal is showing. A
                // modal owns Enter / Escape for its whole scope: it has already
                // resolved its own default / cancel action (`ModalSheet`
                // searches its content with `skip_modals = false`), and a
                // modal without one must still shadow the actions behind it
                // rather than let them fire under the sheet. That holds even
                // for a `with_key_passthrough` sheet: passthrough forwards
                // ordinary keys to the app behind, not the modal's own
                // Enter / Escape semantics.
                let result = match modal {
                    Some(_) => EventResult::Ignored,
                    None => self.dispatch_root_action(&key),
                };
                if !result.is_consumed() {
                    if let Some(ref mut handler) = self.global_key_handler {
                        handler(key, mods);
                    }
                }
            }
        }
    }

    /// Offer Ctrl/Meta+Tab (with or without Shift) to the app's global key
    /// handler ahead of focus traversal, so an app can claim the chord (a
    /// tabbed editor switching documents). Returns `true` when the handler
    /// answers that it handled the key. Widgets never see the chord, so the
    /// escape hatch out of a Tab-consuming widget only closes when the app
    /// itself says so. Under a showing modal nothing behind it hears keys
    /// (`ModalSheet`), so the handler is not offered it and focus traverses.
    /// A `with_key_passthrough` sheet blocks the offer too, although it lets
    /// other keys through to the app: a known limitation, because the `App`
    /// sees only that a modal is active, not whether it passes keys through.
    fn global_handler_claims_ctrl_tab(&mut self, mods: Modifiers) -> bool {
        if active_modal_path(self.root.as_ref()).is_some() {
            return false;
        }
        match self.global_key_handler {
            Some(ref mut handler) => handler(Key::Tab, mods),
            None => false,
        }
    }

    /// The focused widget took a Tab. One with several stops of its own (a
    /// `TabView`'s bar) moved on inside itself, which shows the focus as
    /// [`Self::advance_focus`] does. A text typed the Tab instead: that moves
    /// nothing, and must not make a widget focused later show a ring.
    fn show_focus_moved_within(&mut self) {
        let text = self.focus.as_deref().is_some_and(|path| {
            widget_at_path_ref(self.root.as_ref(), path).is_some_and(|w| w.accepts_text_input())
        });
        if !text && self.focused_widget_was_told() {
            self.set_focus_visible(true);
        }
    }

    /// Move focus to the next (or previous) focusable widget in paint order,
    /// round and round. While a dialog shows, only its own widgets count:
    /// focus must not reach what the pointer cannot. An open popup (a
    /// drop-down list, a context menu) is no such limit: Tab leaves it.
    pub(super) fn advance_focus(&mut self, forward: bool) {
        self.set_focus_visible(true);
        let mut all: Vec<Vec<usize>> = Vec::new();
        let mut within = focus_scope_path(self.root.as_ref()).unwrap_or_default();
        if let Some(scope) = widget_at_path_ref(self.root.as_ref(), &within) {
            collect_focusable(scope, &mut within, &mut all);
        }
        if all.is_empty() {
            return;
        }
        let current_idx = self
            .focus
            .as_ref()
            .and_then(|f| all.iter().position(|p| p == f));
        let next_idx = match current_idx {
            None => {
                if forward {
                    0
                } else {
                    all.len() - 1
                }
            }
            Some(i) => {
                if forward {
                    (i + 1) % all.len()
                } else {
                    if i == 0 {
                        all.len() - 1
                    } else {
                        i - 1
                    }
                }
            }
        };
        let next_path = all[next_idx].clone();
        self.set_focus(Some(next_path));
    }

    /// Enter → the tree's first visible `default_action` widget;
    /// Escape → the first `cancel_action` widget. Only called when no
    /// modal is showing (see `on_key_down`); subtrees under an active
    /// modal are skipped as a second line of defence.
    fn dispatch_root_action(&mut self, key: &Key) -> EventResult {
        let path = match key {
            Key::Enter => default_action_path(self.root.as_ref(), true),
            Key::Escape => cancel_action_path(self.root.as_ref(), true),
            _ => None,
        };
        match path {
            Some(path) => activate_action_at(self.root.as_mut(), &path),
            None => EventResult::Ignored,
        }
    }

    /// Key released. Delivered to the focused widget.
    pub fn on_key_up(&mut self, key: Key, mods: Modifiers) {
        crate::animation::note_user_input();
        self.on_modifiers_changed(mods);
        let event = Event::KeyUp {
            key,
            modifiers: mods,
        };
        if let Some(path) = self.focus.clone() {
            dispatch_event(&mut self.root, &path, &event, Point::ORIGIN);
        }
    }

    /// Pump pending synthetic keys back through [`Self::on_key_down`]
    /// AND apply any pending dismiss request — the close key on the
    /// keyboard panel clears focus, which then drops the
    /// keyboard-aware screen lift via `notify_focus_change`.
    pub(super) fn drain_keyboard_synthetic_keys(&mut self) {
        // A key typed during a dictation ended it, committing its tail: that
        // reaches the field before the key does (`dispatch_keyboard_queue`).
        self.dispatch_keyboard_queue();
        // A tap on the microphone may have started or stopped a dictation.
        self.pump_voice_input();
        if crate::widgets::on_screen_keyboard::take_dismiss_request() {
            self.set_focus(None);
        }
    }

    /// A held key's repeat is due on the clock, not on an event: fire it and
    /// hand its keys to the focused field. Called as `layout` starts, so the
    /// edit is laid out and painted in this frame. `on_key_down` ends a
    /// dictation before the key, as for a tap.
    pub(super) fn deliver_held_key_repeats(&mut self) {
        crate::widgets::on_screen_keyboard::tick_held_keys();
        self.dispatch_keyboard_queue();
        // A tap in the field, an undo or the app's edit since the last frame
        // may have moved the caret off the strip's word.
        self.validate_suggestions();
    }

    /// Test-only mirror of the end-of-event-loop drain.
    #[cfg(test)]
    pub fn drain_keyboard_events_for_test(&mut self) {
        self.drain_keyboard_synthetic_keys();
    }
}
