//! What a host needs to load a picture only once the user has clicked it
//! (`widgets/markdown_editing/editor_images.rs`, `widgets/markdown/image_loader.rs`): every picture
//! of the rich editor, those in its Raw blocks' rendered hosts included, is asked of the editor's
//! own loader; the picture under a point is named; and one the loader refused is asked for again,
//! alone, without touching the document or its undo history.
//!
//! The gate here refuses every url it has not been told to allow and writes down both, as a host's
//! would.  Nothing touches the network or the disk.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use agg_gui::geometry::Point;
use agg_gui::widget::{paint_subtree, set_current_viewport};
use agg_gui::widgets::markdown_editing::{RichBlockKind, RichMarkdownEditWidget};
use agg_gui::{
    Color, Framebuffer, GfxCtx, IconImage, MarkdownView, Rect, RemoteImageDone, RemoteImageLoader,
    Size, Widget,
};

use super::rich_markdown_edit_widget_tests::{fonts, Container};

const WIDTH: f64 = 400.0;
const HEIGHT: f64 = 300.0;
const PICTURE: u32 = 60;

#[derive(Default)]
struct Gate {
    allowed: Mutex<HashSet<String>>,
    refused: Mutex<Vec<String>>,
    loaded: Mutex<Vec<String>>,
}

impl RemoteImageLoader for Gate {
    fn load(&self, url: &str, done: RemoteImageDone) {
        if self.allowed.lock().unwrap().contains(url) {
            self.loaded.lock().unwrap().push(url.to_string());
            let red = [255u8, 0, 0, 255].repeat((PICTURE * PICTURE) as usize);
            done.deliver_rgba(red, PICTURE, PICTURE);
        } else {
            self.refused.lock().unwrap().push(url.to_string());
            done.fail();
        }
    }
}

impl Gate {
    fn allow(&self, url: &str) {
        self.allowed.lock().unwrap().insert(url.to_string());
    }
    fn refused(&self) -> Vec<String> {
        let mut refused = self.refused.lock().unwrap().clone();
        refused.sort();
        refused
    }
    fn loaded(&self) -> Vec<String> {
        self.loaded.lock().unwrap().clone()
    }
}

fn editor(markdown: &str, gate: &Arc<Gate>, icon: Option<IconImage>) -> Container {
    let mut editor = RichMarkdownEditWidget::new(fonts(), None);
    editor.set_remote_image_loader(Some(gate.clone()));
    editor.set_link_placeholder_icon(icon);
    editor.set_markdown(markdown).unwrap();
    let mut c = Container {
        editor,
        fb: Framebuffer::new(WIDTH as u32, HEIGHT as u32),
    };
    c.perform_layout(WIDTH, HEIGHT);
    c.draw();
    c
}

/// A point of the editor where `url` is drawn.
fn point_on(c: &Container, url: &str) -> Point {
    (0..HEIGHT as i32)
        .flat_map(|y| (0..WIDTH as i32).map(move |x| Point::new(f64::from(x), f64::from(y))))
        .find(|p| c.editor.image_at(*p).as_deref() == Some(url))
        .unwrap_or_else(|| panic!("{url} is drawn nowhere"))
}

/// The pixels of the frame roughly `rgb`.
fn count(c: &Container, rgb: [u8; 3]) -> usize {
    c.fb.pixels()
        .chunks_exact(4)
        .filter(|p| (0..3).all(|i| p[i].abs_diff(rgb[i]) < 20))
        .count()
}

const URLS: [&str; 4] = [
    "https://a.invalid/text.png",
    "https://a.invalid/cell.png",
    "https://a.invalid/quoted-list.png",
    "https://a.invalid/nested.png",
];

fn all_places() -> String {
    format!(
        "one ![t]({}) two\n\n| a |\n| --- |\n| ![c]({}) |\n\n> - ![l]({})\n\nbetween\n\n> > ![n]({})\n",
        URLS[0], URLS[1], URLS[2], URLS[3]
    )
}

#[test]
fn rust_only_every_picture_of_the_editor_is_asked_of_its_own_loader_raw_blocks_included() {
    let gate = Arc::new(Gate::default());
    let c = editor(&all_places(), &gate, None);
    let raw = c.editor.document().blocks.iter();
    assert!(raw.filter(|b| b.kind == RichBlockKind::Raw).count() >= 2);
    let mut all = URLS.map(str::to_string).to_vec();
    all.sort();
    assert_eq!(gate.refused(), all);
}

