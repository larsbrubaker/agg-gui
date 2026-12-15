//! Cut, copy and paste between the rich editor and the clipboard — a port of
//! agg-sharp's `RichEditorClipboard.cs`, over agg-gui's [`crate::clipboard`].
//!
//! Copy puts the text a reader sees on the clipboard as the plain text —
//! pasting into a plain field anywhere else gives the words, not markdown
//! punctuation — and the selection's markdown rendered as styled HTML for
//! rich targets (mail, documents), through the viewer's
//! [`crate::widgets::markdown::to_styled_html`] in a light, default theme.
//! The clipboard holds only text and HTML, so the editor also keeps the
//! copied fragment itself: a paste whose clipboard text is still that copy's
//! text inserts the fragment, styles and all.  Any other clipboard text is read as markdown,
//! so text written with **bold**, lists or headings pastes formatted, except
//! that a single line break stays a line break.  A single plain line goes in
//! as typing would, in the caret's style.  A code block takes only plain text
//! and a table cell one line.  A paste is never merged with typing in the
//! undo history.
//!
//! With [`RichEditorState::line_clipboard_when_empty`] on, Copy and Cut with
//! nothing selected take the caret's whole block and Paste puts such a copy
//! in above the caret's block (`editor_line_clipboard`); they go through
//! [`RichEditorState::put_on_clipboard`] and the copied fragment here too.

use std::cell::RefCell;

use crate::clipboard;
use crate::widgets::markdown::{to_styled_html, HtmlStyleTheme};

use super::block::RichBlockKind;
use super::document::{DocPosition, RichDocument};
use super::edit_error::RichEditError;
use super::edit_history::RichEditKind;
use super::edit_operations as ops;
use super::editor_state::RichEditorState;
use super::inline::RichInline;
use super::markdown_writer;
use super::paste_operations::{parse_clipboard_text, slice, visible_text};
use super::selection::RichSelection;
use super::style_operations::typing_style;

/// The last copy's fragment and the plain text it put on the clipboard, which
/// identifies it on paste.  Shared by every editor on the UI thread, as the
/// clipboard is, so a copy from one notes field pastes formatted into
/// another.
struct Copied {
    fragment: RichDocument,
    text: String,
}

thread_local! {
    static COPIED: RefCell<Option<Copied>> = const { RefCell::new(None) };
}

impl RichEditorState {
    /// Copies the selection; false when nothing is selected.  With nothing
    /// selected and [`Self::line_clipboard_when_empty`] on it copies the
    /// caret's block instead (`editor_line_clipboard`).
    pub fn copy(&mut self) -> Result<bool, RichEditError> {
        if self.selection.is_empty() {
            if self.line_clipboard_when_empty {
                return self.copy_caret_block();
            }
            return Ok(false);
        }
        let fragment = slice(&self.document, self.selection)?;
        Ok(self.put_on_clipboard(fragment, false))
    }

    /// Puts a copied fragment on the clipboard, as plain text and styled
    /// HTML, and keeps it for a paste; false when it is empty.  A `line` copy
    /// (a whole block taken with nothing selected) ends its text with a line
    /// break, as a copied line does, and is marked as a line copy
    /// ([`clipboard::set_line_text`]) so it pastes as a block of its own.
    pub(super) fn put_on_clipboard(&self, fragment: RichDocument, line: bool) -> bool {
        if fragment.blocks.is_empty() {
            return false;
        }

        let markdown = markdown_writer::write(&fragment);
        let mut text = visible_text(&fragment);
        if text.is_empty() {
            // An image alone has no visible text; its markdown still says what was copied.
            text = markdown.trim().to_string();
        }
        if line {
            text.push('\n');
        }

        // A light, default theme rather than the editor's: a copy from a dark theme would otherwise carry its
        // dark background and light text into the mail or document it is pasted into.
        let neutral = HtmlStyleTheme {
            default_font_size: self.copy_font_size,
            ..HtmlStyleTheme::default()
        };
        let html = to_styled_html(&markdown, &neutral);
        match (html.trim().is_empty(), line) {
            (true, false) => clipboard::set_text(&text),
            (true, true) => clipboard::set_line_text(&text),
            (false, false) => clipboard::set_rich_text(&text, &html),
            (false, true) => clipboard::set_line_rich_text(&text, &html),
        }
        remember_copy(fragment, &text);
        true
    }

