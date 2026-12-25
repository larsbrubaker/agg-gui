//! Writes a page's HTML: the frame every page shares (head, header, page list,
//! footer) around its rendered Markdown. The look is in `guide.css`.
//!
//! The pages are read with a keyboard, a screen reader, a phone and a search
//! engine, so the frame is landmarks and real links with no script, and what
//! can be wider than the screen (code and tables) scrolls in its own box, which
//! the keyboard can reach and which has a name.

use pulldown_cmark::{html::push_html, Alignment, CodeBlockKind, Event, Parser, Tag, TagEnd};

use crate::fence;
use crate::links::html_destination;
use crate::page::{Page, OPTIONS};
use crate::source::INDEX;
use crate::GUIDE_TITLE;

pub const STYLESHEET_NAME: &str = "guide.css";
pub const STYLESHEET: &str = include_str!("guide.css");

const SITE_URL: &str = "https://larsbrubaker.github.io/agg-gui/guide/";
const DEMO_URL: &str = "https://larsbrubaker.github.io/agg-gui/";
const SOURCE_URL: &str = "https://github.com/larsbrubaker/agg-gui/blob/main/docs/guide/";
/// Notewell, on the same host as the site, told to read this guide.
const NOTEWELL_URL: &str = "/Notewell/?docs=/agg-gui/guide/&open=";

/// The id the skip link jumps to. The `.` keeps it apart from every heading's
/// anchor, which cannot hold one.
const MAIN_ID: &str = "main.content";

/// The HTML of `page`, listing `pages` in its navigation.
pub fn render(page: &Page, pages: &[Page]) -> String {
    let title = if page.title == GUIDE_TITLE {
        page.title.clone()
    } else {
        format!("{} - {GUIDE_TITLE}", page.title)
    };
    // The folder's own address shows index.html, so that is its one address.
    let canonical = if page.name == INDEX {
        SITE_URL.to_string()
    } else {
        format!("{SITE_URL}{}", page.html_name())
    };
    let nav: String = pages
        .iter()
        .map(|other| {
            let current = if other.name == page.name {
                " aria-current=\"page\""
            } else {
                ""
            };
            format!(
                "        <li><a href=\"{}\"{current}>{}</a></li>\n",
                escape(&other.html_name()),
                escape(&other.title)
            )
        })
        .collect();
    format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <meta name="color-scheme" content="light dark">
  <title>{title}</title>
  <meta name="description" content="{description}">
  <link rel="canonical" href="{canonical}">
  <link rel="stylesheet" href="{STYLESHEET_NAME}">
</head>
<body>
  <a class="skip-link" href="#{MAIN_ID}">Skip to content</a>
  <header>
    <div class="bar">
      <a class="site-title" href="index.html">{GUIDE_TITLE}</a>
      <a class="button" href="{notewell}">Open in Notewell</a>
    </div>
    <nav aria-label="Guide pages">
      <ul>
{nav}      </ul>
    </nav>
  </header>
  <main id="{MAIN_ID}" tabindex="-1">
{body}  </main>
  <footer>
    <ul>
      <li><a href="{source}">This page's Markdown on GitHub</a></li>
      <li><a href="{DEMO_URL}">agg-gui live demo</a></li>
    </ul>
  </footer>
</body>
</html>
"##,
        title = escape(&title),
        description = escape(&page.description),
        canonical = escape(&canonical),
        notewell = escape(&format!("{NOTEWELL_URL}{}", page.name)),
        source = escape(&format!("{SOURCE_URL}{}", page.name)),
        body = body(page),
    )
}

/// The page's Markdown as HTML.
fn body(page: &Page) -> String {
    let mut anchors = page.anchors.iter();
    let mut table = TableState::default();
    let events = Parser::new_ext(&page.markdown, OPTIONS).map(|event| match event {
        Event::Start(Tag::Heading { level, .. }) => Event::Start(Tag::Heading {
            level,
            id: anchors.next().cloned().map(Into::into),
            classes: Vec::new(),
            attrs: Vec::new(),
        }),
        Event::Start(Tag::Link {
            link_type,
            dest_url,
            title,
            id,
        }) => Event::Start(Tag::Link {
            link_type,
            dest_url: html_destination(&dest_url).into(),
            title,
            id,
        }),
        Event::Start(Tag::CodeBlock(kind)) => markup(code_block_start(&kind)),
        Event::End(TagEnd::CodeBlock) => markup("</code></pre>\n"),
        Event::TaskListMarker(done) => markup(if done {
            "<input type=\"checkbox\" disabled checked aria-label=\"Done\"> "
        } else {
            "<input type=\"checkbox\" disabled aria-label=\"Not done\"> "
        }),
        event => table.rewrite(event),
    });
    let mut out = String::new();
    push_html(&mut out, events);
    out
}

/// An event that puts `html` into the page as it is.
fn markup<'a>(html: impl Into<pulldown_cmark::CowStr<'a>>) -> Event<'a> {
    Event::Html(html.into())
}

fn code_block_start(kind: &CodeBlockKind<'_>) -> String {
    let language = match kind {
        CodeBlockKind::Fenced(tag) => fence::language(tag),
        // Refused by `Page::parse`, so never seen here.
        CodeBlockKind::Indented => "text",
    };
    let language = escape(language);
    format!(
        "<pre tabindex=\"0\" role=\"group\" aria-label=\"{language} code\">\
         <code class=\"language-{language}\">"
    )
}

/// Rewrites a table's events so it sits in a box that scrolls and its header
/// cells say they head a column.
#[derive(Default)]
struct TableState {
    alignments: Vec<Alignment>,
    column: usize,
    in_head: bool,
}

impl TableState {
    fn rewrite<'a>(&mut self, event: Event<'a>) -> Event<'a> {
        match event {
            Event::Start(Tag::Table(alignments)) => {
                self.alignments = alignments;
                markup(
                    "<div class=\"table\" tabindex=\"0\" role=\"group\" aria-label=\"Table\">\
                     <table>\n",
                )
            }
            Event::End(TagEnd::Table) => markup("</tbody></table></div>\n"),
            Event::Start(Tag::TableHead) => {
                self.in_head = true;
                self.column = 0;
                markup("<thead><tr>")
            }
            Event::End(TagEnd::TableHead) => {
                self.in_head = false;
                markup("</tr></thead>\n<tbody>\n")
            }
            Event::Start(Tag::TableRow) => {
                self.column = 0;
                markup("<tr>")
            }
            Event::Start(Tag::TableCell) => {
                let cell = if self.in_head {
                    "th scope=\"col\""
                } else {
                    "td"
                };
                let class = match self.alignments.get(self.column) {
                    Some(Alignment::Center) => " class=\"center\"",
                    Some(Alignment::Right) => " class=\"right\"",
                    _ => "",
                };
                self.column += 1;
                markup(format!("<{cell}{class}>"))
            }
            Event::End(TagEnd::TableCell) => markup(if self.in_head { "</th>" } else { "</td>" }),
            event => event,
        }
    }
}

/// `text` for an HTML text or a double-quoted attribute.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}
