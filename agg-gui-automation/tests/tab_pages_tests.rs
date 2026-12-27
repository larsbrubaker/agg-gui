//! Names on the pages of a `TabView`, which often repeat from page to page:
//! the page on show is the one a script means, while the others are in the
//! tree but not visible.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use agg_gui::{Font, Rect, TabView, Widget};
use agg_gui_automation::driver::HeadlessWindow;
use agg_gui_automation::name_pick;
use agg_gui_automation::probe::ProbeWidget;
use agg_gui_automation::tree_query;

const FONT: &[u8] = include_bytes!("../../demo/assets/CascadiaCode.ttf");

#[test]
fn a_name_on_several_pages_is_the_one_on_show() {
    let font = Arc::new(Font::from_slice(FONT).expect("font"));
    let cell = Rc::new(Cell::new(0));
    let page = || Box::new(ProbeWidget::new("ok"));
    let mut view = TabView::new(font)
        .add_tab("One", page())
        .add_tab("Two", page())
        .add_tab("Three", Box::new(ProbeWidget::new("three")))
        .with_active_tab_cell(Rc::clone(&cell));
    view.set_bounds(Rect::new(0.0, 0.0, 300.0, 200.0));
    let mut window = HeadlessWindow::new(300.0, 300.0);
    let tabs = window.add_child(Box::new(view)).expect("added");
    let mut beside = ProbeWidget::new("three");
    beside.set_bounds(Rect::new(0.0, 200.0, 300.0, 100.0));
    let beside = window.add_child(Box::new(beside)).expect("added");

    window.draw();
    let first = window.handle("ok").expect("found");
    for chosen in [0, 1, 0] {
        cell.set(chosen);
        agg_gui::animation::request_layout();
        window.draw();

        let root = window.root();
        let on_show = tree_query::children(root, &tabs).remove(0);
        let at = on_show.resolve(root);
        assert_eq!(tree_query::find_by_name(root, "ok").len(), 2);
        assert_eq!(window.handle("ok").expect("found").resolve(root), at);
        let hit = name_pick::find_on_screen(root, "ok", window.size()).expect("on show");
        assert_eq!(hit.handle.resolve(root), at);
        // A handle keeps to its widget, out of sight and back.
        assert!(first.is_attached(root));
        let shows = tree_query::actually_visible_on_screen(root, &first, window.size());
        assert_eq!(shows, chosen == 0);
        assert_eq!(window.handle("three").expect("found"), beside);
    }
}
