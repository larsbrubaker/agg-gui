//! The "last line copy" marker: which clipboard text a whole-line copy wrote,
//! so a paste can tell that it is pasting a whole line (VS Code's
//! empty-selection clipboard, where a line copied with nothing selected pastes
//! as a line of its own above the caret's line instead of at the caret).
//!
//! The writers are [`set_line_text`] and [`set_line_rich_text`]: a
//! `TextArea` built `with_line_clipboard_when_empty` (`widgets/text_area/
//! line_clipboard.rs`) and the rich Markdown editor with
//! `line_clipboard_when_empty` on (`widgets/markdown_editing/
//! editor_line_clipboard.rs`) call them when Copy or Cut takes the caret's
//! line. Every other clipboard write ([`super::set_text`],
//! [`super::set_rich_text`], [`super::set_image_rgba`]) forgets the marker,
//! and [`super::simulate`] starts a simulated clipboard without one.
//!
//! The marker lives on the UI thread, like the browser's clipboard and the
//! simulated one. It is a hint, not the clipboard itself: another program can
//! replace the system clipboard without telling this one, and in the browser
//! every keyboard paste arrives as a `paste` event that writes its text back
//! into the page's clipboard. So [`is_line_copy`] also compares the text being
//! pasted with the recorded text, line endings aside (a system clipboard may
//! hand `"\n"` back as `"\r\n"`): only the same text still counts as the line
//! copy.

use std::cell::RefCell;

thread_local! {
    /// The text the latest whole-line copy put on the clipboard, `"\r\n"`
    /// already read as `"\n"`; `None` when the latest write was not one.
    static LINE_COPY: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Write `text`, a whole line with its line ending, to the clipboard and
/// remember it as a line copy.
pub fn set_line_text(text: &str) {
    super::set_text(text);
    remember(text);
}

/// Write a whole line as rich text ([`super::set_rich_text`]: `plain_text`
/// plus its HTML flavour) and remember `plain_text` as a line copy.
pub fn set_line_rich_text(plain_text: &str, html_text: &str) {
    super::set_rich_text(plain_text, html_text);
    remember(plain_text);
}

/// Whether `text`, read from the clipboard for a paste, is what the latest
/// whole-line copy wrote and nothing has been copied since.
pub fn is_line_copy(text: &str) -> bool {
    LINE_COPY.with(|slot| {
        slot.borrow()
            .as_deref()
            .is_some_and(|line| line == normalized(text))
    })
}

fn remember(text: &str) {
    LINE_COPY.with(|slot| *slot.borrow_mut() = Some(normalized(text)));
}

/// Forget the marker: the clipboard now holds something else.
pub(super) fn forget() {
    let _ = LINE_COPY.try_with(|slot| slot.borrow_mut().take());
}

/// Swap the marker for `marker`, handing back the one it replaces, so a
/// simulated clipboard starts without one and puts the outer one back.
pub(super) fn replace(marker: Option<String>) -> Option<String> {
    LINE_COPY
        .try_with(|slot| std::mem::replace(&mut *slot.borrow_mut(), marker))
        .unwrap_or(None)
}

fn normalized(text: &str) -> String {
    text.replace("\r\n", "\n")
}

#[cfg(test)]
mod tests {
    use super::super::{set_image_rgba, set_rich_text, set_text, simulate};
    use super::*;

    #[test]
    fn a_line_copy_is_recognised_until_anything_else_is_copied() {
        let _clipboard = simulate();
        set_line_text("two\n");
        assert!(is_line_copy("two\n"));
        assert!(is_line_copy("two\r\n"), "line endings aside");
        assert!(!is_line_copy("other\n"), "other text is not the line");
        set_text("two\n");
        assert!(!is_line_copy("two\n"), "a plain copy forgets the marker");

        set_line_rich_text("Head\n", "<h1>Head</h1>");
        assert!(is_line_copy("Head\n"));
        set_rich_text("Head\n", "<h1>Head</h1>");
        assert!(!is_line_copy("Head\n"), "a rich copy forgets it");

        set_line_text("x\n");
        assert!(set_image_rgba(&[0, 0, 0, 255], 1, 1));
        assert!(!is_line_copy("x\n"), "a picture copy forgets it");
    }

    #[test]
    fn a_simulated_clipboard_starts_without_a_marker_and_restores_the_outer_one() {
        let _outer = simulate();
        set_line_text("outer\n");
        {
            let _inner = simulate();
            assert!(!is_line_copy("outer\n"));
            set_line_text("inner\n");
            assert!(is_line_copy("inner\n"));
        }
        assert!(is_line_copy("outer\n"));
        assert!(!is_line_copy("inner\n"));
    }
}
