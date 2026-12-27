//! `<br>` as a line break, in a view that shows HTML it does not draw as text
//! ([`MarkdownView::with_html_as_text`](super::MarkdownView::with_html_as_text)).
//! Without that option the tag is left out, as any other the view does not
//! draw.
//!
//! In a paragraph, heading, list item or quote it is an
//! [`InlineItem::Break`], after which `flow_rows.rs` starts a row. In a table
//! cell it is a newline in the cell's text, which has no other (`parse.rs`
//! makes a space of one written as `&#10;`), and `cell_lines.rs` places the
//! lines. The text of an HTML block breaks at one too ([`split_at_breaks`]).
//!
//! Several breaks in a row leave empty rows between two texts. A run of more
//! than [`MOST_IN_A_ROW`] counts as that many ([`BreakRun`]), so no number of
//! them pushes the text after them out of sight. Only something that is drawn
//! ends a run: not spaces, nor characters that draw nothing, nor the end of a
//! block.

use std::ops::Range;

use super::cell_images::CellImage;
use super::emphasis::CellSpan;
use super::{InlineItem, ParagraphItem};

/// How many breaks in a row are drawn; the rest of the run does nothing.
const MOST_IN_A_ROW: usize = 3;

/// Whether `tag` is `<br>`, `<br/>` or `<br />`, in any letter case and with
/// no attributes.
pub(super) fn is_line_break(tag: &str) -> bool {
    let inner = tag.strip_prefix('<').and_then(|tag| tag.strip_suffix('>'));
    inner.is_some_and(|inner| {
        let name = inner.strip_suffix('/').unwrap_or(inner).trim_end();
        name.eq_ignore_ascii_case("br")
    })
}

/// Counts the line breaks since something was last drawn.
#[derive(Default)]
pub(super) struct BreakRun(usize);

impl BreakRun {
    /// Count a break; whether it is drawn.
    pub(super) fn draws_break(&mut self) -> bool {
        self.0 += 1;
        self.0 <= MOST_IN_A_ROW
    }

    /// `text` comes next.
    pub(super) fn text(&mut self, text: &str) {
        if text.chars().any(draws) {
            self.0 = 0;
        }
    }

    /// Something that is always drawn comes next: a picture, a list marker, a
    /// rule, a code block or a table.
    pub(super) fn drawn(&mut self) {
        self.0 = 0;
    }
}

/// Whether `c` leaves a mark: it is no space, and none of the characters that
/// Unicode says to show nothing for (`Default_Ignorable_Code_Point`).
fn draws(c: char) -> bool {
    let ignorable = matches!(c as u32,
        0xAD | 0x34F | 0x61C | 0x115F..=0x1160 | 0x17B4..=0x17B5 | 0x180B..=0x180F
        | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0x3164
        | 0xFE00..=0xFE0F | 0xFEFF | 0xFFA0 | 0xFFF0..=0xFFF8
        | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0000..=0xE0FFF);
    // A braille cell with no dots is no space to Unicode.
    !(c.is_whitespace() || c.is_control() || ignorable || c == '\u{2800}')
}

/// Leave out the breaks of `paragraphs` past the most in a row, and the
/// paragraphs that had nothing else.
pub(super) fn limit_breaks(paragraphs: &mut Vec<ParagraphItem>) {
    let has_break = |paragraph: &ParagraphItem| {
        matches!(paragraph, ParagraphItem::Flow { items, .. }
            if items.iter().any(|item| matches!(item, InlineItem::Break)))
    };
    if !paragraphs.iter().any(has_break) {
        return;
    }
    let mut run = BreakRun::default();
    paragraphs.retain_mut(|paragraph| match paragraph {
        ParagraphItem::Flow { items, .. } => {
            items.retain(|item| match item {
                InlineItem::Break => run.draws_break(),
                InlineItem::Text { text, .. } => {
                    run.text(text);
                    true
                }
                InlineItem::Image { .. } => {
                    run.drawn();
                    true
                }
            });
            !items.is_empty()
        }
        ParagraphItem::Spacer => true,
        _ => {
            run.drawn();
            true
        }
    });
    // A paragraph left out leaves the gap before it and the one after it.
    paragraphs.dedup_by(|a, b| matches!((a, b), (ParagraphItem::Spacer, ParagraphItem::Spacer)));
}

