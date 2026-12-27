//! Tests for [`MarkdownView::with_html_as_text`] (`html_text.rs`): each kind
//! of HTML the view does not draw shows nothing by default and its own text
//! with the option, what the view draws looks the same either way, and a copy
//! has the text that shows.

use std::sync::Arc;

use crate::geometry::Size;
use crate::text::Font;
use crate::widget::Widget;

use super::{MarkdownAlign, MarkdownView};

const TEST_FONT: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");

fn view(markdown: &str, as_text: bool) -> MarkdownView {
    let size = Size::new(900.0, 4000.0);
    crate::widget::set_current_viewport(size);
    let font = Arc::new(Font::from_slice(TEST_FONT).expect("test font"));
    let mut view = MarkdownView::new(markdown, font)
        .with_end_spacing(false)
        // A view that loads pictures copies the document's HTML as written.
        .with_image_provider(|_| None)
        .with_html_as_text(as_text);
    view.layout(size);
    view
}

/// The view's text without and with the option.
fn texts(markdown: &str) -> (String, String) {
    let text = |on| view(markdown, on).plain_text().to_string();
    (text(false), text(true))
}

#[test]
fn a_block_that_shows_nothing_shows_as_the_text_it_was_written_as() {
    for block in [
        "<div>\nin a block\n</div>",
        "<details><summary>More</summary>\n<b>x</b> &amp; y\n</details>",
        "<p>one line</p>",
        "<p align=\"center\"><img src=\"a.png\"></p>",
        "<p align=\"center\" class=\"x\">partly drawn</p>",
        "<p align=\"center\">with <i>markup</i></p>",
        "<table><tr><td>a</td></tr></table>",
        "<!-- a comment -->",
        "<script>\nlet a = 1 < 2;\n</script>",
        "<style>p { color: red }</style>",
        "<?php echo 1 ?>",
        "<!DOCTYPE html>",
        "<custom-tag a=\"b\">",
        "<img src=\"a.png\">",
        "</p>",
    ] {
        let (_, shown) = texts(&format!("Before.\n\n{block}\n\nAfter."));
        assert_eq!(shown, format!("Before.\n{block}\nAfter."), "{block}");
    }
}

#[test]
fn by_default_a_block_shows_nothing() {
    for block in [
        "<div>\nin a block\n</div>",
        "<p>one line</p>",
        "<!-- a comment -->",
        "<script>\nlet a = 1 < 2;\n</script>",
    ] {
        let (plain, _) = texts(&format!("Before.\n\n{block}\n\nAfter."));
        assert_eq!(plain, "Before.\nAfter.", "{block}");
    }
}

#[test]
fn a_tag_inside_a_line_shows_at_its_place() {
    for (markdown, without, with) in [
        ("a<wbr>b", "ab", "a<wbr>b"),
        (
            "press <kbd>Enter</kbd> now",
            "press Enter now",
            "press <kbd>Enter</kbd> now",
        ),
        ("x <!-- note --> y", "x y", "x <!-- note --> y"),
        (
            "see <img src=\"a.png\"> here",
            "see here",
            "see <img src=\"a.png\"> here",
        ),
        // Style tags the view does not pair up.
        ("a <b>open", "a open", "a <b>open"),
        ("a <b class=\"x\">c</b>", "a c", "a <b class=\"x\">c</b>"),
        ("# H <sub>2</sub>", "H 2", "H <sub>2</sub>"),
        ("- <u>item</u>", "\u{2022} item", "\u{2022} <u>item</u>"),
        ("[go <u>on</u>](x)", "go on", "go <u>on</u>"),
        (
            "| a |\n|---|\n| x<wbr>y <b>z</b> |",
            "a\nxy z",
            "a\nx<wbr>y z",
        ),
    ] {
        let (plain, shown) = texts(markdown);
        assert_eq!((plain.as_str(), shown.as_str()), (without, with));
    }
}

