//! Reads a guide folder: its pages (the Markdown directly in it) and the names
//! of the other files a page may link to. [`crate::check`] works on the result
//! alone, so names are compared exactly as spelled even on a file system that
//! ignores case, as the web server will compare them.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::GuideError;

/// The page every guide has, listing the others.
pub const INDEX: &str = "index.md";

/// A guide folder as read from disk.
#[derive(Debug, Default)]
pub struct Source {
    /// Page file name to its Markdown.
    pub pages: BTreeMap<String, String>,
    /// Every other file, `/`-separated and relative to the folder.
    pub files: BTreeSet<String>,
}

/// Read the guide in `dir`.
pub fn read(dir: &Path) -> Result<Source, GuideError> {
    let mut source = Source::default();
    let mut problems = Vec::new();
    let mut folders = vec![String::new()];
    while let Some(folder) = folders.pop() {
        let path = dir.join(&folder);
        let cannot_read =
            |e: std::io::Error| GuideError::new(format!("cannot read {}: {e}", path.display()));
        for entry in fs::read_dir(&path).map_err(cannot_read)? {
            let entry = entry.map_err(cannot_read)?;
            let name = format!("{folder}{}", entry.file_name().to_string_lossy());
            if entry.file_type().map_err(cannot_read)?.is_dir() {
                folders.push(format!("{name}/"));
            } else if !is_markdown(&name) {
                source.files.insert(name);
            } else if is_page_name(&name) {
                let markdown = fs::read_to_string(entry.path()).map_err(cannot_read)?;
                source.pages.insert(name, markdown);
            } else {
                problems.push(format!(
                    "{name}: a page is a file directly in the guide folder, named with \
                     lower-case letters, digits and hyphens and ending in .md"
                ));
            }
        }
    }
    if !source.pages.contains_key(INDEX) {
        problems.push(format!("{}: there is no {INDEX}", dir.display()));
    }
    problems.sort();
    if problems.is_empty() {
        Ok(source)
    } else {
        Err(GuideError { problems })
    }
}

fn is_markdown(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, extension)| {
        extension.eq_ignore_ascii_case("md") || extension.eq_ignore_ascii_case("markdown")
    })
}

/// Whether `name` can go into a URL and a `?open=` query as it is.
fn is_page_name(name: &str) -> bool {
    name.strip_suffix(".md").is_some_and(|stem| {
        !stem.is_empty()
            && stem
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    })
}
