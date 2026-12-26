//! What [`DragValue`] says of itself to a screen reader, and what one can ask
//! of it; the vocabulary is in `access/node.rs`.
//!
//! It is a number that is stepped and set, through the code a drag uses. A
//! value with no snap interval moves by what one pixel of a drag moves it. A
//! click opens the inline edit as the mouse's does. The mouse's press has given
//! the focus by then; here the widget asks for it, and has it by the next
//! layout, before anything of the edit is told.
//!
//! During an inline edit it is the text being typed instead: the value stays
//! what it was until Enter or the loss of focus takes the text over, so neither
//! it nor its steps are told meanwhile. The edit has a caret and no selection,
//! so a request to select more than a place in it is refused.

use super::DragValue;
use crate::access::{
    AccessAction, AccessActionKind, AccessNode, AccessRange, AccessRole, AccessText,
};
use crate::focus::{next_focus_id, request_focus};
use crate::text::measure_advance;

impl DragValue {
    pub(super) fn describe_access(&self) -> AccessNode {
        let node = AccessNode::new(AccessRole::SpinButton);
        if self.editing {
            return node
                .with_text(self.edit_access_text())
                .with_action(AccessActionKind::SetText)
                .with_action(AccessActionKind::SetTextSelection);
        }
        let mut node = node
            .with_value(self.display_text())
            .with_action(AccessActionKind::Click);
        let step = self.access_step();
        if step.is_some() {
            node = node
                .with_action(AccessActionKind::Increment)
                .with_action(AccessActionKind::Decrement);
        }
        // Platforms do arithmetic on a range, so none of it may be infinite.
        if [self.value, self.min, self.max]
            .iter()
            .all(|v| v.is_finite())
        {
            let mut range = AccessRange::new(self.value, self.min, self.max);
            range.step = step;
            node = node
                .with_range(range)
                .with_action(AccessActionKind::SetValue);
        }
        node
    }

    /// How far one step goes: the snap interval, else a pixel of a drag.
    fn access_step(&self) -> Option<f64> {
        let step = match self.step > 0.0 {
            true => self.step,
            false => self.speed.abs(),
        };
        (step.is_finite() && step > 0.0).then_some(step)
    }

    /// The text being typed, centred as `paint` draws it.
    fn edit_access_text(&self) -> AccessText {
        let caret = self.cursor_byte_offset(self.edit_cursor);
        let (font, size) = (&self.font, self.font_size);
        let text = self.edit_text.clone();
        let (lines, partial) = self.access_line.lines(text, false, caret, font, size);
        let width = measure_advance(font, &self.edit_text, size);
        let height = font.ascender_px(size) + font.descender_px(size);
        AccessText::new(lines)
            .with_partial(partial)
            .with_selection(caret, caret)
            .with_offset(
                (self.bounds.width - width) * 0.5,
                (self.bounds.height - height) * 0.5,
            )
    }

    pub(super) fn run_access_action(&mut self, action: &AccessAction) -> bool {
        let done = self.run_action(action);
        if done {
            // A drag of the mouse goes on from the value as it was.
            self.dragging = false;
            self.mouse_pressed = false;
        }
        done
    }

    fn run_action(&mut self, action: &AccessAction) -> bool {
        if self.editing {
            return match action {
                AccessAction::SetText(text) => self.replace_edit_text(text),
                AccessAction::SetTextSelection { anchor, caret } if anchor == caret => {
                    let before = self
                        .edit_text
                        .char_indices()
                        .take_while(|(at, _)| at < caret);
                    self.edit_cursor = before.count();
                    true
                }
                _ => false,
            };
        }
        // Another widget may have moved the bound value since the last layout.
        let now = self.external_cell_value().unwrap_or(self.value);
        if *action == AccessAction::Click {
            self.value = now;
            self.enter_edit_mode();
            if !self.focused {
                let id = self.focus_id.get_or_insert_with(next_focus_id);
                request_focus(*id);
            }
            return true;
        }
        let step = self.access_step();
        let value = match (action, step) {
            (AccessAction::Increment, Some(step)) => now + step,
            (AccessAction::Decrement, Some(step)) => now - step,
            (AccessAction::SetValue(value), _) => *value,
            _ => return false,
        };
        self.value = now;
        self.change_value(value);
        true
    }

    /// Type `text` in place of the edit's; refused whole when a key of it would
    /// be, since a number that lost a character is another number.
    fn replace_edit_text(&mut self, text: &str) -> bool {
        let was = (std::mem::take(&mut self.edit_text), self.edit_cursor);
        self.edit_cursor = 0;
        let typed = text.trim().chars().all(|c| self.type_char(c));
        if !typed {
            (self.edit_text, self.edit_cursor) = was;
        }
        typed
    }
}
