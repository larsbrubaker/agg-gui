//! The rich editor's line clipboard, Rust-only: with
//! [`RichEditorState::line_clipboard_when_empty`] on and nothing selected,
//! Copy, Cut and Paste work on the caret's whole block, as a code editor's do
//! on the caret's line (VS Code's `editor.emptySelectionClipboard`, and the
//! `TextArea`'s `with_line_clipboard_when_empty`).
//!
//! The rendered "line" is the block the caret is in, not a wrapped row: its
//! paragraph, heading, list item or quote paragraph, a table (a row or cell
//! would leave a ragged table, and a table moves as one piece in the rendered
//! view) or a Raw block (a rule, an HTML block, a picture on its own). A code
//! block is the exception: it shows lines of its own, so there the unit is the
//! caret's code line, as in a code editor.
//!
//! - Copy takes the block as a whole-block selection
//!   ([`super::edit_operations::whole_block`]) through the selection copy's
//!   own slicing and clipboard writing ([`super::paste_operations::slice`],
//!   `put_on_clipboard` in `editor_clipboard`), so it keeps its kind and
//!   styles, with a line break ending its plain text. A code line goes as its
//!   text, kept literal. Either way the clipboard text is marked as a line
//!   copy ([`crate::clipboard::set_line_text`]).
//! - Cut copies it, then removes it as one undo step: the block through the
//!   selection delete ([`super::edit_operations::delete_selection`]), a code
//!   line with its line break (the last line with the break before it, so no
//!   empty line is left). The caret goes to the block (or code line) that
//!   takes the cut one's place, the next one or, after the last, the one
//!   above, at the same offset clamped to its length.
//! - Paste with nothing selected, while the clipboard still holds exactly a
//!   line copy's text ([`crate::clipboard::is_line_copy`]), puts the copied
//!   block in as a block of its own above the caret's block
//!   ([`super::paste_insert::insert_blocks_before`]), and the caret stays
//!   where it was in its own block, so pasting again stacks another copy
//!   above. In a code block the text goes in at the start of the caret's code
//!   line instead. One undo step. A line copy from a plain text area pastes
//!   as the paragraph its text reads as. With a selection, or any other
//!   clipboard text, Paste is the ordinary paste in `editor_clipboard`.

use super::block::{RichBlock, RichBlockKind};
use super::document::{DocPosition, RichDocument};
use super::edit_error::RichEditError;
use super::edit_history::RichEditKind;
use super::edit_operations as ops;
use super::editor_state::RichEditorState;
use super::inline::RichInline;
use super::paste_insert::insert_blocks_before;
use super::paste_operations::{parse_clipboard_text, slice};
use super::selection::RichSelection;

impl RichEditorState {
    /// Copy with nothing selected: the caret's block (or code line) onto the
    /// clipboard as a line copy; false when there is nothing to copy.
    pub(super) fn copy_caret_block(&mut self) -> Result<bool, RichEditError> {
        let caret = self.selection.caret;
        let Some(block) = self.document.blocks.get(caret.block_index) else {
            return Ok(false);
        };
        let fragment = if block.kind == RichBlockKind::CodeBlock {
            let (start, end) = code_line(&block.code_text, caret.offset);
            let line: String = block
                .code_text
                .chars()
                .skip(start)
                .take(end - start)
                .filter(|&c| c != '\n')
                .collect();
            code_line_fragment(line)
        } else {
            slice(
                &self.document,
                ops::whole_block(&self.document, caret.block_index),
            )?
        };
        Ok(self.put_on_clipboard(fragment, true))
    }

    /// Cut with nothing selected: copies the caret's block (or code line),
    /// then removes it as one undo step.
    pub(super) fn cut_caret_block(&mut self) -> Result<(), RichEditError> {
        if !self.copy_caret_block()? {
            return Ok(());
        }
        self.apply_edit(
            RichEditKind::Other,
            None,
            false,
            &mut |document, selection| {
                let caret = selection.caret;
                let code = document
                    .blocks
                    .get(caret.block_index)
                    .is_some_and(|b| b.kind == RichBlockKind::CodeBlock);
                if code {
                    cut_code_line(document, caret)
                } else {
                    cut_block(document, caret)
                }
            },
        )
    }

