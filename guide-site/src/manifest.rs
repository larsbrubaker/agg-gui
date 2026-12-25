//! `manifest.json`: the list of pages Notewell reads to open the guide.
//!
//! The shape is a contract with Notewell, so change both together:
//!
//! ```json
//! {"title":"agg-gui guide","pages":[{"path":"index.md","title":"..."}]}
//! ```
//!
//! `index.md` comes first, then the others in the order it first links them.
//! It is written by hand because two strings per page do not earn a JSON
//! dependency.

use std::fmt::Write;

use crate::page::Page;
use crate::GUIDE_TITLE;

pub const FILE_NAME: &str = "manifest.json";

/// The manifest of `pages`, which are already in the site's order.
pub fn json(pages: &[Page]) -> String {
    let pages: Vec<String> = pages
        .iter()
        .map(|page| {
            format!(
                "{{\"path\":{},\"title\":{}}}",
                string(&page.name),
                string(&page.title)
            )
        })
        .collect();
    format!(
        "{{\"title\":{},\"pages\":[{}]}}\n",
        string(GUIDE_TITLE),
        pages.join(",")
    )
}

/// `text` as a JSON string.
fn string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => {
                // Writing to a String cannot fail.
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
