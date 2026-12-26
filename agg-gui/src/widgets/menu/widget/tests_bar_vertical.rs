//! Where a vertical `MenuBar` puts its titles (`bar_layout.rs`): from the top
//! of its own bounds, whatever height its parent offered it. A title outside
//! the bounds is clipped away when painted and never reached by a press.
//!
//! The parents here differ in how they place a child. A `FlexColumn` lays the
//! bar out again at the height it gives it; `Named` (like the other
//! single-child wrappers) gives it the height it asked for without laying it
//! out again; the `App` sets the root's bounds before it lays it out.

use std::sync::{Arc, MutexGuard};

use crate::event::{Event, EventResult, Modifiers, MouseButton};
use crate::framebuffer::Framebuffer;
use crate::geometry::{Point, Rect, Size};
use crate::gfx_ctx::GfxCtx;
use crate::text::Font;
use crate::widget::{dispatch_event, hit_test_subtree, App, Widget};
use crate::widgets::{FlexColumn, Named};

use super::super::geometry::menu_vertical_row_height;
use super::super::model::MenuItem;
use super::{MenuBar, MenuOrientation, TopMenu};

const LABELS: [&str; 3] = ["File", "Edit", "View"];
/// Far more height than three titles need.
const OFFERED: Size = Size {
    width: 120.0,
    height: 300.0,
};

/// Desktop baseline, as in the sibling MenuBar test files.
fn desktop() -> MutexGuard<'static, ()> {
    let guard = crate::input_profile::profile_test_lock();
    crate::input_profile::set_input_profile(crate::input_profile::InputProfile::Desktop);
    crate::touch_state::clear_last_touch_event_for_testing();
    crate::ux_scale::set_ux_scale(1.0);
    crate::widget::set_current_viewport(OFFERED);
    guard
}

fn vertical_bar() -> MenuBar {
    const FONT_BYTES: &[u8] = include_bytes!("../../../../../demo/assets/CascadiaCode.ttf");
    let font = Arc::new(Font::from_slice(FONT_BYTES).expect("font"));
    let menus = LABELS
        .iter()
        .map(|label| TopMenu::new(*label, vec![MenuItem::action(*label, *label).into()]))
        .collect();
    MenuBar::new(font, menus, |_| {}).with_orientation(MenuOrientation::Vertical)
}

fn used_height() -> f64 {
    LABELS.len() as f64 * menu_vertical_row_height()
}

type Build = fn() -> Box<dyn Widget>;

/// The columns a bar is tried in: directly, taking the whole height, and
/// inside a wrapper that takes the whole height.
const COLUMNS: [(&str, Build); 3] = [
    ("fixed", || {
        Box::new(FlexColumn::new().add(Box::new(vertical_bar())))
    }),
    ("flex", || {
        Box::new(FlexColumn::new().add_flex(Box::new(vertical_bar()), 1.0))
    }),
    ("wrapped", || {
        let wrapped = Named::new("Sidebar", Box::new(vertical_bar()));
        Box::new(FlexColumn::new().add_flex(Box::new(wrapped), 1.0))
    }),
];

fn laid_out(build: Build) -> Box<dyn Widget> {
    let mut root = build();
    root.set_bounds(Rect::new(0.0, 0.0, OFFERED.width, OFFERED.height));
    root.layout(OFFERED);
    root
}

/// The bar under `widget`, and where its (0, 0) is in `widget`'s space.
fn find_bar(widget: &dyn Widget) -> (&MenuBar, Point) {
    let mut at = Point::ORIGIN;
    let mut widget = widget;
    loop {
        if let Some(bar) = widget.as_any().and_then(|any| any.downcast_ref()) {
            return (bar, at);
        }
        widget = widget.children()[0].as_ref();
        at.x += widget.bounds().x;
        at.y += widget.bounds().y;
    }
}

/// The titles are stacked from the top of the bar's bounds, across its width,
/// and each title's child is on it.
fn assert_titles_at_the_top(bar: &MenuBar, case: &str) {
    let bounds = bar.bounds();
    let row_h = menu_vertical_row_height();
    assert_eq!(bar.menus().len(), LABELS.len());
    assert_eq!(bar.children().len(), LABELS.len());
    for (i, (menu, child)) in bar.menus().iter().zip(bar.children()).enumerate() {
        let top = bounds.height - i as f64 * row_h;
        let expected = Rect::new(0.0, top - row_h, bounds.width, row_h);
        assert_eq!(menu.rect, expected, "{case}: title {i} in {bounds:?}");
        assert_eq!(child.bounds(), expected, "{case}: child {i}");
        assert!(expected.y >= 0.0, "{case}: title {i} is below the bar");
    }
}

#[test]
fn titles_lie_inside_the_bar_in_a_column_with_height_to_spare() {
    let _guard = desktop();
    for (case, build) in COLUMNS {
        let root = laid_out(build);
        assert_titles_at_the_top(find_bar(root.as_ref()).0, case);
    }
}