#[test]
fn rust_only_a_refused_picture_is_named_under_the_point_and_reloads_alone() {
    for url in URLS {
        let gate = Arc::new(Gate::default());
        let mut c = editor(&all_places(), &gate, None);
        let refused = gate.refused().len();
        assert_eq!(count(&c, [255, 0, 0]), 0);

        let clicked = c.editor.image_at(point_on(&c, url)).unwrap();
        gate.allow(&clicked);
        c.editor.reload_image(&clicked);
        c.draw();
        c.perform_layout(WIDTH, HEIGHT);
        c.draw();

        assert_eq!(gate.loaded(), vec![url.to_string()]);
        assert_eq!(gate.refused().len(), refused, "no other was asked again");
        let red = count(&c, [255, 0, 0]);
        let whole = (PICTURE * PICTURE) as usize;
        assert!(red > whole * 9 / 10, "{url} shows at its size: {red}");
        assert_eq!(c.editor.markdown(), all_places());
        assert!(!c.editor.needs_draw(), "{url}: nothing is left to wait for");
    }
}

#[test]
fn rust_only_no_picture_is_named_beside_one() {
    let gate = Arc::new(Gate::default());
    let c = editor("one ![t](https://a.invalid/text.png) two", &gate, None);
    let on = point_on(&c, "https://a.invalid/text.png");
    assert_eq!(c.editor.image_at(Point::new(1.0, on.y)), None);
    assert_eq!(c.editor.image_at(Point::new(on.x, 1.0)), None);
}

#[test]
fn rust_only_reloading_a_picture_keeps_the_undo_history() {
    let gate = Arc::new(Gate::default());
    let mut c = editor("![t](https://a.invalid/text.png)", &gate, None);
    let before = c.editor.markdown();
    c.editor.state_mut().type_text("x").unwrap();
    assert_ne!(c.editor.markdown(), before);

    gate.allow("https://a.invalid/text.png");
    c.editor.reload_image("https://a.invalid/text.png");
    c.draw();
    assert_eq!(gate.loaded().len(), 1);
    assert!(c.editor.state().history().can_undo());
}

#[test]
fn rust_only_the_editor_shows_the_placeholder_icon_until_a_picture_loads() {
    let green = [0u8, 200, 0, 255].repeat(16 * 16);
    let icon = IconImage::from_rgba(Arc::new(green), 16, 16, Size::new(16.0, 16.0)).unwrap();
    let url = "https://a.invalid/text.png";
    for markdown in [format!("![t]({url})"), format!("> > ![t]({url})")] {
        let gate = Arc::new(Gate::default());
        let mut c = editor(&markdown, &gate, Some(icon.clone()));
        assert!(count(&c, [0, 200, 0]) >= 200, "{markdown}: the icon shows");

        gate.allow(url);
        c.editor.reload_image(url);
        c.draw();
        c.draw();
        assert_eq!(count(&c, [0, 200, 0]), 0, "{markdown}: the picture does");
    }
}

#[test]
fn rust_only_a_viewers_refused_picture_is_named_and_reloads_alone() {
    set_current_viewport(Size::new(WIDTH, HEIGHT));
    let gate = Arc::new(Gate::default());
    let (a, b) = ("https://a.invalid/a.png", "https://a.invalid/b.png");
    let mut view = MarkdownView::new(format!("![a](<{a}>)\n\n![b](<{b}>)"), fonts().regular)
        .with_remote_image_loader(gate.clone());
    let mut fb = Framebuffer::new(WIDTH as u32, HEIGHT as u32);
    let mut frame = |view: &mut MarkdownView| {
        let size = view.layout(Size::new(WIDTH, HEIGHT));
        view.set_bounds(Rect::new(0.0, 0.0, size.width, size.height));
        let mut ctx = GfxCtx::new(&mut fb);
        ctx.clear(Color::white());
        paint_subtree(view, &mut ctx);
    };
    frame(&mut view);
    assert_eq!(gate.refused().len(), 2);

    let named = (0..HEIGHT as i32)
        .find_map(|y| view.image_at_point(Point::new(14.0, f64::from(y))))
        .expect("a picture is under the column");
    assert_eq!(named, b, "the lower one");
    gate.allow(&named);
    view.reload_image(&named);
    frame(&mut view);
    frame(&mut view);
    assert_eq!(gate.loaded(), vec![b.to_string()]);
    assert_eq!(gate.refused().len(), 2, "the other is not asked again");
}