    /// Copies the selection, then deletes it as one undo step.  With nothing
    /// selected and [`Self::line_clipboard_when_empty`] on it cuts the
    /// caret's block instead (`editor_line_clipboard`).
    pub fn cut(&mut self) -> Result<(), RichEditError> {
        if self.selection.is_empty() && self.line_clipboard_when_empty {
            return self.cut_caret_block();
        }
        if self.copy()? {
            self.apply_edit(
                RichEditKind::Other,
                None,
                false,
                &mut |document, selection| Ok((ops::delete_selection(document, selection)?, true)),
            )?;
        }
        Ok(())
    }

    /// Pastes at the caret, replacing the selection in the same undo step.
    /// The host's paste handlers get the first chance, so an application can
    /// paste an image itself.
    pub fn paste(&mut self) -> Result<(), RichEditError> {
        let mut handled = false;
        for handler in &mut self.paste_requested {
            handled |= handler();
        }
        if handled {
            return Ok(());
        }

        let Some(text) = clipboard::get_text().filter(|t| !t.is_empty()) else {
            return Ok(());
        };
        let line_copy = clipboard::is_line_copy(&text);
        let text = text.replace("\r\n", "\n");
        let fragment = copied_fragment(&text);
        if line_copy && self.line_clipboard_when_empty && self.selection.is_empty() {
            return self.paste_above_caret_block(&text, fragment);
        }
        let pending = self.pending_style;
        self.apply_edit(
            RichEditKind::Other,
            None,
            true,
            &mut |document, selection| {
                let caret = if selection.is_empty() {
                    selection.caret
                } else {
                    ops::delete_selection(document, selection)?.caret
                };
                let kind = document
                    .blocks
                    .get(caret.block_index)
                    .map_or(RichBlockKind::Paragraph, |b| b.kind);
                let style: Option<RichInline> = if pending.is_empty() || kind == RichBlockKind::Raw
                {
                    None
                } else {
                    typing_style(document, caret).map(|base| pending.apply_pending(&base))
                };
                Ok((
                    insert_pasted(document, caret, &text, fragment.as_ref(), style.as_ref())?,
                    true,
                ))
            },
        )
    }
}

/// Puts pasted `text` (line endings already `\n`) in at `caret`, as Paste
/// does once the selection is gone: `fragment` (the editor's own copy) when
/// given; in a code block only plain text; a single plain line as typing
/// would, in `plain_style` (the caret's style when `None`); anything else read
/// as markdown, a single line break staying a line break
/// ([`parse_clipboard_text`]), and inserted as a fragment.  A multi-line
/// suggestion goes in this way too (`suggestion_text`).
pub(super) fn insert_pasted(
    document: &mut RichDocument,
    caret: DocPosition,
    text: &str,
    fragment: Option<&RichDocument>,
    plain_style: Option<&RichInline>,
) -> Result<RichSelection, RichEditError> {
    let kind = document
        .blocks
        .get(caret.block_index)
        .map_or(RichBlockKind::Paragraph, |b| b.kind);
    if kind == RichBlockKind::CodeBlock {
        let plain = fragment.map_or_else(|| text.to_string(), visible_text);
        return ops::insert_text(document, caret, &plain, None);
    }

    let parsed;
    let pasted = match fragment {
        Some(fragment) => fragment,
        None => {
            parsed = parse_clipboard_text(text);
            if let Some(line) = plain_line(&parsed) {
                return ops::insert_text(document, caret, &line, plain_style);
            }
            &parsed
        }
    };
    super::paste_insert::insert_document(document, caret, pasted)
}

/// Keeps `fragment` as the latest copy, identified by its clipboard `text`.
pub(super) fn remember_copy(fragment: RichDocument, text: &str) {
    let text = text.replace("\r\n", "\n");
    COPIED.with(|slot| *slot.borrow_mut() = Some(Copied { fragment, text }));
}

/// The latest copy's fragment when `text` (line endings already `\n`) is
/// still what it put on the clipboard.  A system clipboard may hand back line
/// endings of its own, so the copy is recognised by its text alone.
pub(super) fn copied_fragment(text: &str) -> Option<RichDocument> {
    COPIED.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|copied| copied.text == text)
            .map(|copied| copied.fragment.deep_clone())
    })
}

/// The text of a parsed paste that is one paragraph with no formatting at
/// all, or `None`.
fn plain_line(parsed: &RichDocument) -> Option<String> {
    let [block] = parsed.blocks.as_slice() else {
        return None;
    };
    if block.kind != RichBlockKind::Paragraph || block.align_group.is_some() {
        return None;
    }
    let plain = block.inlines.iter().all(|inline| {
        inline.as_run().is_some_and(|run| !run.code)
            && !inline.bold
            && !inline.italic
            && !inline.strike
            && inline.link_url.is_none()
    });
    plain.then(|| visible_text(parsed))
}
