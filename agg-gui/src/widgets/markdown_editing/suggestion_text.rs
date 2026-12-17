//! The rich editor's side of caret suggestions that needs the document: the
//! text a [`TextSuggestionProvider`](crate::widgets::TextSuggestionProvider)
//! is asked about, and accepting a row into the document.  The widget side
//! (when the list opens and closes, its keys, placement, painting) is
//! `editor_suggestions`; the controller and key map are
//! [`crate::widgets::text_suggestion`].
//!
//! # What the provider sees
//!
//! Not the document's markdown, which would mean serialising every block per
//! keystroke, but the plain text of the caret's block as the user sees it:
//!
//! * a paragraph, heading, list item or quote paragraph: its inlines' text,
//!   without any markdown punctuation (no `**`, no list marker, no `#`);
//! * a table cell: that cell's text;
//! * a code block: the caret's line of code, without its line break;
//! * a Raw block: nothing is asked.
//!
//! Each caret position is one character of that text, so the provider's
//! UTF-8 byte offsets map straight onto caret offsets: a run's characters are
//! themselves, a hard line break is `'\n'`, and any other atom (an image,
//! inline HTML, an autolink) is U+FFFC OBJECT REPLACEMENT CHARACTER.  `caret`
//! and the answer's span are byte offsets into that text.
//!
//! # Accepting
//!
//! An accepted row replaces its span as one undo step of its own (undo takes
//! the document back to the typed word), through the editor's edit pipeline:
//! the span is deleted and the insert typed in its place, so only the caret's
//! block is marked dirty and re-serialised, and the insert takes the style of
//! the word it replaces (a word typed inside bold stays bold; with an empty
//! span, the style typing there would get).  The insert is literal text, as
//! if typed: `*` stays a star.  Line endings become `'\n'`.  An insert of
//! several lines goes in the way Paste puts in plain text of several lines
//! (`editor_clipboard::insert_pasted`): read as markdown with each single line
//! break kept as a hard break, so in a paragraph the lines stay in that
//! paragraph; in a code block it is literal text, line breaks and all.  The
//! caret goes where the row's
//! [`caret_offset`](crate::widgets::TextSuggestion::caret_offset) puts it
//! inside the insert, or after it; when the insert did not go in as its
//! literal characters (markdown in a multi-line insert became formatting or
//! blocks), offsets inside it no longer exist and the caret goes after it.

use crate::widgets::text_field_core::floor_char_boundary;
use crate::widgets::text_suggestion::caret_in_insert;

use super::block::RichBlockKind;
use super::document::DocPosition;
use super::edit_error::RichEditError;
use super::edit_history::RichEditKind;
use super::edit_operations as ops;
use super::editor_clipboard::insert_pasted;
use super::inline::{InlineAtomKind, RichInline, RichInlineContent};
use super::inlines;
use super::selection::RichSelection;

/// What an atom other than a hard break is in the provider's text.
pub const SUGGESTION_ATOM_CHAR: char = '\u{FFFC}';

/// The text a suggestion provider is asked about at the caret (see the
/// module header) and where it sits in the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RichSuggestionText {
    /// The caret block's (cell's, code line's) plain text.
    pub(super) text: String,
    /// The caret, a byte offset into `text`.
    pub(super) caret: usize,
    /// The document position of `text`'s first character.
    origin: DocPosition,
}

impl RichSuggestionText {
    /// The document position of byte `byte` of the text (moved back to a
    /// character boundary, clamped to the end).
    pub(super) fn position(&self, byte: usize) -> DocPosition {
        let at = floor_char_boundary(&self.text, byte.min(self.text.len()));
        DocPosition {
            offset: self.origin.offset + self.text[..at].chars().count(),
            ..self.origin
        }
    }
}

impl super::editor_state::RichEditorState {
    /// The text the provider is asked about at the caret; `None` in a Raw
    /// block (or a position the document does not have).
    pub(super) fn suggestion_text(&self) -> Option<RichSuggestionText> {
        let caret = self.selection.caret;
        let block = self.document.blocks.get(caret.block_index)?;
        match block.kind {
            RichBlockKind::Raw => None,
            RichBlockKind::CodeBlock => {
                let code = &block.code_text;
                let at = inlines::char_to_byte(code, caret.offset);
                let start = code[..at].rfind('\n').map_or(0, |i| i + 1);
                let end = code[at..].find('\n').map_or(code.len(), |i| at + i);
                Some(RichSuggestionText {
                    text: code[start..end].to_string(),
                    caret: at - start,
                    origin: DocPosition {
                        offset: code[..start].chars().count(),
                        ..caret
                    },
                })
            }
            RichBlockKind::Table => {
                let cell = block.table_rows.get(caret.row)?.get(caret.column)?;
                Some(of_inlines(&cell.inlines, caret))
            }
            _ => Some(of_inlines(&block.inlines, caret)),
        }
    }