    /// Paste a line copy above the caret's block (see the module header):
    /// `text` is the clipboard text with `\n` line endings, `fragment` the
    /// copied blocks when the copy came from a rich editor.
    pub(super) fn paste_above_caret_block(
        &mut self,
        text: &str,
        fragment: Option<RichDocument>,
    ) -> Result<(), RichEditError> {
        let mut fragment = fragment
            .unwrap_or_else(|| parse_clipboard_text(text.strip_suffix('\n').unwrap_or(text)));
        if fragment.blocks.is_empty() {
            // An empty line: an empty paragraph.
            let mut paragraph = RichBlock::new(RichBlockKind::Paragraph);
            paragraph.dirty = true;
            fragment.blocks.push(paragraph);
        }
        self.apply_edit(
            RichEditKind::Other,
            None,
            true,
            &mut |document, selection| {
                let caret = selection.caret;
                let code = document
                    .blocks
                    .get(caret.block_index)
                    .filter(|b| b.kind == RichBlockKind::CodeBlock)
                    .map(|b| code_line(&b.code_text, caret.offset).0);
                if let Some(line_start) = code {
                    let at = DocPosition {
                        offset: line_start,
                        ..caret
                    };
                    ops::insert_text(document, at, text, None)?;
                    let after = DocPosition {
                        offset: caret.offset + text.chars().count(),
                        ..caret
                    };
                    return Ok((RichSelection::at(after), true));
                }
                let added = insert_blocks_before(document, caret.block_index, &fragment)?;
                let after = DocPosition {
                    block_index: caret.block_index + added,
                    ..caret
                };
                Ok((RichSelection::at(after), added > 0))
            },
        )
    }
}

/// Removes block `caret.block_index` whole; the caret goes to the block that
/// takes its place at the same offset, clamped.
fn cut_block(
    document: &mut RichDocument,
    caret: DocPosition,
) -> Result<(RichSelection, bool), RichEditError> {
    let index = caret.block_index;
    let only_empty = document.blocks.len() == 1
        && document.blocks[0].kind == RichBlockKind::Paragraph
        && document.text_length(DocPosition::new(0, 0)) == 0;
    if only_empty {
        // Nothing to take out: the document is one empty paragraph already.
        return Ok((RichSelection::at(caret), false));
    }
    ops::delete_selection(document, ops::whole_block(document, index))?;
    let target = index.min(document.blocks.len().saturating_sub(1));
    let mut position = DocPosition::new(target, 0);
    if document.blocks.get(target).is_some() {
        position.offset = caret.offset.min(document.text_length(position));
    }
    Ok((RichSelection::at(position), true))
}

/// Removes the caret's code line with its line break (the last line with the
/// break before it); the caret goes to the code line that takes its place at
/// the same column, clamped.
fn cut_code_line(
    document: &mut RichDocument,
    caret: DocPosition,
) -> Result<(RichSelection, bool), RichEditError> {
    let code = &document.blocks[caret.block_index].code_text;
    let (start, end) = code_line(code, caret.offset);
    let column = caret.offset.clamp(start, end) - start;
    let ends_with_break = end > start && code.chars().nth(end - 1) == Some('\n');
    let (from, to) = if ends_with_break || start == 0 {
        (start, end)
    } else {
        (start - 1, end)
    };
    if from == to {
        return Ok((RichSelection::at(caret), false));
    }
    let at = |offset| DocPosition { offset, ..caret };
    ops::delete_range(document, at(from), at(to))?;
    let code = &document.blocks[caret.block_index].code_text;
    // The next line moved up to `from`; after the last line, `from` is the
    // end of the line above.
    let (line_start, line_end) = code_line(code, from);
    let line_length = code
        .chars()
        .skip(line_start)
        .take(line_end - line_start)
        .take_while(|&c| c != '\n')
        .count();
    let offset = line_start + column.min(line_length);
    Ok((RichSelection::at(at(offset)), true))
}

/// The code line holding char `offset` of `code`, as a char range from its
/// start to past its `\n` (or to the end of the code on the last line).
fn code_line(code: &str, offset: usize) -> (usize, usize) {
    let chars: Vec<char> = code.chars().collect();
    let offset = offset.min(chars.len());
    let start = chars[..offset]
        .iter()
        .rposition(|&c| c == '\n')
        .map_or(0, |i| i + 1);
    let end = chars[offset..]
        .iter()
        .position(|&c| c == '\n')
        .map_or(chars.len(), |i| offset + i + 1);
    (start, end)
}

/// A copied code line as a fragment: one paragraph of its literal text.
fn code_line_fragment(line: String) -> RichDocument {
    let mut paragraph = RichBlock::new(RichBlockKind::Paragraph);
    paragraph.dirty = true;
    if !line.is_empty() {
        paragraph.inlines.push(RichInline::run(line));
    }
    let mut fragment = RichDocument::new();
    fragment.blocks.push(paragraph);
    fragment
}
