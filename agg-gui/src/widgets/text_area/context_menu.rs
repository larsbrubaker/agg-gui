//! Right-click Cut/Copy/Paste/Select-All for [`TextArea`].
//!
//! The clipboard verbs are the SINGLE implementation shared by both the
//! keyboard shortcuts (`KeyDown` handling in `widget_impl`) and the
//! [`TextContextMenu`] items, so the two entry points can never drift.
//! Presentation and event plumbing live in the shared
//! [`crate::widgets::text_context_menu`] module. Cut and Paste are refused
//! while the area is read-only (`read_only.rs`); Copy and Select All always
//! work. Copy and Cut need a selection unless the area works on the caret's
//! line when nothing is selected, which also makes Paste insert a copied line
//! above the caret's line (`line_clipboard.rs`).

use super::*;
use crate::widgets::text_context_menu::TextMenuAction;

impl TextArea {
    /// Enable or disable the default right-click Cut/Copy/Paste/Select-All
    /// context menu. On by default.
    pub fn with_context_menu(mut self, v: bool) -> Self {
        self.context_menu_enabled = v;
        self
    }

    /// Copy the selection to the clipboard. With an empty selection it copies
    /// the caret's line when [`with_line_clipboard_when_empty`](Self::with_line_clipboard_when_empty)
    /// is on (`line_clipboard.rs`), and nothing otherwise.
    pub(super) fn clipboard_copy(&mut self) {
        let sel = self.selected_text();
        if !sel.is_empty() {
            clipboard_set(&sel);
        } else if self.line_clipboard_when_empty {
            crate::clipboard::set_line_text(&self.caret_line_for_copy());
        }
    }

    /// Cut = copy the selection then delete it. With an empty selection it
    /// cuts the caret's line when [`with_line_clipboard_when_empty`](Self::with_line_clipboard_when_empty)
    /// is on (`line_clipboard.rs`), and does nothing otherwise. A read-only
    /// area neither copies nor deletes.
    pub(super) fn clipboard_cut(&mut self) {
        if self.read_only {
            return;
        }
        let sel = self.selected_text();
        if !sel.is_empty() {
            clipboard_set(&sel);
            self.delete(0);
        } else if self.line_clipboard_when_empty {
            self.cut_caret_line();
        }
    }

    /// Paste the clipboard text at the caret / over the selection (not while
    /// read-only); a line copied or cut with nothing selected goes in above
    /// the caret's line instead (`line_clipboard.rs`).
    pub(super) fn clipboard_paste(&mut self) {
        if self.read_only {
            return;
        }
        if let Some(t) = clipboard_get() {
            if !self.paste_as_line(&t) {
                self.insert_str(&t);
            }
        }
    }

    /// Select the whole buffer (Ctrl+A).
    pub(super) fn select_all_text(&mut self) {
        let len = self.edit.borrow().text.len();
        self.move_cursor_to(0, false);
        self.move_cursor_to(len, true);
    }

    /// `true` when `offset` falls inside the current (non-empty) selection.
    fn selection_contains(&self, offset: usize) -> bool {
        match self.selection() {
            Some((lo, hi)) => lo != hi && offset >= lo && offset <= hi,
            None => false,
        }
    }

    /// Open the right-click menu at `pos` (widget-local). A right-click outside
    /// the current selection first moves the caret there; a right-click on an
    /// existing selection keeps it.
    pub(super) fn open_context_menu(&mut self, pos: Point) {
        let off = self.byte_offset_at(pos);
        if !self.selection_contains(off) {
            self.move_cursor_to(off, false);
        }
        let has_sel = self.selection().map(|(l, h)| l != h).unwrap_or(false);
        let editable = !self.read_only;
        // Copy and Cut work without a selection while they take the caret's
        // line.
        let can_copy = has_sel || self.line_clipboard_when_empty;
        self.context_menu
            .open_with_enabled(pos, can_copy && editable, can_copy, editable);
        self.focus_time = Some(crate::clock::now());
        crate::animation::request_draw();
    }