    /// Replaces bytes `start..start + len` of `context` (the caret's text as
    /// [`Self::suggestion_text`] gave it) with `insert`, as one undo step;
    /// see the module header.  The span is widened outward to character
    /// boundaries.  When the span already holds exactly the insert, only the
    /// caret moves.
    pub(super) fn accept_suggestion(
        &mut self,
        context: &RichSuggestionText,
        start: usize,
        len: usize,
        insert: &str,
        caret_offset: Option<usize>,
    ) -> Result<(), RichEditError> {
        let text = context.text.as_str();
        let lo = floor_char_boundary(text, start.min(text.len()));
        let mut hi = start.saturating_add(len).clamp(lo, text.len());
        while !text.is_char_boundary(hi) {
            hi += 1;
        }
        let prepared = normalize_line_ends(insert);
        let caret_byte = caret_in_insert(insert, caret_offset, normalize_line_ends, prepared.len());
        let caret_chars = prepared[..floor_char_boundary(&prepared, caret_byte)]
            .chars()
            .count();
        let (from, to) = (context.position(lo), context.position(hi));
        if text[lo..hi] == *prepared {
            let caret = DocPosition {
                offset: from.offset + caret_chars,
                ..from
            };
            self.set_selection(RichSelection::at(caret), false);
            return Ok(());
        }

        let code = self
            .document
            .blocks
            .get(from.block_index)
            .is_some_and(|b| b.kind == RichBlockKind::CodeBlock);
        let multi_line = prepared.contains('\n') && !code;
        let style = if code || lo == hi {
            None
        } else {
            word_style(self, from)
        };
        let total_chars = prepared.chars().count();
        // An Other step: never merged with the typing before it or after it,
        // so one undo takes back exactly the accept.
        self.apply_edit(RichEditKind::Other, None, multi_line, &mut |document, _| {
            let at = ops::delete_range(document, from, to)?.caret;
            let after = if multi_line {
                insert_pasted(document, at, &prepared, None, style.as_ref())?
            } else {
                ops::insert_text(document, at, &prepared, style.as_ref())?
            };
            let end = after.caret;
            let literal = end.block_index == at.block_index
                && end.row == at.row
                && end.column == at.column
                && end.offset == at.offset + total_chars;
            let caret = if literal {
                DocPosition {
                    offset: at.offset + caret_chars,
                    ..end
                }
            } else {
                end
            };
            Ok((RichSelection::at(caret), true))
        })
    }
}

/// The provider's text of a list of inlines, with the caret at `caret`.
fn of_inlines(list: &[RichInline], caret: DocPosition) -> RichSuggestionText {
    let mut text = String::new();
    for inline in list {
        match &inline.content {
            RichInlineContent::Run(run) => text.push_str(&run.text),
            RichInlineContent::Atom(atom) if atom.kind == InlineAtomKind::HardBreak => {
                text.push('\n')
            }
            RichInlineContent::Atom(_) => text.push(SUGGESTION_ATOM_CHAR),
        }
    }
    let at = inlines::char_to_byte(&text, caret.offset);
    RichSuggestionText {
        text,
        caret: at,
        origin: DocPosition { offset: 0, ..caret },
    }
}

/// The style of the replaced word: the run its first character is in, links
/// and inline code included.  `None` (typing's rule) when that is an atom.
fn word_style(
    state: &super::editor_state::RichEditorState,
    from: DocPosition,
) -> Option<RichInline> {
    let list = state
        .document
        .blocks
        .get(from.block_index)?
        .inlines_at(from.row, from.column)?;
    let (index, _) = inlines::locate(list, from.offset, true).ok()?;
    list.get(index)
        .filter(|inline| inline.is_run())
        .map(|inline| inline.with_text(""))
}

/// Line endings as the editor keeps them: `"\r\n"` and a lone `'\r'` become
/// `'\n'`.
fn normalize_line_ends(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}
