//! The guide in this repository (`docs/guide`): it builds, its Rust examples
//! are compiled, and its anchors are the ones agg-gui makes.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::support::TempGuide;
use agg_gui::{MarkdownView, Size, Widget};
use agg_gui_guide_site::{check, generate, source};

fn guide_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/guide")
}

#[test]
fn the_guide_builds() {
    let temp = TempGuide::new();
    let pages = generate(&guide_dir(), &temp.site_dir()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(pages[0], "index.md");
    for page in &pages {
        let published = temp.output(page);
        let original = std::fs::read_to_string(guide_dir().join(page)).expect("read the page");
        assert_eq!(published, original, "{page} was changed on the way");
        let html = temp.output(&page.replace(".md", ".html"));
        assert!(html.contains("</html>"), "{page} has no HTML");
    }
}

/// A page whose examples no doctest compiles would go stale unnoticed.
#[test]
fn every_page_is_included_for_its_doctests() {
    let lib = include_str!("../../src/lib.rs");
    let lines: Vec<&str> = lib.lines().collect();
    let guide = source::read(&guide_dir()).unwrap_or_else(|e| panic!("{e}"));
    for page in guide.pages.keys() {
        let include = format!("#[doc = include_str!(\"../../docs/guide/{page}\")]");
        assert!(
            lines
                .windows(2)
                .any(|pair| pair == ["#[cfg(doctest)]", include.as_str()]),
            "guide-site/src/lib.rs does not include {page}, so its Rust examples are not \
             compiled; add:\n#[cfg(doctest)]\n{include}\nmod its_examples {{}}"
        );
    }
}

/// Notewell finds a link's heading with agg-gui's own anchors, so the guide
/// must keep to headings both make the same anchor from.
#[test]
fn anchors_match_the_ones_agg_gui_makes() {
    let source = source::read(&guide_dir()).unwrap_or_else(|e| panic!("{e}"));
    let guide = check::check(&source).unwrap_or_else(|e| panic!("{e}"));
    let font = Arc::new(agg_gui::fonts::standard_ui_font());
    for page in &guide.pages {
        let mut view = MarkdownView::new(page.markdown.as_str(), Arc::clone(&font));
        view.layout(Size::new(800.0, 600.0));
        let drawn: Vec<String> = view.headings().into_iter().map(|h| h.slug).collect();
        assert!(!drawn.is_empty());
        assert_eq!(page.anchors, drawn, "{}", page.name);
    }
}