#[test]
fn html_the_view_draws_is_the_same_either_way() {
    for markdown in [
        "<b>bold</b>, <em>slanted</em> and <s>struck</s>",
        "<div align=\"center\">\n\ncentered\n\n</div>\n\nafter",
        "<div align='right'>\n\n<div align=\"center\">\n\na\n\n</div>\n\nb\n\n</div>\n\nafter",
        "<h2 align=\"right\">Title &amp; more</h2>\n\nafter",
        "no html, 1 < 2 and a <https://example.com> link",
        "```\n<div>\n```\n\n`<br>`",
    ] {
        let (without, with) = (view(markdown, false), view(markdown, true));
        assert_eq!(without.plain_text(), with.plain_text());
        assert_eq!(without.text_blocks(), with.text_blocks());
        assert_eq!(without.laid_out_words(), with.laid_out_words());
    }
}

#[test]
fn a_shown_div_still_aligns_what_is_in_it() {
    let v = view(
        "<div align=\"center\" id=\"n\">\n\ninside\n\n</div>\n\n<div>\n\nplain\n\n</div>\n\n</div>\n\nlast",
        true,
    );
    let blocks: Vec<(String, MarkdownAlign)> = v
        .text_blocks()
        .into_iter()
        .map(|b| (b.words[0].text.clone(), b.align))
        .collect();
    let expected = [
        ("<div", MarkdownAlign::Left),
        ("inside", MarkdownAlign::Center),
        ("</div>", MarkdownAlign::Left),
        ("<div>", MarkdownAlign::Left),
        ("plain", MarkdownAlign::Left),
        ("</div>", MarkdownAlign::Left),
        // One that closes nothing.
        ("</div>", MarkdownAlign::Left),
        ("last", MarkdownAlign::Left),
    ]
    .map(|(word, align)| (word.to_string(), align));
    assert_eq!(blocks, expected);
}

#[test]
fn a_block_in_a_list_or_a_quote_keeps_its_place() {
    let (_, shown) = texts("- <div>\n  a\n  </div>\n- two\n  <p>b</p>\n\n> <pre>c</pre>");
    assert_eq!(
        shown,
        "\u{2022} <div>\na\n</div>\n\u{2022} two\n<p>b</p>\n<pre>c</pre>"
    );
}

#[test]
fn a_copy_of_everything_has_the_text_that_shows() {
    let markdown = "One<wbr>two <b>bold</b>\n\n<div class=\"n\">\nin <i>it</i>\n</div>\n\n\
                    <div align=\"center\">\n\nmid\n\n</div>\n\n<p align=\"right\">a &lt; b</p>";
    let mut v = view(markdown, true);
    v.select_all_text();
    let (plain, html) = v.copy_payloads(v.selection_range().expect("selection"));
    assert_eq!(
        plain,
        "One<wbr>two bold\n<div class=\"n\">\nin <i>it</i>\n</div>\nmid\na < b"
    );
    for part in [
        "One&lt;wbr&gt;two <b>bold</b>",
        ">&lt;div class=\"n\"&gt;</p>",
        ">in &lt;i&gt;it&lt;/i&gt;</p>",
        ">&lt;/div&gt;</p>",
        "<div align=\"center\">",
        "<p align=\"right\"",
        ">a &lt; b</p>",
    ] {
        assert!(html.contains(part), "{part} in {html}");
    }
    assert!(
        !html.contains("<wbr") && !html.contains("<div class"),
        "{html}"
    );

    // Without the option the copy is the document's HTML, as written.
    let mut v = view(markdown, false);
    v.select_all_text();
    let (_, html) = v.copy_payloads(v.selection_range().expect("selection"));
    assert_eq!(html, super::to_styled_html(markdown, &Default::default()));
    assert!(html.contains("<div class=\"n\">"), "{html}");
}

#[test]
fn the_option_can_be_changed_on_a_live_view() {
    let mut v = view("a<wbr>b", false);
    crate::animation::take_layout_request();
    v.set_html_as_text(true);
    assert!(crate::animation::take_layout_request());
    v.layout(Size::new(900.0, 4000.0));
    assert_eq!(v.plain_text(), "a<wbr>b");
}
