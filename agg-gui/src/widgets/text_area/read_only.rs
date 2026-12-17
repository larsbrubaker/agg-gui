//! `TextArea`'s read-only mode: text the user may read, select, copy and
//! scroll but not change, the multi-line counterpart of `TextField`'s
//! `read_only`. Unlike a disabled area (`enabled.rs`) it takes focus, keeps
//! its caret and drawn colours, and answers caret navigation, Select All,
//! Copy, the wheel and the scroll bar.
//!
//! What is refused, and where:
//! * every edit funnel in `edit_ops.rs` (`insert_str`, `delete`,
//!   `delete_word`, `delete_to_line_start`, `indent_selection`,
//!   `outdent_selection`, `replace_before_caret_now`) returns without
//!   changing anything, so a path added later cannot edit by accident;
//! * the keys that edit (`event_impl.rs`): typed characters (Space among
//!   them), Enter, Backspace and Delete are not consumed, so they reach the
//!   app's unconsumed-key handling; Cut, Paste, Undo and Redo chords are
//!   consumed and do nothing, so the app does not act on a chord meant for
//!   the text. This differs from a read-only `TextField` in one key: the
//!   field consumes Space (agg-sharp's `Keys.Space` case,
//!   `text_field/vertical_keys.rs`), while the area leaves it to the app, as
//!   it does every other typed character;
//! * Tab and Shift+Tab are not consumed, so focus moves to the next or
//!   previous widget (the `App`'s focus traversal) instead of indenting;
//! * the key intercept still runs, so an app's chords keep working, but it
//!   may not change the text: a change it makes through the shared edit state
//!   is reverted after it returns, whether or not it called
//!   `TextEditState::note_text_change`. An app that loads or replaces the text
//!   of a read-only area does it outside the callback (through the bound edit
//!   state, or `set_text`);
//! * undo and redo (`undo.rs`) do nothing and report nothing to undo;
//! * input methods (`ime.rs`): no commit, no composition, no resumed
//!   dictation; the widget reports that it takes no text input, so no
//!   on-screen keyboard opens, and asks for no autocorrect
//!   (`keyboard_hints.rs`);
//! * the right-click menu (`context_menu.rs`) and the touch toolbar
//!   (`touch_select.rs`) offer Copy and Select All but not Cut or Paste.
//!
//! The key gate is `read_only_key`, and the intercept's edit is put back
//! with `keep_text_if_read_only` and `restore_kept_text`, all called from
//! `event_impl.rs`.
//!
//! Text set by the program (`set_text`, `set_text_as_undo_baseline`, a bound
//! edit state) is not affected: read-only is about the user.

use super::*;

/// The text, caret and anchor of a read-only area before its key intercept
/// ran, put back if the intercept edited the shared edit state.
pub(super) struct KeptText {
    text: String,
    cursor: usize,
    anchor: usize,
}

impl TextArea {
    /// Make the area read-only (`true`) or editable (`false`, the default).
    /// A read-only area still focuses, selects, copies and scrolls.
    pub fn with_read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Change the read-only flag after the area is built. Turning it on
    /// cancels an input-method composition in progress and closes the
    /// suggestion list (`suggestions.rs`); focus, the caret and the
    /// selection stay.
    pub fn set_read_only(&mut self, read_only: bool) {
        if self.read_only == read_only {
            return;
        }
        if read_only {
            self.end_composition(true);
            self.suggest_close();
        }
        self.read_only = read_only;
        crate::animation::request_draw();
    }

    /// Whether the user is kept from editing the text.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// What a read-only area does with a key that would edit: `Some(result)`
    /// ends the key's handling, `None` lets the ordinary handling run (caret
    /// moves, Select All, Copy, and every key while editable). Typed
    /// characters (Space too, unlike a read-only `TextField`), Enter,
    /// Backspace, Delete and Tab are not consumed (Tab then moves focus); the
    /// Cut, Paste, Undo and Redo chords are consumed and do nothing. `cmd` is
    /// Ctrl or Cmd held.
    pub(super) fn read_only_key(&self, key: &Key, cmd: bool) -> Option<EventResult> {
        if !self.read_only {
            return None;
        }
        match key {
            Key::Backspace | Key::Delete | Key::Enter | Key::Tab => Some(EventResult::Ignored),
            Key::Char('x' | 'X' | 'v' | 'V' | 'z' | 'Z' | 'y' | 'Y') if cmd => {
                Some(EventResult::Consumed)
            }
            Key::Char(_) if !cmd => Some(EventResult::Ignored),
            _ => None,
        }
    }

    /// The text, caret and anchor now, when read-only (`None` otherwise), to
    /// hand to [`restore_kept_text`](Self::restore_kept_text) after the key
    /// intercept ran.
    pub(super) fn keep_text_if_read_only(&self) -> Option<KeptText> {
        self.read_only.then(|| {
            let st = self.edit.borrow();
            KeptText {
                text: st.text.clone(),
                cursor: st.cursor,
                anchor: st.anchor,
            }
        })
    }

    /// Put back `kept` if the intercept edited a read-only area: the text
    /// differs from `kept`, or the content epoch moved from `epoch_before`.
    /// Comparing the text catches an intercept that changed it without
    /// calling `note_text_change`; the restore itself calls it, so the wrap
    /// cache is rebuilt either way. The undo history keeps its steps and takes
    /// the restored text as where the next one starts, as for any change made
    /// from outside.
    pub(super) fn restore_kept_text(&mut self, kept: KeptText, epoch_before: u64) {
        let edited = {
            let st = self.edit.borrow();
            st.epoch != epoch_before || st.text != kept.text
        };
        if !edited {
            return;
        }
        {
            let mut st = self.edit.borrow_mut();
            st.text = kept.text;
            st.cursor = kept.cursor.min(st.text.len());
            st.anchor = kept.anchor.min(st.text.len());
            st.note_text_change();
        }
        self.begin_undoable_edit();
        self.mark_dirty();
        crate::animation::request_draw();
    }
}
