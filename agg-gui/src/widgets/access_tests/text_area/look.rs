//! An area that was told and then looks otherwise: what was measured before is
//! of no use, and none of it may be told.

use super::*;

/// Puts the letter spacing of this thread back.
struct Interval(f64);

impl Drop for Interval {
    fn drop(&mut self) {
        crate::font_settings::set_interval(self.0);
    }
}

/// More than the area wraps of itself.
fn text() -> String {
    format!("{LONG_WORDS}\nfi AVA, two  words\n\n").repeat(40) + "end"
}

/// `area`, its caret at the start, never laid out but in a window of `size`.
fn made_at(area: TextArea, size: Size) -> Page {
    let state = area.edit_state();
    let mut page = Page {
        screen: Screen {
            app: App::new(Box::new(area)),
            tree: AccessTree::new(),
        },
        state,
    };
    page.put_caret(0);
    sized(&mut page, size);
    page
}

/// Lay `page` out in a window of `size` and tell its tree.
fn sized(page: &mut Page, size: Size) {
    page.screen.app.layout(size);
    page.screen.tree.update(&page.screen.app, "Test");
}

#[test]
fn a_resized_area_is_told_as_made_at_that_size() {
    for align in [TextHAlign::Left, TextHAlign::Center, TextHAlign::Right] {
        for wrap in [true, false] {
            let make = || {
                TextArea::new(sans())
                    .with_text(text())
                    .with_word_wrap(wrap)
                    .with_content_h_align(align)
            };
            let mut page = made_at(make(), VIEW);
            for (width, height) in [
                (250.0, 600.0),
                (390.0, 600.0),
                (390.0, 200.0),
                (120.0, 90.0),
            ] {
                let size = Size::new(width, height);
                sized(&mut page, size);
                let new = made_at(make(), size);
                let what = format!("{align:?}, {wrap}, {width}");
                random::assert_like(&page, &new, &what);
                let x = |page: &Page| page.lines()[1].bounds.x;
                assert!((x(&page) - x(&new)).abs() < 0.01, "{what}");
            }
        }
    }
}

#[test]
fn an_area_that_wraps_or_no_longer_does_is_told_so() {
    let mut page = Page::focused(TextArea::new(sans()).with_text(text()));
    for wrap in [false, true, false] {
        let before = page.texts();
        page.area().set_word_wrap(wrap);
        page.screen.frame();
        assert_ne!(page.texts(), before);
        random::assert_as_new(&page, wrap, &format!("{wrap}"));
    }
}

#[test]
fn an_area_aligned_otherwise_is_told_where_its_lines_are() {
    let align = Rc::new(Cell::new(TextHAlign::Left));
    let area = TextArea::new(sans()).with_text(text());
    let mut page = Page::focused(area.with_h_align_cell(Rc::clone(&align)));
    for now in [TextHAlign::Right, TextHAlign::Center, TextHAlign::Left] {
        align.set(now);
        page.screen.frame();
        let new = TextArea::new(sans()).with_text(text());
        let new = Page::new(new.with_content_h_align(now));
        random::assert_like(&page, &new, &format!("{now:?}"));
        let x = |page: &Page| page.lines()[1].bounds.x;
        assert!((x(&page) - x(&new)).abs() < 0.01, "{now:?}");
    }
}

#[test]
fn letters_set_wider_apart_are_told_there() {
    let _back = Interval(crate::font_settings::current_interval());
    let area = TextArea::new(sans()).with_text(text());
    let mut page = Page::focused(area.with_word_wrap(false));
    let end = |page: &Page| *page.lines()[0].xs.last().expect("one");
    let before = end(&page);
    crate::font_settings::set_interval(0.1);
    page.screen.frame();
    assert!(end(&page) > before + 50.0);
    random::assert_as_new(&page, false, "wider");
}
