//! What [`TextField`] says of itself to a screen reader, and what one can ask
//! of it. The vocabulary is in `access/node.rs` and `access/text.rs`; the
//! measured line is kept by `widgets/access_line.rs`.
//!
//! - The text told is the text shown. While an input method composes, that is
//!   the text with the composition in it, and the caret alone is told, where it
//!   is drawn: the offsets then match what is on the screen, and not what the
//!   field holds. So nothing can be selected by offsets until it ends.
//! - Of a masked password only bullets leave this file, one for each character;
//!   the offsets are those of the bullets, both ways.
//! - A text a client sets goes the way select all and paste does. A field that
//!   does not have the focus has been left already, so that is also the end of
//!   the edit there: `on_edit_complete` is told at once, where typing tells it
//!   as the focus leaves.
//! - While the right-click menu is open it is a part of the field, and takes
//!   the requests, as it takes the keys and the mouse. The field's own text is
//!   only read meanwhile.
//! - The open suggestion list is a part of it as well, and leaves it the focus
//!   and its own requests (`text_suggestion/access.rs`).
//! - A widget that is a `TextField` with a meaning of its own (a number box) is
//!   one thing to the user: the field, described and operated further by its
//!   [`AccessOwner`].

use super::*;
use crate::access::{
    AccessAction, AccessActionKind, AccessMask, AccessNode, AccessRole, AccessText,
};
use crate::text::TextMetrics;
use crate::widgets::text_field_core::floor_char_boundary;

/// What a wrapper makes of its field's node, and does on it. It hears of
/// actions by this because they are delivered to the field, not through the
/// widgets around it.
pub(crate) trait AccessOwner {
    /// Say more of `field`, which describes itself as `node`.
    fn describe(&self, field: &TextField, node: AccessNode) -> AccessNode;
    /// Do an `action` that is not one on the text.
    fn perform(&self, field: &mut TextField, action: &AccessAction) -> bool;
    /// A client has set the text of `field`, and the field's callbacks ran.
    fn text_set(&self, field: &mut TextField);
}

impl TextField {
    /// Have `owner` speak for the field.
    pub(crate) fn with_access_owner(mut self, owner: Rc<dyn AccessOwner>) -> Self {
        self.access_owner = Some(owner);
        self
    }

    pub(super) fn describe_access(&self) -> AccessNode {
        let masked = self.masking_active();
        let mut node = AccessNode::new(match masked {
            true => AccessRole::PasswordInput,
            false => AccessRole::TextInput,
        })
        .with_read_only(self.read_only)
        .with_text(self.access_text(masked))
        .with_action(AccessActionKind::SetText)
        .with_action(AccessActionKind::SetTextSelection);
        node.placeholder = Some(self.placeholder_text());
        if let Some(owner) = &self.access_owner {
            node = owner.describe(self, node);
        }
        if let Some(menu) = self.context_menu.access_node() {
            node.virtual_children = menu.virtual_children;
            node.active_child = menu.active_child;
        } else if let Some(list) = self.suggest_told() {
            node = list.describe_access(node);
        }
        node
    }

    fn access_text(&self, masked: bool) -> AccessText {
        let (text, shown_caret, composition) = self.shown_text();
        let (anchor, caret) = match composition {
            Some(_) => (shown_caret, shown_caret),
            None => self.anchor_and_caret(),
        };
        let place = |offset| match masked {
            true => AccessMask::offset(&text, offset),
            false => floor_char_boundary(&text, offset),
        };
        let (anchor, caret) = (place(anchor), place(caret));
        let shown = match masked {
            true => AccessMask::text(&text),
            false => text,
        };
        let font = self.active_font();
        let metrics = TextMetrics {
            ascent: font.ascender_px(self.font_size),
            descent: font.descender_px(self.font_size),
            ..Default::default()
        };
        let bottom = self.text_baseline(self.bounds.height, &metrics) - metrics.descent;
        let (lines, partial) = self
            .access_line
            .lines(shown, masked, caret, &font, self.font_size);
        AccessText::new(lines)
            .with_partial(partial)
            .with_selection(anchor, caret)
            .with_offset(self.text_insets().left - self.scroll_x, bottom)
    }

    pub(super) fn run_access_action(&mut self, action: &AccessAction, part: Option<u64>) -> bool {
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
        let done =
            self.suggest_access(action, part) || part.is_none() && self.run_text_action(action);
        if done {
            // A drag of the mouse belongs to the text and caret as they were.
            self.mouse_down = false;
            self.select_all_on_mouse_up = false;
        }
        done
    }

    /// Do `action` on the text, or have the owner do it.
    fn run_text_action(&mut self, action: &AccessAction) -> bool {
        let owner = self.access_owner.clone();
        match action {
            AccessAction::SetText(text) => {
                let done = self.replace_all(text);
                if let Some(owner) = owner.filter(|_| done) {
                    owner.text_set(self);
                }
                done
            }
            AccessAction::SetTextSelection { anchor, caret } => self.select_told(*anchor, *caret),
            _ => owner.is_some_and(|owner| owner.perform(self, action)),
        }
    }

    /// Put `text` in place of all the text, as selecting all and pasting does.
    /// `false` when the field's filters refuse it, which leaves the field and
    /// a composition in it as they were.
    fn replace_all(&mut self, text: &str) -> bool {
        if self.read_only {
            return false;
        }
        let was = self.text();
        // The composition was never in the text; what it hid is shown again.
        let composition = self.preedit.take();
        if !text.is_empty() {
            let selection = self.anchor_and_caret();
            self.select_all_text();
            if !self.do_insert(text, false) {
                let mut st = self.edit.borrow_mut();
                (st.anchor, st.cursor) = selection;
                drop(st);
                self.preedit = composition;
                return false;
            }
        } else if !was.is_empty() {
            // There is nothing to paste: select all and delete.
            self.select_all_text();
            self.do_delete(false, false);
        }
        self.touch_selection.hide();
        self.restart_blink();
        self.suggest_after_edit();
        self.suggest_back_to_text();
        if !self.focused && self.text() != was {
            self.notify_edit_complete();
            self.mark_text_committed();
        }
        true
    }

    /// Select from `anchor` to `caret`, offsets in the text as it was told.
    fn select_told(&mut self, anchor: usize, caret: usize) -> bool {
        if self.preedit.is_some() {
            return false;
        }
        let (anchor, caret) = match self.masking_active() {
            true => {
                let st = self.edit.borrow();
                let own = |offset| AccessMask::own_offset(&st.text, offset);
                (own(anchor), own(caret))
            }
            false => (anchor, caret),
        };
        self.set_anchor_and_caret(anchor, caret);
        // The selection it had already may be scrolled out of view.
        self.ensure_cursor_visible();
        self.touch_selection.hide();
        self.restart_blink();
        self.suggest_after_edit();
        self.suggest_back_to_text();
        true
    }
}
