//! What a key does to an open caret suggestion list, decided before the
//! editor sees the key: the one key map the editors share, so a
//! [`TextField`](crate::widgets::TextField) (`text_field/suggestions.rs`), a
//! [`TextArea`](crate::widgets::TextArea) (`text_area/suggestions.rs`) and
//! the rich Markdown editor (`markdown_editing/editor_suggestions.rs`)
//! cannot drift apart. The controller acts on the list itself here (moves
//! the highlight, closes it); the editor does what needs the text (asking
//! the provider, accepting a row, placing the list) from the answer.
//!
//! The single-line field and the multi-line editors differ in one place,
//! the lone row: in a single-line field
//! Up and Down have nothing else to do, so they stay the list's; in a
//! multi-line area they are how the caret leaves the line, so with nothing
//! to choose between they close the list and move the caret.

use super::TextSuggestionController;
use crate::event::{Key, Modifiers};

/// The list's answer to a key (see [`TextSuggestionController::preview_key`])
/// or to a screen reader ([`TextSuggestionController::access_action`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SuggestKey {
    /// Not the list's key: the editor handles it.
    Pass,
    /// Ctrl+Space: ask the provider at the caret now. Taken.
    Query,
    /// The highlight moved: place the list again, as the footer comes and
    /// goes with the highlighted row's description. Taken.
    Moved,
    /// Accept row `index`. Taken.
    Accept(usize),
    /// The list closed (Escape). Taken.
    Closed,
    /// The list closed and the editor handles the key as well (Shift+Tab,
    /// Enter when it does not accept, a lone row's Up or Down in a
    /// multi-line editor).
    ClosedPass,
}

impl SuggestKey {
    /// Whether the key is the list's alone, so the editor must not act on it.
    pub(crate) fn is_taken(self) -> bool {
        !matches!(self, SuggestKey::Pass | SuggestKey::ClosedPass)
    }
}

impl TextSuggestionController {
    /// C# `Field_PreviewKeyDown`: what `key` does to the list. Ctrl+Space
    /// (Ctrl on Mac too, as in VS Code: Cmd+Space belongs to Spotlight) asks
    /// the provider whether or not the list is open; the other keys are the
    /// list's only while it is open and no Ctrl, Alt or Meta is held.
    /// `multi_line` is the editor's kind (see the module docs).
    pub(crate) fn preview_key(&self, key: &Key, mods: Modifiers, multi_line: bool) -> SuggestKey {
        if *key == Key::Char(' ') && mods.ctrl && !mods.alt && !mods.shift {
            return SuggestKey::Query;
        }
        if !self.is_open() || mods.ctrl || mods.alt || mods.meta {
            return SuggestKey::Pass;
        }
        let rows = self.state.borrow().suggestions.suggestions.len();
        let page = self.visible_row_count().saturating_sub(1).max(1) as i64;
        let vertical = matches!(
            key,
            Key::ArrowDown | Key::ArrowUp | Key::PageDown | Key::PageUp
        );
        if vertical && !mods.shift && multi_line && rows < 2 {
            self.close();
            return SuggestKey::ClosedPass;
        }
        match key {
            Key::ArrowDown if !mods.shift => self.move_highlight(1, true),
            Key::ArrowUp if !mods.shift => self.move_highlight(-1, true),
            Key::PageDown if !mods.shift => self.move_highlight(page, false),
            Key::PageUp if !mods.shift => self.move_highlight(-page, false),
            Key::Enter if !mods.shift && !self.accepts_on_enter() => {
                self.close();
                return SuggestKey::ClosedPass;
            }
            Key::Enter | Key::Tab if !mods.shift => {
                return SuggestKey::Accept(self.highlight_index());
            }
            Key::Tab => {
                // Shift+Tab keeps doing what it does in the editor (focus
                // the previous control, outdent); the list must not be left
                // hanging.
                self.close();
                return SuggestKey::ClosedPass;
            }
            Key::Escape => {
                self.close();
                return SuggestKey::Closed;
            }
            _ => return SuggestKey::Pass,
        }
        SuggestKey::Moved
    }
}