#[test]
fn a_press_on_each_title_in_a_column_opens_its_menu() {
    let _guard = desktop();
    for (case, build) in COLUMNS {
        for (i, label) in LABELS.iter().enumerate() {
            let mut root = laid_out(build);
            let (bar, at) = find_bar(root.as_ref());
            // Where the title is seen: the i-th row from the top of the bar.
            let row_h = menu_vertical_row_height();
            let centre = Point::new(
                at.x + bar.bounds().width * 0.5,
                at.y + bar.bounds().height - (i as f64 + 0.5) * row_h,
            );
            let path = hit_test_subtree(root.as_ref(), centre)
                .unwrap_or_else(|| panic!("{case}: nothing under {label}"));
            let press = Event::MouseDown {
                pos: centre,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            };
            let result = dispatch_event(&mut root, &path, &press, centre);
            let (bar, _) = find_bar(root.as_ref());
            assert_eq!(bar.open_index, Some(i), "{case}: press on {label}");
            assert_eq!(result, EventResult::Consumed, "{case}: press on {label}");
            // The menu opens beside the title, its top level with the title's.
            let anchor = bar.popup().state.anchor;
            let title = bar.menus()[i].rect;
            assert_eq!(
                (anchor.x, anchor.y),
                (title.x + title.width, title.y + title.height),
                "{case}: {label}'s menu"
            );
        }
    }
}

/// `root` painted by the `App` in a window of `size`, bottom row first.
fn painted(root: Box<dyn Widget>, size: Size) -> Vec<u8> {
    let mut app = App::new(root);
    app.layout(size);
    let mut fb = Framebuffer::new(size.width as u32, size.height as u32);
    app.paint(&mut GfxCtx::new(&mut fb));
    fb.pixels().to_vec()
}

/// The bar in a column looks as it does in a window of exactly its size.
#[test]
fn titles_are_painted_inside_the_bar_in_a_column_with_height_to_spare() {
    let _guard = desktop();
    let exact = Size::new(OFFERED.width, used_height());
    let expected = painted(Box::new(vertical_bar()), exact);
    let row_bytes = OFFERED.width as usize * 4;
    assert!(
        expected.chunks(4).any(|pixel| pixel != &expected[..4]),
        "the titles show against the bar"
    );
    for (case, build) in &COLUMNS[..] {
        let root = laid_out(*build);
        let (bar, at) = find_bar(root.as_ref());
        // The titles' part of the bar: its topmost `used_height` rows.
        let bottom = (at.y + bar.bounds().height - used_height()) as usize;
        let pixels = painted(build(), OFFERED);
        let start = bottom * row_bytes;
        let titles = &pixels[start..start + expected.len()];
        let differing = titles
            .chunks(4)
            .zip(expected.chunks(4))
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(differing, 0, "{case}: pixels unlike the bar on its own");
    }
}

/// A parent may stretch the bar past the height it asked for, or give it
/// another width than it offered.
#[test]
fn titles_follow_bounds_set_after_layout() {
    let _guard = desktop();
    let mut bar = vertical_bar();
    let size = bar.layout(OFFERED);
    assert_eq!(size, Size::new(OFFERED.width, used_height()));
    for (width, height) in [
        (OFFERED.width, used_height()),
        (OFFERED.width, used_height() + 57.0),
        (80.0, used_height() + 10.0),
        (OFFERED.width, used_height()),
    ] {
        bar.set_bounds(Rect::new(5.0, 7.0, width, height));
        assert_titles_at_the_top(&bar, &format!("{width} x {height}"));
    }
}

/// The row height is `layout`'s choice: bounds set after the touch metrics
/// changed keep it until the next layout.
#[test]
fn bounds_set_after_layout_keep_the_touch_grown_rows() {
    let _guard = desktop();
    crate::input_profile::set_input_profile(crate::input_profile::InputProfile::MobileOther);
    let touch_row_h = menu_vertical_row_height();
    let mut bar = vertical_bar();
    let size = bar.layout(OFFERED);
    crate::input_profile::set_input_profile(crate::input_profile::InputProfile::Desktop);
    assert!(touch_row_h > menu_vertical_row_height());

    bar.set_bounds(Rect::new(0.0, 0.0, size.width, size.height));
    for (i, menu) in bar.menus().iter().enumerate() {
        let y = size.height - (i + 1) as f64 * touch_row_h;
        assert_eq!(menu.rect, Rect::new(0.0, y, size.width, touch_row_h));
    }
}

/// The `App` sets its root's bounds and then lays it out, with no bounds set
/// afterwards.
#[test]
fn titles_are_at_the_top_of_a_bar_that_fills_the_window() {
    let _guard = desktop();
    let mut app = App::new(Box::new(vertical_bar()));
    app.layout(OFFERED);
    let (bar, _) = find_bar(app.root());
    assert_eq!(bar.bounds().height, OFFERED.height);
    assert_titles_at_the_top(bar, "root");
}

/// In a window too short for all of them the first titles stay in view, and
/// the last fall off the bottom.
#[test]
fn the_first_title_stays_at_the_top_of_a_window_too_short_for_all() {
    let _guard = desktop();
    let row_h = menu_vertical_row_height();
    let short = Size::new(OFFERED.width, 60.0);
    assert!(row_h < short.height && short.height < used_height());
    let mut app = App::new(Box::new(vertical_bar()));
    app.layout(short);

    let (bar, _) = find_bar(app.root());
    assert_eq!(bar.bounds().height, short.height);
    for (i, (menu, child)) in bar.menus().iter().zip(bar.children()).enumerate() {
        let y = short.height - (i + 1) as f64 * row_h;
        let expected = Rect::new(0.0, y, short.width, row_h);
        assert_eq!(menu.rect, expected, "title {i}");
        assert_eq!(child.bounds(), expected, "child {i}");
    }
}
