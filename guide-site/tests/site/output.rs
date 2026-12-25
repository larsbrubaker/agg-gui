//! What the site's files hold: the manifest Notewell reads, the Markdown
//! copies, and the parts of a page that make it readable without JavaScript,
//! by keyboard and by screen reader.

use crate::support::TempGuide;
use agg_gui_guide_site::links::html_destination;

/// A built one-page guide with `body` below its title and opening paragraph.
fn page_with(body: &str) -> String {
    let guide = TempGuide::new().with("index.md", &format!("# Home\n\nIntro.\n\n{body}\n"));
    guide.build().expect("build the guide");
    guide.output("index.html")
}

fn assert_has(html: &str, expected: &str) {
    assert!(html.contains(expected), "missing {expected}\nin {html}");
}

#[test]
fn the_manifest_lists_pages_in_the_order_index_links_them() {
    let guide = TempGuide::new()
        .with(
            "index.md",
            "# My \"guide\" \\ `code`\n\n[Z](zebra.md#zebra), [A](apple.md), [Z](zebra.md)\n",
        )
        .with("apple.md", "# Apple\n\nText.\n")
        .with("zebra.md", "# Zebra\n\nText.\n");
    assert_eq!(guide.build().unwrap(), ["index.md", "zebra.md", "apple.md"]);
    assert_eq!(
        guide.output("manifest.json").trim_end(),
        concat!(
            r#"{"title":"agg-gui guide","pages":["#,
            r#"{"path":"index.md","title":"My \"guide\" \\ code"},"#,
            r#"{"path":"zebra.md","title":"Zebra"},"#,
            r#"{"path":"apple.md","title":"Apple"}]}"#
        )
    );
}

#[test]
fn the_markdown_is_published_unchanged_with_the_files_it_links() {
    let index = "# Home\n\nSee [data](files/data.txt).\n";
    let guide = TempGuide::new()
        .with("index.md", index)
        .with("files/data.txt", "data")
        .with("unused.txt", "unused");
    guide.build().unwrap();
    assert_eq!(guide.output("index.md"), index);
    assert_eq!(guide.output("files/data.txt"), "data");
    assert!(!guide.site_dir().join("unused.txt").exists());
}

#[test]
fn a_page_has_its_head_and_landmarks() {
    let guide = TempGuide::new()
        .with("index.md", "# Home\n\nIntro. [Next](next-page.md)\n")
        .with(
            "next-page.md",
            "# Next *page*\n\nThe first\n`paragraph`.\n\nThe second.\n",
        );
    guide.build().unwrap();
    let html = guide.output("next-page.html");
    for expected in [
        "<!DOCTYPE html>\n<html lang=\"en\">",
        "<meta charset=\"utf-8\">",
        "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">",
        "<title>Next page - agg-gui guide</title>",
        "<meta name=\"description\" content=\"The first paragraph.\">",
        "<link rel=\"canonical\" href=\"https://larsbrubaker.github.io/agg-gui/guide/next-page.html\">",
        "<link rel=\"stylesheet\" href=\"guide.css\">",
        "<a class=\"skip-link\" href=\"#main.content\">",
        "<main id=\"main.content\" tabindex=\"-1\">",
        "<header>",
        "<footer>",
        "<nav aria-label=\"Guide pages\">",
        "<li><a href=\"index.html\">Home</a></li>",
        "<li><a href=\"next-page.html\" aria-current=\"page\">Next page</a></li>",
        "<a class=\"button\" href=\"/Notewell/?docs=/agg-gui/guide/&amp;open=next-page.md\">Open in Notewell</a>",
        "href=\"https://github.com/larsbrubaker/agg-gui/blob/main/docs/guide/next-page.md\"",
        "href=\"https://larsbrubaker.github.io/agg-gui/\"",
    ] {
        assert_has(&html, expected);
    }
    assert!(!html.contains("<script"), "the site ships no JavaScript");
    // The folder's address shows index.html, so that is its address.
    assert_has(
        &guide.output("index.html"),
        "<link rel=\"canonical\" href=\"https://larsbrubaker.github.io/agg-gui/guide/\">",
    );
}

#[test]
fn text_is_escaped_everywhere() {
    let guide = TempGuide::new().with(
        "index.md",
        "# A & \"B\" `<T>`\n\nUse `Vec<u8>` & \"quotes\" \\<b>.\n\n```html\n<script>\n```\n",
    );
    guide.build().unwrap();
    let html = guide.output("index.html");
    assert_has(
        &html,
        "<title>A &amp; &quot;B&quot; &lt;T&gt; - agg-gui guide</title>",
    );
    assert_has(
        &html,
        "content=\"Use Vec&lt;u8&gt; &amp; &quot;quotes&quot; &lt;b&gt;.\"",
    );
    assert_has(&html, "<code>Vec&lt;u8&gt;</code>");
    assert_has(&html, "<code class=\"language-html\">&lt;script&gt;");
}

#[test]
fn links_between_pages_go_to_the_html_and_keep_their_fragment() {
    assert_eq!(html_destination("a.md"), "a.html");
    assert_eq!(html_destination("a.md#part"), "a.html#part");
    assert_eq!(html_destination("#part"), "#part");
    assert_eq!(html_destination("picture.png"), "picture.png");
    for external in ["https://example.com/a.md", "mailto:a@b.md"] {
        assert_eq!(html_destination(external), external);
    }
    assert_has(
        &page_with("[x](index.md#home) <a@b.example>"),
        "<a href=\"index.html#home\">x</a> <a href=\"mailto:a@b.example\">",
    );
}

#[test]
fn headings_get_github_anchors() {
    let html = page_with("## Set Up: Step `2`!\n\n### *A*_b-c\n\n## Größe");
    for expected in [
        "<h1 id=\"home\">",
        "<h2 id=\"set-up-step-2\">",
        "<h3 id=\"a_b-c\">",
        "<h2 id=\"größe\">",
    ] {
        assert_has(&html, expected);
    }
}

#[test]
fn code_blocks_are_named_and_reachable_by_keyboard() {
    let html = page_with("```rust,no_run\nfn main() {}\n```");
    assert_has(
        &html,
        "<pre tabindex=\"0\" role=\"group\" aria-label=\"rust code\">\
         <code class=\"language-rust\">fn main() {}\n</code></pre>",
    );
    assert_has(
        agg_gui_guide_site::html::STYLESHEET,
        "pre,\n.table {\n  max-width: 100%;\n  margin: 1rem 0;\n  overflow-x: auto;",
    );
}

#[test]
fn tables_have_header_cells() {
    let html = page_with("| A | B |\n|---|--:|\n| 1 | 2 |");
    assert_has(
        &html,
        "<thead><tr><th scope=\"col\">A</th><th scope=\"col\" class=\"right\">B</th></tr></thead>",
    );
    assert_has(
        &html,
        "<tr><td>1</td><td class=\"right\">2</td></tr>\n</tbody></table></div>",
    );
}

#[test]
fn the_other_extensions_of_agg_guis_markdown_are_on() {
    let html = page_with("~~old~~\n\n- [x] done\n- [ ] not yet");
    assert_has(&html, "<del>old</del>");
    assert_has(&html, "disabled checked aria-label=\"Done\"> done");
    assert_has(&html, "disabled aria-label=\"Not done\"> not yet");
}
