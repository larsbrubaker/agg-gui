//! The links of a `MarkdownView`: which one is under a point, and which one a
//! click is on. A link is clicked when the button goes down on it and comes up
//! on the same one, so a press remembers the link under it and the release
//! compares. Links in table cells are found by `cell_links.rs`.

use crate::geometry::Point;

use super::{emphasis, point_in_rect, LayoutItem, LineRun, MarkdownView};

/// One link of the document. Its text may be in several pieces, by its styles
/// and by the rows it wraps over, which all carry the same `Link`; two links
/// to one address are not equal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Link {
    /// Counts the document's links in reading order, so a link stays the same
    /// when text is added after it. The exception is the definition of a
    /// reference (`[a]: url`), which can make a link of text before it.
    number: usize,
    pub(super) url: String,
}

/// A link and what it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ShownLink {
    link: Link,
    /// Its text and pictures, without the spaces: a new width can move one to
    /// the end of a row, where it goes.
    shown: String,
}

/// Numbers the links of a document as `parse.rs` reads them.
#[derive(Default)]
pub(super) struct LinkNumbers(usize);

impl LinkNumbers {
    pub(super) fn next(&mut self, url: &str) -> Link {
        self.0 += 1;
        Link {
            number: self.0,
            url: url.to_string(),
        }
    }

    /// The link of an extension span to `url` (`extensions.rs`): the one
    /// around it, else its own.
    pub(super) fn link_of(&mut self, url: Option<String>, around: &Option<Link>) -> Option<Link> {
        around.clone().or_else(|| url.map(|url| self.next(&url)))
    }
}

impl MarkdownView {
    /// The url of the link under `pos` (this view's coordinates).
    pub(super) fn link_at(&self, pos: Point) -> Option<&str> {
        self.placed_link_at(pos).map(|link| link.url.as_str())
    }

    /// Report the link of a click that went down on `pressed` and came up at
    /// `pos`, if it is the same one. Whether there was one to report.
    pub(super) fn click_link(&mut self, pressed: Option<Link>, pos: Point) -> bool {
        let Some(link) = pressed.filter(|link| self.placed_link_at(pos) == Some(link)) else {
            return false;
        };
        self.reported_link = Some(self.shown(&link));
        if let Some(cb) = self.on_link_click.as_mut() {
            cb(&link.url);
        }
        true
    }

    /// `link` with what it shows now.
    pub(super) fn shown(&self, link: &Link) -> ShownLink {
        let mut shown = String::new();
        let mut add = |text: &str| shown.extend(text.chars().filter(|c| !c.is_whitespace()));
        for item in &self.items {
            match item {
                LayoutItem::Line { runs, .. } => {
                    for run in runs {
                        match run {
                            LineRun::Text { link: l, text, .. } if l.as_ref() == Some(link) => {
                                add(text)
                            }
                            LineRun::Image {
                                link: l, url, alt, ..
                            } if l.as_ref() == Some(link) => {
                                add(alt);
                                add(url);
                            }
                            _ => {}
                        }
                    }
                }
                LayoutItem::Table {
                    rows, cell_styles, ..
                } => {
                    for (ri, row) in rows.iter().enumerate() {
                        for (ci, text) in row.iter().enumerate() {
                            let spans = emphasis::cell_spans(cell_styles, ri, ci).iter();
                            for span in spans.filter(|span| span.link.as_ref() == Some(link)) {
                                add(text.get(span.start..span.end).unwrap_or_default());
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        ShownLink {
            link: link.clone(),
            shown,
        }
    }

    /// The link under `pos`, in a paragraph or in a table cell.
    pub(super) fn placed_link_at(&self, pos: Point) -> Option<&Link> {
        let pad = self.padding;
        for item in &self.items {
            let LayoutItem::Line {
                runs,
                indent,
                y,
                height,
                ..
            } = item
            else {
                continue;
            };
            let tx = pad + indent;
            for run in runs {
                let (link, x, y, width, height) = match run {
                    LineRun::Text { link, x, width, .. } => (link, x, *y, *width, *height),
                    LineRun::Image {
                        link,
                        x,
                        y_offset,
                        width,
                        height,
                        ..
                    } => (link, x, y + y_offset, *width, *height),
                };
                if link.is_some() && point_in_rect(pos, tx + x, y, width, height) {
                    return link.as_ref();
                }
            }
        }
        self.table_link_at(pos)
    }
}
