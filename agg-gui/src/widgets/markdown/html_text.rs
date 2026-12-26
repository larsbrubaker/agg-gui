//! HTML in a `MarkdownView`'s source: what the view draws of it, and the rest
//! shown as text ([`MarkdownView::with_html_as_text`]).
//!
//! The view draws little HTML. Of the blocks it draws `<div align="…">` … its
//! `</div>` and a one-line `<p align="…">text</p>` (`alignment.rs`), and of
//! the tags inside text the bare `<b>`, `<i>`, `<s>` and their like, when
//! they pair up (`emphasis.rs`). Any other block shows nothing, the text in
//! it included, and any other tag is left out of its line.
//!
//! With the option on, all of that shows as the characters it was written as:
//! a block as a paragraph per line, a tag at its place in the line. That goes
//! for a comment and for a block the view draws only a part of, such as
//! `<div align="center" class="note">`, which still aligns what is in it. A
//! copy of the whole view then has the same text (`html_form.rs`).

use super::alignment::{push_aligned_row, read_html_block, AlignStack};
use super::alignment::{HtmlBlockKind, MarkdownAlign};
use super::{MarkdownView, ParagraphItem};

impl MarkdownView {
    /// Show HTML the view does not draw as the text it was written as. Off by
    /// default, where a block of it shows nothing, the text in it included,
    /// and a tag inside a line is left out. HTML the view does draw (aligned
    /// blocks, paired `<b>`, `<i>` and `<s>` tags) is drawn either way.
    pub fn with_html_as_text(mut self, on: bool) -> Self {
        self.set_html_as_text(on);
        self
    }

    /// Setter form of [`with_html_as_text`](Self::with_html_as_text).
    pub fn set_html_as_text(&mut self, on: bool) {
        if self.html_as_text != on {
            self.html_as_text = on;
            crate::animation::request_layout();
        }
    }
}

/// Apply one HTML block: a div opens or closes on `aligns`, and a one-line
/// aligned element pushes its row onto `out`. When the block is to be shown as
/// text instead (only with `as_text`), returns the alignment for its lines.
pub(super) fn write_html_block(
    html: &str,
    as_text: bool,
    aligns: &mut AlignStack,
    out: &mut Vec<ParagraphItem>,
    indent: f64,
    quote: bool,
) -> Option<MarkdownAlign> {
    let block = read_html_block(html);
    // The tags of a div sit outside it.
    let mut around = aligns.current();
    let mut shown = as_text && !block.drawn_whole;
    match block.kind {
        HtmlBlockKind::Open(align) => aligns.push(align, shown),
        // A closing tag shows when its opening tag does, or when it has none.
        HtmlBlockKind::Close => {
            shown = aligns.pop().unwrap_or(true) && as_text;
            around = aligns.current();
        }
        HtmlBlockKind::Row { tag, align, text } if !shown => {
            push_aligned_row((tag, align, text), out, indent, quote);
        }
        HtmlBlockKind::Row { .. } | HtmlBlockKind::Other => {}
    }
    shown.then_some(around)
}

/// One HTML block as the HTML of a copy that has only what the view shows:
/// drawn blocks with nothing but their alignment and text, any other as the
/// text of its lines, or with no `as_text` as nothing.
pub(super) fn shown_block_html(
    html: &str,
    as_text: bool,
    aligns: &mut AlignStack,
    escape: impl Fn(&str) -> String,
) -> String {
    let name = |align| match align {
        MarkdownAlign::Left => "left",
        MarkdownAlign::Center => "center",
        MarkdownAlign::Right => "right",
    };
    let block = read_html_block(html);
    let mut before = String::new();
    let mut after = String::new();
    let mut shown = as_text && !block.drawn_whole;
    match block.kind {
        HtmlBlockKind::Open(align) => {
            aligns.push(align, shown);
            after = format!("<div align=\"{}\">\n", name(aligns.current()));
        }
        HtmlBlockKind::Close => match aligns.pop() {
            Some(open_shown) => {
                before = "</div>\n".to_string();
                shown = open_shown;
            }
            None => shown = as_text,
        },
        HtmlBlockKind::Row { tag, align, text } if !shown => {
            let (align, text) = (name(align), escape(&text));
            return format!("<{tag} align=\"{align}\">{text}</{tag}>\n");
        }
        HtmlBlockKind::Row { .. } | HtmlBlockKind::Other => {}
    }
    let mut out = before;
    if shown {
        for line in html.lines().map(str::trim).filter(|line| !line.is_empty()) {
            out.push_str(&format!("<p>{}</p>\n", escape(line)));
        }
    }
    out + &after
}
