//! Parses one page of the guide: its title, description, heading anchors and
//! links, and the problems that need no other page to see. [`crate::check`]
//! looks at the links; [`crate::html`] parses the same Markdown again to
//! render it, taking the anchors from here.

use pulldown_cmark::{
    BrokenLink, CodeBlockKind, Event, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd,
};

use crate::fence;

/// The Markdown extensions agg-gui's `MarkdownView` turns on
/// (`agg-gui/src/widgets/markdown/parse.rs`), so a page reads the same on the
/// web as in an agg-gui app.
pub const OPTIONS: Options = Options::ENABLE_STRIKETHROUGH
    .union(Options::ENABLE_TASKLISTS)
    .union(Options::ENABLE_TABLES);

/// A page and what the site needs to know about it.
#[derive(Debug, Clone)]
pub struct Page {
    /// The file name, `getting-started.md`.
    pub name: String,
    pub markdown: String,
    /// The text of the page's H1.
    pub title: String,
    /// The text of the opening paragraph, the one right after the H1.
    pub description: String,
    /// The anchor of each heading, in order.
    pub anchors: Vec<String>,
    pub links: Vec<Link>,
}

/// A link or picture as written in the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub destination: String,
    pub is_image: bool,
    pub line: usize,
}

impl Page {
    /// The name without `.md`.
    pub fn stem(&self) -> &str {
        self.name.strip_suffix(".md").unwrap_or(&self.name)
    }

    /// The file name of the page's HTML.
    pub fn html_name(&self) -> String {
        format!("{}.html", self.stem())
    }

    /// Parse `markdown`, or say what is wrong with it.
    pub fn parse(name: &str, markdown: &str) -> Result<Self, Vec<String>> {
        let line_at = |offset: usize| markdown[..offset].matches('\n').count() + 1;
        let at = |line: usize, problem: String| format!("{name}:{line}: {problem}");
        let mut problems = Vec::new();
        let mut titles = Vec::new();
        let mut description = String::new();
        let mut anchors: Vec<String> = Vec::new();
        let mut last_level = None;
        let mut links = Vec::new();
        // The text of the heading or paragraph being read, and how much of it
        // came before each link and picture that is still open.
        let mut text = String::new();
        let mut text_before = Vec::new();
        // How many blocks and spans are open around the current event, and
        // how many blocks of the page itself have started.
        let mut depth = 0usize;
        let mut blocks = 0usize;
        // The line of the first block, when it is not the H1.
        let mut before_title = None;

        // Called for each `[text][reference]` with no definition, which would
        // otherwise be published as those characters. `[reference]` alone is
        // let through: brackets are also just punctuation.
        let mut undefined = Vec::new();
        let mut on_undefined = |link: BrokenLink<'_>| {
            if link.link_type != LinkType::Shortcut {
                undefined.push((link.span.start, link.reference.to_string()));
            }
            None
        };
        let events =
            Parser::new_with_broken_link_callback(markdown, OPTIONS, Some(&mut on_undefined));

