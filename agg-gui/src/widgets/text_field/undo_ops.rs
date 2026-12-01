//! Undo / redo entry points for [`TextField`], split out of `text_field.rs`
//! (800-line cap). Each flushes the pending coalesced insert first, steps the
//! shared [`UndoBuffer`](crate::undo::UndoBuffer), re-clamps the caret to
//! the restored text, and reports the restored text to `on_change` only when
//! the step changed it.

use super::*;

impl TextField {
    pub(super) fn do_undo(&mut self) {
        self.flush_pending();
        let before = self.text();
        self.undo.undo();
        // Clamp positions in case the text changed length.
        let len = self.edit.borrow().text.len();
        let mut st = self.edit.borrow_mut();
        st.cursor = st.cursor.min(len);
        st.anchor = st.anchor.min(len);
        drop(st);
        self.ensure_cursor_visible();
        self.notify_change_since(&before);
    }

    pub(super) fn do_redo(&mut self) {
        self.flush_pending();
        let before = self.text();
        self.undo.redo();
        let len = self.edit.borrow().text.len();
        let mut st = self.edit.borrow_mut();
        st.cursor = st.cursor.min(len);
        st.anchor = st.anchor.min(len);
        drop(st);
        self.ensure_cursor_visible();
        self.notify_change_since(&before);
    }

    /// `notify_change` when the text differs from `before`: an undo or redo
    /// with nothing to step (an empty history, one an owner's `set_text`
    /// cleared) changes nothing, so `on_change` hears nothing.
    fn notify_change_since(&mut self, before: &str) {
        if self.edit.borrow().text != before {
            self.notify_change();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::event::Event;
    use crate::platform::{override_platform_for_thread, Platform};
    use crate::widget::Widget;

    const FONT_BYTES: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");

    fn ctrl(c: char) -> Event {
        Event::KeyDown {
            key: Key::Char(c),
            modifiers: Modifiers {
                ctrl: true,
                ..Modifiers::default()
            },
        }
    }

    /// Ctrl+Z / Ctrl+Y with nothing to undo or redo change nothing, so an
    /// owner's `on_change` (which records or applies each edit) hears nothing.
    #[test]
    fn undo_and_redo_with_nothing_to_do_fire_no_change() {
        let _windows = override_platform_for_thread(Platform::Windows);
        let changes = Rc::new(RefCell::new(Vec::<String>::new()));
        let sink = Rc::clone(&changes);
        let font = Arc::new(Font::from_slice(FONT_BYTES).expect("font"));
        let mut f = TextField::new(font)
            .with_text("20")
            .on_change(move |t| sink.borrow_mut().push(t.to_string()));
        f.layout(Size::new(400.0, 32.0));
        f.on_event(&Event::FocusGained);
        assert!(f.on_event(&ctrl('z')).is_consumed());
        assert!(f.on_event(&ctrl('y')).is_consumed());
        assert_eq!(f.text(), "20");
        assert!(changes.borrow().is_empty(), "got {:?}", changes.borrow());
        // a real undo still reports the text it restores
        f.on_event(&Event::KeyDown {
            key: Key::Char('5'),
            modifiers: Modifiers::default(),
        });
        f.on_event(&ctrl('z'));
        assert_eq!(changes.borrow().last().map(String::as_str), Some("20"));
    }
}
