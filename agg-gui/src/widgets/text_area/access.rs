//! What a [`TextArea`] tells a screen reader and does for one
//! ([`access`](crate::access)): its text by visual lines, the selection, and
//! the two requests a text takes.
//!
//! - `access/part.rs`: which part of a long text is told;
//! - `access/lines.rs`: the lines, kept from update to update;
//! - `access/measure.rs`: where a line's characters and words are.
//!
//! # The lines
//!
//! They are the rows the area paints, each with the spaces its wrap hides and
//! its line break. A caret between the last letter of a row and hidden spaces
//! is on that row for a client too. Where a wrap cuts a long word there are no
//! such spaces: the area paints the caret at the end of the upper row, and a
//! client is told the start of the lower one, as `access/runs.rs` counts every
//! place where two runs meet.
//!
//! The area wraps only what is near its view and guesses the rest
//! (`lazy_wrap.rs`). The lines told are never guesses: those the area has not
//! wrapped are wrapped here, by the same rule, for the client alone. The area
//! goes on with its guess, so its scroll bar and content height are the same
//! whether or not anyone listens, and once it wraps the line itself it finds
//! the rows already told. The lines are placed from the row at the top of the
//! view, so what is in view is told where it is painted.
//!
//! # A text that is ahead of its rows
//!
//! Someone else may write the shared buffer, and the rows follow at the next
//! layout. Until then the text is told as last laid out, selection and all,
//! and both requests are refused, as they were made for a text that is gone.
//! An area never laid out tells of no text.
//!
//! # While an input method composes
//!
//! The composition is told as part of the text, with the caret in it: it is on
//! the screen, and the user has to hear what is being composed. Setting the
//! text cancels it first, which puts back what it replaced; selecting is
//! refused, as it would cut the composition off from its caret.
//!
//! # Without the focus
//!
//! An area that does not have the focus has been left already, so a text a
//! client sets there is also the end of the edit: `on_edit_complete` is told
//! at once.

mod lines;
mod measure;
mod part;

use super::*;
use crate::access::ACCESS_TEXT_LIMIT;
use crate::{AccessAction, AccessActionKind, AccessNode, AccessRole, AccessText};

pub(super) use lines::AccessCache;

impl TextArea {
    /// The [`Widget::access_node`] of the area, holding its right-click menu
    /// or its suggestion list while that is open.
    pub(super) fn describe_for_access(&self) -> AccessNode {
        let mut node = AccessNode::new(AccessRole::MultilineTextInput)
            .with_disabled(!self.enabled_now())
            .with_read_only(self.read_only)
            .with_action(AccessActionKind::SetText)
            .with_action(AccessActionKind::SetTextSelection);
        if !self.hint.is_empty() {
            node = node.with_placeholder(self.hint.as_str());
        }
        if let Some(text) = self.text_for_access() {
            node = node.with_text(text);
        }
        if let Some(menu) = self.context_menu.access_node() {
            node = node.with_active_child(menu.active_child);
            for part in menu.virtual_children {
                node = node.with_virtual_child(part);
            }
        } else if let Some(list) = self.suggest_told() {
            node = list.describe_access(node);
        }
        node
    }

    /// The [`Widget::perform_access_action`] of the area. While its menu is
    /// open only the menu acts, as with the keys; then its suggestion list
    /// takes what is its own.
    pub(super) fn perform_for_access(&mut self, action: &AccessAction, part: Option<u64>) -> bool {
        if self.context_menu.is_open() {
            let (done, chosen) = self.context_menu.perform_access_action(action, part);
            if let Some(chosen) = chosen {
                self.apply_text_menu_action(chosen);
            }
            return done;
        }
        if !self.enabled_now() {
            return false;
        }
        if self.suggest_access(action, part) {
            self.selecting_drag = false;
            return true;
        }
        if part.is_some() {
            return false;
        }
        match action {
            AccessAction::SetText(text) => self.replace_text_for_access(text),
            AccessAction::SetTextSelection { anchor, caret } => {
                self.select_for_access(*anchor, *caret)
            }
            _ => false,
        }
    }

    /// Whether the rows are those of the text as it is now (see the module
    /// header).
    fn is_laid_out(&self) -> bool {
        let st = self.edit.borrow();
        let index = self.wrap_cache.index();
        index.row_count() > 0
            && self.cached_line_h > 0.0
            && index.epoch() == Some(st.epoch)
            && index.text_len() == st.text.len()
    }

    /// The text as it is told now.
    fn text_for_access(&self) -> Option<AccessText> {
        self.access.told(self)
    }

    /// Put `text` in place of all the text, as selecting all and pasting
    /// does. `false`, with all as it was, when the text is too long to be told
    /// whole or nothing of the new one passes the text filter. Both are asked
    /// of the text without a composition, which can hide a long selection. A
    /// filter that changes its mind when the text is put in has only ended the
    /// composition.
    ///
    /// An open suggestion list asks its provider again, as after typing.
    fn replace_text_for_access(&mut self, text: &str) -> bool {
        self.drop_stale_composition();
        let is_whole = self.committed_len() <= ACCESS_TEXT_LIMIT;
        if self.read_only || !is_whole || !self.is_laid_out() {
            return false;
        }
        let (text, _) = normalize_line_endings(text, 0);
        let Some(text) = self.text_filter_cut_between("", &text, "") else {
            return false;
        };
        let was = (!self.focused).then(|| self.committed_text());
        self.end_composition(true);
        let (anchor, caret) = self.anchor_and_caret();
        let epoch = self.edit.borrow().epoch;
        self.select_all_text();
        self.insert_str(text);
        if self.edit.borrow().epoch == epoch {
            self.set_caret_anchor(caret, anchor);
            crate::animation::request_draw();
            return false;
        }
        if was.is_some_and(|was| was != self.edit.borrow().text) {
            self.notify_edit_complete();
        }
        self.after_access_request();
        self.suggest_after_edit();
        true
    }

    /// Select from `anchor` to `caret`, as the arrow keys do, which close the
    /// suggestion list.
    fn select_for_access(&mut self, anchor: usize, caret: usize) -> bool {
        self.drop_stale_composition();
        if self.composition.is_some() || !self.is_laid_out() {
            return false;
        }
        let (anchor, caret) = {
            let st = self.edit.borrow();
            let floor = crate::widgets::text_field_core::floor_char_boundary;
            (floor(&st.text, anchor), floor(&st.text, caret))
        };
        self.set_caret_anchor(caret, anchor);
        self.after_access_request();
        self.suggest_close();
        true
    }

    /// What follows a key that edited or moved the caret (`event_impl.rs`).
    /// Touch handles and a drag of the mouse belong to the text and caret as
    /// they were.
    fn after_access_request(&mut self) {
        self.selecting_drag = false;
        self.touch_selection.hide();
        self.ensure_cursor_visible();
        self.focus_time = Some(crate::clock::now());
        crate::animation::request_draw();
    }
}