        for (event, range) in events.into_offset_iter() {
            let line = line_at(range.start);
            if depth == 0 && matches!(event, Event::Start(_) | Event::Rule) {
                blocks += 1;
                let is_title = matches!(
                    event,
                    Event::Start(Tag::Heading {
                        level: HeadingLevel::H1,
                        ..
                    })
                );
                if blocks == 1 && !is_title {
                    before_title = Some(line);
                }
                let is_paragraph = matches!(event, Event::Start(Tag::Paragraph));
                if blocks == 2 && before_title.is_none() && !is_paragraph {
                    problems.push(at(line, NO_DESCRIPTION.to_string()));
                }
            }
            match &event {
                Event::Start(Tag::Heading { .. }) => text.clear(),
                Event::Start(Tag::Paragraph) if depth == 0 => text.clear(),
                Event::Start(
                    tag @ (Tag::Link {
                        link_type,
                        dest_url,
                        ..
                    }
                    | Tag::Image {
                        link_type,
                        dest_url,
                        ..
                    }),
                ) => {
                    text_before.push((text.len(), dest_url.clone()));
                    if *link_type != LinkType::Email {
                        links.push(Link {
                            destination: dest_url.to_string(),
                            is_image: matches!(tag, Tag::Image { .. }),
                            line,
                        });
                    }
                }
                Event::End(tag @ (TagEnd::Link | TagEnd::Image)) => {
                    if let Some((before, destination)) = text_before.pop() {
                        if text[before..].trim().is_empty() {
                            problems.push(at(
                                line,
                                if matches!(tag, TagEnd::Image) {
                                    format!(
                                        "the picture `{destination}` has no text saying what it \
                                         shows"
                                    )
                                } else {
                                    format!("the link `{destination}` has no text")
                                },
                            ));
                        }
                    }
                }
                Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(tag))) => {
                    if let Err(problem) = fence::check(tag) {
                        problems.push(at(line, problem));
                    }
                }
                Event::Start(Tag::CodeBlock(CodeBlockKind::Indented)) => problems.push(at(
                    line,
                    "an indented code block cannot name its language; use a ``` fence".to_string(),
                )),
                Event::End(TagEnd::Heading(level)) => {
                    let heading = collapse_spaces(&text);
                    if let Some(last) = last_level.filter(|last| *level as usize > last + 1) {
                        problems.push(at(
                            line,
                            format!(
                                "this H{} follows an H{last}; heading levels go down one at a \
                                 time: {heading}",
                                *level as usize
                            ),
                        ));
                    }
                    last_level = Some(*level as usize);
                    let is_title = *level == HeadingLevel::H1;
                    match anchor(&heading) {
                        anchor if anchors.contains(&anchor) => {
                            // A second H1 has its own message below.
                            if !is_title {
                                problems.push(at(
                                    line,
                                    format!(
                                        "another heading of the page already has the anchor \
                                         `#{anchor}`: {heading}"
                                    ),
                                ));
                            }
                        }
                        anchor if anchor.is_empty() && !(is_title && heading.is_empty()) => {
                            problems.push(at(
                                line,
                                format!(
                                    "the heading has no letter or digit to make an anchor from: \
                                     {heading}"
                                ),
                            ));
                        }
                        anchor => anchors.push(anchor),
                    }
                    if is_title {
                        titles.push((heading, line));
                    }
                }
                Event::End(TagEnd::Paragraph) if depth == 1 && blocks == 2 => {
                    description = collapse_spaces(&text);
                }
                Event::Text(piece) | Event::Code(piece) => text.push_str(piece),
                Event::SoftBreak | Event::HardBreak => text.push(' '),
                Event::Html(html) | Event::InlineHtml(html) => problems.push(at(
                    line,
                    format!("raw HTML is not allowed in the guide: {}", html.trim()),
                )),
                _ => {}
            }
            match event {
                Event::Start(_) => depth += 1,
                Event::End(_) => depth -= 1,
                _ => {}
            }
        }

        for (offset, reference) in undefined {
            problems.push(at(
                line_at(offset),
                format!("the link reference `[{reference}]` has no definition"),
            ));
        }
        if let Some(line) = before_title.filter(|_| !titles.is_empty()) {
            problems.push(at(
                line,
                "a page starts with its H1 (`# Title`)".to_string(),
            ));
        }
        match titles.as_slice() {
            [] => problems.push(format!("{name}: the page has no H1 (`# Title`)")),
            [(title, line)] if title.is_empty() => {
                problems.push(at(*line, "the page's H1 is empty".to_string()));
            }
            [(_, line)] if blocks == 1 && before_title.is_none() => {
                problems.push(at(*line, NO_DESCRIPTION.to_string()))
            }
            [_] => {}
            [_, repeats @ ..] => {
                for (title, line) in repeats {
                    problems.push(at(
                        *line,
                        format!("a page has one H1, its title; this is another: {title}"),
                    ));
                }
            }
        }
        if !problems.is_empty() {
            return Err(problems);
        }
        Ok(Self {
            name: name.to_string(),
            markdown: markdown.to_string(),
            title: titles.swap_remove(0).0,
            description,
            anchors,
            links,
        })
    }
}

const NO_DESCRIPTION: &str = "a paragraph describing the page must follow its H1";

fn collapse_spaces(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The anchor of a heading: lower case, spaces as `-`, and everything but
/// letters, digits, `_` and `-` dropped. GitHub and `agg_gui::heading_slug`
/// make the same one, so a link's fragment works on the site, on GitHub and
/// in an agg-gui app. They number repeats differently, which is why
/// [`Page::parse`] refuses two headings with one anchor.
fn anchor(heading: &str) -> String {
    heading
        .to_lowercase()
        .chars()
        .filter(|&c| c.is_alphanumeric() || matches!(c, '_' | '-' | ' '))
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}
