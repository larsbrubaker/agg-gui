//! The rules that span pages: every link leads somewhere, every page is
//! reachable from `index.md`, and the order of the pages is the order it links
//! them in. The rules within one page are in [`crate::page`]; all of them are
//! listed in the crate docs.

use std::collections::{BTreeMap, BTreeSet};

use crate::links::{target, Target};
use crate::page::{Link, Page};
use crate::source::{Source, INDEX};
use crate::{html, manifest, GuideError};

/// A guide that passed every rule.
#[derive(Debug)]
pub struct Guide {
    /// `index.md`, then the others as it first links them.
    pub pages: Vec<Page>,
    /// The files the pages link to, for the site to carry.
    pub linked_files: BTreeSet<String>,
}

/// Apply every rule to `source`.
pub fn check(source: &Source) -> Result<Guide, GuideError> {
    let mut problems = Vec::new();
    let mut pages = BTreeMap::new();
    for (name, markdown) in &source.pages {
        match Page::parse(name, markdown) {
            Ok(page) => {
                pages.insert(name.as_str(), page);
            }
            Err(found) => problems.extend(found),
        }
    }
    // A page that did not parse has no anchors to check links against, and
    // reporting links into it would bury what is wrong with it.
    if !problems.is_empty() {
        return Err(GuideError { problems });
    }

    let mut linked_files = BTreeSet::new();
    for page in pages.values() {
        for link in &page.links {
            match check_link(page, link, &pages, &source.files) {
                Ok(Some(file)) => {
                    linked_files.insert(file.to_string());
                }
                Ok(None) => {}
                Err(problem) => problems.push(format!(
                    "{}:{}: the link `{}` {problem}",
                    page.name, link.line, link.destination
                )),
            }
        }
    }

    let mut order = vec![INDEX];
    if let Some(index) = pages.get(INDEX) {
        for link in index.links.iter().filter(|link| !link.is_image) {
            if let Target::Page {
                name: Some(name), ..
            } = target(&link.destination)
            {
                if !order.contains(&name) {
                    order.push(name);
                }
            }
        }
    }
    for name in pages.keys().filter(|name| !order.contains(name)) {
        problems.push(format!("{name}: {INDEX} does not link to this page"));
    }

    if !problems.is_empty() {
        return Err(GuideError { problems });
    }
    let pages = order
        .into_iter()
        .filter_map(|name| pages.get(name).cloned())
        .collect();
    Ok(Guide {
        pages,
        linked_files,
    })
}

/// Check one link of `page`: the file it needs copied, if any, or what is
/// wrong with it, worded to follow "the link `...`".
fn check_link<'a>(
    page: &Page,
    link: &'a Link,
    pages: &BTreeMap<&str, Page>,
    files: &BTreeSet<String>,
) -> Result<Option<&'a str>, String> {
    match target(&link.destination) {
        Target::External => Ok(None),
        Target::BadScheme(scheme) => Err(format!(
            "uses the scheme `{scheme}`; only https, http and mailto are allowed"
        )),
        Target::NoAddress => Err("has no address".to_string()),
        Target::Page { .. } if link.is_image => Err("shows a page as a picture".to_string()),
        Target::Page { name, fragment } => {
            let to = match name {
                None => page,
                Some(name) => pages
                    .get(name)
                    .ok_or_else(|| "points to a page that does not exist".to_string())?,
            };
            match fragment {
                Some(fragment) if !to.anchors.iter().any(|a| a == fragment) => Err(format!(
                    "points to a heading `#{fragment}` that {} does not have",
                    to.name
                )),
                _ => Ok(None),
            }
        }
        Target::File(path) if !files.contains(path) => {
            Err("is not a page or a file of the guide folder".to_string())
        }
        Target::File(path)
            if path.ends_with(".html")
                || path == manifest::FILE_NAME
                || path == html::STYLESHEET_NAME =>
        {
            Err("names a file whose place in the site belongs to a generated one".to_string())
        }
        Target::File(path) if !suits_a_url(path) => Err(
            "names a file whose name does not suit a URL; use letters, digits, `-`, `_` and `.`"
                .to_string(),
        ),
        Target::File(path) => Ok(Some(path)),
    }
}

/// Whether a file's path means itself in a URL: `a#b.txt` would ask for `a`,
/// and `a%20b.txt` for `a b.txt`.
fn suits_a_url(path: &str) -> bool {
    path.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
}