    /// Dispatch a chosen menu item through the same verbs as the shortcuts.
    pub(super) fn apply_text_menu_action(&mut self, action: TextMenuAction) {
        match action {
            TextMenuAction::Cut => self.clipboard_cut(),
            TextMenuAction::Copy => self.clipboard_copy(),
            // A browser reads the system clipboard for it, asynchronously.
            TextMenuAction::Paste if self.read_only => {}
            TextMenuAction::Paste => {
                crate::clipboard::system_paste::paste_or_request(|| self.clipboard_paste())
            }
            TextMenuAction::SelectAll => self.select_all_text(),
        }
        self.ensure_cursor_visible();
        crate::animation::request_draw();
    }

    /// Route an event into the open menu. Returns `Some(result)` when the menu
    /// consumed it; `None` otherwise so the caller proceeds with normal
    /// handling.
    pub(super) fn route_context_menu(&mut self, event: &Event) -> Option<EventResult> {
        if !self.context_menu.is_open() {
            return None;
        }
        let (result, action) = self.context_menu.handle_event(event);
        if let Some(action) = action {
            self.apply_text_menu_action(action);
        }
        if result.is_consumed() {
            crate::animation::request_draw();
            Some(result)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{Event, EventResult, MouseButton};
    use crate::widget::Widget;
    use crate::widgets::text_context_menu::TextMenuAction;
    use std::sync::Arc;

    const FONT_BYTES: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");

    fn font() -> Arc<Font> {
        Arc::new(Font::from_slice(FONT_BYTES).expect("font"))
    }

    fn laid_out(text: &str) -> TextArea {
        crate::widget::set_current_viewport(Size::new(800.0, 600.0));
        let mut ta = TextArea::new(font()).with_text(text);
        ta.layout(Size::new(200.0, 100.0));
        ta.on_event(&Event::FocusGained);
        ta
    }

    fn right_click(ta: &mut TextArea, x: f64, y: f64) -> EventResult {
        ta.on_event(&Event::MouseDown {
            pos: Point::new(x, y),
            button: MouseButton::Right,
            modifiers: Modifiers::default(),
        })
    }

    #[test]
    fn right_click_opens_menu_through_event_routing() {
        let mut ta = laid_out("hello world");
        assert_eq!(right_click(&mut ta, 20.0, 50.0), EventResult::Consumed);
        assert!(ta.has_active_modal());
        assert!(ta.context_menu.is_open());
    }

    #[test]
    fn context_menu_opt_out() {
        crate::widget::set_current_viewport(Size::new(800.0, 600.0));
        let mut ta = TextArea::new(font())
            .with_text("hello")
            .with_context_menu(false);
        ta.layout(Size::new(200.0, 100.0));
        ta.on_event(&Event::FocusGained);
        assert_eq!(right_click(&mut ta, 20.0, 50.0), EventResult::Ignored);
        assert!(!ta.has_active_modal());
    }

    #[test]
    fn copy_item_copies_selection_via_clipboard() {
        // Popup row geometry comes from `effective_metrics()`, which reads the
        // process-global input profile; hold the lock and pin Desktop so a
        // sibling test flipping it to touch can't move the row under the click.
        let _profile = crate::input_profile::profile_test_lock();
        crate::input_profile::set_input_profile(crate::input_profile::InputProfile::Desktop);
        let mut ta = laid_out("hello world");
        ta.select_all_text();
        right_click(&mut ta, 20.0, 50.0);
        assert!(ta.context_menu.is_open());
        // Seed a sentinel so we prove the menu's Copy actually wrote.
        crate::clipboard::set_text("SENTINEL");
        // Click the Copy row for real, routed through the widget's on_event so
        // the whole modal-capture → menu → verb path runs.
        let center = ta
            .context_menu
            .action_row_center(TextMenuAction::Copy)
            .expect("Copy row is laid out");
        let r = ta.on_event(&Event::MouseDown {
            pos: center,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        });
        assert_eq!(r, EventResult::Consumed);
        assert_eq!(crate::clipboard::get_text().as_deref(), Some("hello world"));
        assert!(
            !ta.context_menu.is_open(),
            "activating Copy closes the menu"
        );
    }
}
