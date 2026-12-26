//! Tests for what a [`MarkdownView`] copies of its pictures (`html_form.rs`,
//! `rich_html.rs`):
//! a view that has nothing to load pictures with copies each one's
//! description, and nothing else its markup could load; a view that loads
//! pictures copies them with their addresses.

use std::sync::Arc;

use crate::geometry::Size;
use crate::text::Font;
use crate::widget::Widget;

use super::{
    clear_remote_image_loader_on_this_thread, set_remote_image_loader_on_this_thread, MarkdownView,
    RemoteImageDone, RemoteImageLoader,
};

const TEST_FONT: &[u8] = include_bytes!("../../../../demo/assets/CascadiaCode.ttf");

const DOCUMENT: &str = "One ![the *first* one](https://example.com/a.png) and \
    [![linked](b.png)](https://example.com/page), ![](file://host/share/c.png)\n\n\
    | a |\n|---|\n| x ![cell](d.png) y |\n\nLast <img src=\"e.png\"> one <b>bold</b> \
    <kbd style=\"background:url(f.png)\">K</kbd>\n\n<img src=\"g.png\">\n\n\
    <p align=\"center\" style=\"background:url(h.png)\">centered <img src=\"i.png\"></p>\n\n\
    <div align=\"right\" style=\"background:url(j.png)\">\n\nright\n\n</div>\n\nend";

const PICTURES: [&str; 10] = [
    "a.png", "b.png", "c.png", "d.png", "e.png", "f.png", "g.png", "h.png", "i.png", "j.png",
];

struct NoAnswer;

impl RemoteImageLoader for NoAnswer {
    fn load(&self, _url: &str, _done: RemoteImageDone) {}
}

/// A loader that refuses every picture, and says so.
struct Refusing;

impl RemoteImageLoader for Refusing {
    fn load(&self, _url: &str, done: RemoteImageDone) {
        done.fail();
    }

    fn loads_pictures(&self) -> bool {
        false
    }
}

fn laid_out(mut view: MarkdownView) -> MarkdownView {
    let size = Size::new(900.0, 4000.0);
    crate::widget::set_current_viewport(size);
    view.layout(size);
    view
}

fn view(markdown: &str) -> MarkdownView {
    let font = Arc::new(Font::from_slice(TEST_FONT).expect("test font"));
    MarkdownView::new(markdown, font)
}

/// What copying all of `view` writes, and copying all but its last character.
fn copies(view: &mut MarkdownView) -> [(String, String); 2] {
    let len = view.plain_text().trim_end().len();
    view.select_all_text();
    let all = view.copy_payloads(view.selection_range().expect("selection"));
    [all, view.copy_payloads(0..len - 1)]
}

/// Run `test` with no loader on this thread, whatever the process has.
fn without_loaders(test: impl FnOnce()) {
    set_remote_image_loader_on_this_thread(None);
    test();
    clear_remote_image_loader_on_this_thread();
}

#[test]
fn a_view_that_loads_no_pictures_copies_their_descriptions() {
    without_loaders(|| {
        for as_text in [false, true] {
            let mut v = laid_out(view(DOCUMENT).with_html_as_text(as_text));
            let [all, part] = copies(&mut v);
            for (plain, html) in [&all, &part] {
                assert!(plain.contains("the first one"), "{plain}");
                let mut tags = html.split('<').skip(1).filter_map(|t| t.split('>').next());
                assert!(
                    !tags.any(|t| t.starts_with("img") || t.contains(".png")),
                    "{html}"
                );
                // The picture without a description shows as "image".
                let html_words = html.split_whitespace().collect::<Vec<_>>().join(" ");
                for text in ["One the first one and", "linked", "image", "x cell y"] {
                    assert!(html_words.contains(text), "{text} in {html}");
                }
                assert!(html.contains("bold</"), "{html}");
                assert!(html.contains("centered"), "{html}");
                let in_text = ["e.png", "f.png", "g.png", "h.png", "i.png", "j.png"];
                for picture in PICTURES {
                    let shown = as_text && in_text.contains(&picture);
                    assert_eq!(html.contains(picture), shown, "{picture} in {html}");
                    assert_eq!(plain.contains(picture), shown, "{picture} in {plain}");
                }
            }
            // Links stay, and the alignment the view draws.
            let link = "<a href=\"https://example.com/page\"";
            assert!(all.1.contains(link), "{}", all.1);
            assert!(all.1.contains("<div align=\"right\">"), "{}", all.1);
        }
    });
}

#[test]
fn a_loader_that_loads_nothing_counts_as_none() {
    let copy = |loader: Option<Arc<dyn RemoteImageLoader>>| {
        let mut v = view(DOCUMENT);
        if let Some(loader) = loader {
            v = v.with_remote_image_loader(loader);
        }
        copies(&mut laid_out(v))
    };
    without_loaders(|| {
        let none = copy(None);
        assert!(!none[0].1.contains(".png"));
        assert_eq!(copy(Some(Arc::new(Refusing))), none);

        // A view's own loader comes before its thread's.
        set_remote_image_loader_on_this_thread(Some(Arc::new(NoAnswer)));
        let loading = copy(None);
        assert_ne!(loading, none);
        assert_eq!(copy(Some(Arc::new(Refusing))), none);

        set_remote_image_loader_on_this_thread(Some(Arc::new(Refusing)));
        assert_eq!(copy(None), none);
        assert_eq!(copy(Some(Arc::new(NoAnswer))), loading);
    });
}

#[test]
fn a_view_that_loads_pictures_copies_them_as_written() {
    let provider = |_: &str| Some((vec![255u8; 4], 1, 1));
    let views: [fn(MarkdownView) -> MarkdownView; 3] = [
        |v| v.with_remote_image_loader(Arc::new(NoAnswer)),
        // A provider that has none of these pictures.
        |v| v.with_image_provider(|_| None),
        |v| v.with_image_sequence_provider(|_| None),
    ];
    without_loaders(|| {
        let with = |f: &dyn Fn(MarkdownView) -> MarkdownView| {
            let mut v = laid_out(f(view(DOCUMENT)));
            let [(_, all), (_, part)] = copies(&mut v);
            assert_eq!(all, super::to_styled_html(DOCUMENT, &Default::default()));
            for picture in PICTURES {
                assert!(all.contains(picture), "{picture} in {all}");
            }
            for picture in &PICTURES[..4] {
                let url = format!("{picture}\" alt=\"");
                assert!(part.contains(&url), "{picture} in {part}");
            }
        };
        for set_up in views {
            with(&set_up);
        }
        with(&move |v| v.with_image_provider(provider));

        set_remote_image_loader_on_this_thread(Some(Arc::new(NoAnswer)));
        with(&|v| v);
    });
}

#[test]
fn a_copy_without_pictures_or_html_is_the_same_in_both_views() {
    let markdown = "# T\n\nA **b** `c` [d](e)\n\n- f\n\n> g\n\n| h |\n|---|\n| i |\n\n\
                    <b>j</b> ==k== H~2~O ~~l~~\n\n```\n<img>\n```";
    without_loaders(|| {
        let without = copies(&mut laid_out(view(markdown)));
        let with = copies(&mut laid_out(view(markdown).with_image_provider(|_| None)));
        assert_eq!(without, with);
    });
}