/// End the line in a table cell being read: its text, and the spans and
/// images recorded in it. The spaces before the break go.
pub(super) fn break_cell(cell: &mut String, spans: &mut [CellSpan], images: &mut [CellImage]) {
    let line = |c: char| c.is_whitespace() && c != '\n';
    let end = cell.trim_end_matches(line).len();
    cell.truncate(end);
    for span in spans.iter_mut().rev().take_while(|span| span.end > end) {
        span.end = end;
        span.start = span.start.min(end);
    }
    for image in images.iter_mut().rev().take_while(|image| image.at > end) {
        image.at = end;
    }
    cell.push('\n');
}

/// The part of a table cell's text to keep: without the spaces around it and
/// the breaks after its last text or image. Breaks before its first text stay.
/// Without `breaks` a newline is a space.
pub(super) fn trimmed_cell(cell: &str, images: &[CellImage], breaks: bool) -> Range<usize> {
    if !breaks {
        let start = cell.len() - cell.trim_start().len();
        return start..start + cell.trim().len();
    }
    let line = |c: char| c.is_whitespace() && c != '\n';
    let start = cell.len() - cell.trim_start_matches(line).len();
    // An image on a line of its own keeps the break before it.
    let before_image = images.last().map_or("", |image| &cell[..image.at]);
    let last_line = before_image.rfind('\n').map_or(0, |at| at + 1);
    let end = cell.trim_end().len().max(last_line).max(start);
    start..end
}

/// The pieces of an HTML block's text between its line breaks. What looks
/// like one inside a comment, a tag's attribute, or an element whose content
/// is code (`<pre>`, `<script>`, `<style>`, `<textarea>`) is part of a piece.
pub(super) fn split_at_breaks(html: &str) -> Vec<&str> {
    let lower = html.to_ascii_lowercase();
    let mut pieces = Vec::new();
    let (mut start, mut at) = (0, 0);
    while let Some(open) = lower[at..].find('<').map(|i| at + i) {
        let Some(len) = markup_len(&lower[open..]) else {
            break;
        };
        at = open + len;
        if is_line_break(&lower[open..at]) {
            pieces.push(&html[start..open]);
            start = at;
        }
    }
    pieces.push(&html[start..]);
    pieces
}

/// The length of the tag, comment or code element that lower-case `html`
/// starts with, 1 when its `<` starts none, `None` when it does not end.
fn markup_len(html: &str) -> Option<usize> {
    let up_to = |end: &str| html.find(end).map(|i| i + end.len());
    if html.starts_with("<!--") {
        return up_to("-->");
    } else if html.starts_with("<![cdata[") {
        return up_to("]]>");
    } else if html.starts_with("<?") {
        return up_to("?>");
    } else if !html[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!') {
        return Some(1);
    }
    let mut quote = None;
    let mut before = ' ';
    let end = html.char_indices().find_map(|(i, c)| {
        match quote {
            Some(open) if c == open => quote = None,
            Some(_) => {}
            None if matches!(c, '"' | '\'') && before == '=' => quote = Some(c),
            None if c == '>' => return Some(i + 1),
            None => {}
        }
        if !c.is_whitespace() {
            before = c;
        }
        None
    })?;
    let name_len = html[1..]
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(0);
    let name = &html[1..1 + name_len];
    if matches!(name, "pre" | "script" | "style" | "textarea") {
        let close = html[end..].find(&format!("</{name}"))?;
        return Some(end + close);
    }
    Some(end)
}
