//! Builds the agg-gui guide's web pages from the Markdown in `docs/guide`.
//!
//! ```text
//! cargo run -p agg-gui-guide-site -- docs/guide <out-dir>
//! ```
//!
//! For each page `<name>.md` it writes `<name>.html`, an unchanged copy of the
//! Markdown, and once for the site `manifest.json`, `guide.css` and the files
//! the pages link to. `deploy-demo.yml` runs it on each push to `main`; the
//! site is <https://larsbrubaker.github.io/agg-gui/guide/>.
//!
//! The pages need no JavaScript. The Markdown copies and the manifest are for
//! Notewell, an agg-gui app that opens the same pages in its editor; the
//! manifest's shape is a contract with it ([`manifest`](mod@manifest)).
//!
//! # What a guide must be
//!
//! [`generate`] checks the whole folder before it writes anything, and reports
//! every problem at once, each naming its file and link:
//!
//! - every page is linked from `index.md`, whose links set the page order;
//! - every page starts with its one H1 (its title), followed at once by a
//!   paragraph (its description in search results);
//! - headings go down one level at a time, and each has an anchor no other
//!   heading of the page has;
//! - a relative link names a page or a file in the folder, and a `#fragment`
//!   a heading of the page it points into;
//! - other links are `https`, `http` or `mailto`, with an address;
//! - a link has text, a picture has text saying what it shows, and a
//!   `[text][reference]` has its definition;
//! - a code block is fenced and names a known language, and a Rust one carries
//!   no attribute that would stop it being compiled ([`fence`]);
//! - there is no raw HTML, which would reach the page unescaped and which
//!   Notewell need not draw the same way;
//! - page names are lower-case letters, digits and hyphens, and the names of
//!   linked files plain letters, digits, `-`, `_` and `.`, so they need no
//!   escaping in a URL.
//!
//! # Examples in the pages
//!
//! Each page is also this crate's documentation when doctests are collected
//! (the modules below), so `cargo test -p agg-gui-guide-site --doc` compiles
//! its Rust blocks against this checkout. `tests/site/real_guide.rs` fails when a
//! page is missing here.
//!
//! # Modules
//!
//! [`source`] reads the folder, [`page`] parses one page, [`fence`] reads
//! the tag of a code block, [`links`] says where a link points, [`check`] applies the rules across pages, and [`html`] and
//! [`manifest`](mod@manifest) write the output.

use std::fmt;
use std::fs;
use std::path::Path;

pub mod check;
pub mod fence;
pub mod html;
pub mod links;
pub mod manifest;
pub mod page;
pub mod source;

#[cfg(doctest)]
#[doc = include_str!("../../docs/guide/index.md")]
mod index_examples {}

#[cfg(doctest)]
#[doc = include_str!("../../docs/guide/getting-started.md")]
mod getting_started_examples {}

#[cfg(doctest)]
#[doc = include_str!("../../docs/guide/layout-and-widgets.md")]
mod layout_and_widgets_examples {}

#[cfg(doctest)]
#[doc = include_str!("../../docs/guide/accessibility.md")]
mod accessibility_examples {}

/// The guide's name, in the manifest and on every page.
pub const GUIDE_TITLE: &str = "agg-gui guide";

/// Why the guide could not be built: one message per problem found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuideError {
    pub problems: Vec<String>,
}

impl GuideError {
    /// An error with a single problem.
    pub fn new(problem: impl Into<String>) -> Self {
        Self {
            problems: vec![problem.into()],
        }
    }
}

impl fmt::Display for GuideError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.problems.join("\n"))
    }
}

impl std::error::Error for GuideError {}

/// Check the guide in `guide_dir` and write its site to `out_dir`, creating
/// it when needed. Returns the names of the pages, in the site's order.
///
/// Nothing is written when the guide has a problem. Files already in
/// `out_dir` are overwritten but never deleted, so a page that was removed
/// from the guide stays there until the folder is cleared.
pub fn generate(guide_dir: &Path, out_dir: &Path) -> Result<Vec<String>, GuideError> {
    let source = source::read(guide_dir)?;
    let guide = check::check(&source)?;

    let write = |name: &str, bytes: &[u8]| -> Result<(), GuideError> {
        let path = out_dir.join(name);
        path.parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&path, bytes))
            .map_err(|e| GuideError::new(format!("cannot write {}: {e}", path.display())))
    };
    for page in &guide.pages {
        write(
            &page.html_name(),
            html::render(page, &guide.pages).as_bytes(),
        )?;
        write(&page.name, page.markdown.as_bytes())?;
    }
    write(manifest::FILE_NAME, manifest::json(&guide.pages).as_bytes())?;
    write(html::STYLESHEET_NAME, html::STYLESHEET.as_bytes())?;
    for file in &guide.linked_files {
        let path = guide_dir.join(file);
        let bytes = fs::read(&path)
            .map_err(|e| GuideError::new(format!("cannot read {}: {e}", path.display())))?;
        write(file, &bytes)?;
    }
    Ok(guide.pages.into_iter().map(|page| page.name).collect())
}
