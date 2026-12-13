//! Visibility and layout must agree across both axes, even when the
//! appearance panel switches the policy on an existing floating scroll view.
use agg_gui::{
    clock, Event, Framebuffer, GfxCtx, Point, ScrollBarVisibility, ScrollView, Size, SizedBox,
    Widget,
};
use std::time::Duration;

fn settle(view: &mut ScrollView) {
    let mut fb = Framebuffer::new(200, 100);
    let mut ctx = GfxCtx::new(&mut fb);
    view.paint_overlay(&mut ctx);
    clock::advance(Duration::from_secs(1));
    view.paint_overlay(&mut ctx);
}

#[test]
fn default_hover_is_transient_and_never_reflows_content() {
    let _clock = clock::scoped_virtual(None);
    let mut view = ScrollView::new(Box::new(SizedBox::new().with_height(500.)));
    view.layout(Size::new(200., 100.));
    settle(&mut view);
    let before = view.scroll_bar_properties();
    assert_eq!(before.vertical.opacity, 0.);
    assert_eq!(before.viewport.width, 200.);
    let x = before.vertical.strip.x + before.vertical.strip.width / 2.;
    view.on_event(&Event::MouseMove {
        pos: Point::new(x, 50.),
    });
    settle(&mut view);
    let over = view.scroll_bar_properties();
    assert_eq!(over.vertical.opacity, 1.);
    assert_eq!(over.viewport, before.viewport);
    view.on_event(&Event::MouseLeave);
    settle(&mut view);
    assert_eq!(view.scroll_bar_properties().vertical.opacity, 0.);
}

#[test]
fn persistent_bars_use_a_gutter_only_on_overflow_and_release_it_on_switch() {
    let _clock = clock::scoped_virtual(None);
    let size = Size::new(200., 100.);
    let mut view = ScrollView::new(Box::new(SizedBox::new().with_width(198.).with_height(500.)))
        .horizontal(true);
    view.set_bar_visibility(ScrollBarVisibility::AlwaysVisible);
    view.layout(size);
    settle(&mut view);
    let p = view.scroll_bar_properties();
    assert!(p.vertical.reserved > 0.);
    assert!(
        p.horizontal.reserved > 0.,
        "the vertical gutter also causes horizontal overflow"
    );
    assert_eq!(p.vertical.opacity, 1.);
    assert_eq!(p.horizontal.opacity, 1.);
    assert!(p.viewport.width <= p.vertical.strip.x);
    assert!(p.viewport.y >= p.horizontal.strip.y + p.horizontal.strip.height);
    for policy in [
        ScrollBarVisibility::VisibleWhenNeeded,
        ScrollBarVisibility::AlwaysHidden,
    ] {
        view.set_bar_visibility(policy);
        view.layout(size);
        settle(&mut view);
        let p = view.scroll_bar_properties();
        assert_eq!(p.vertical.reserved, 0.);
        assert_eq!(p.horizontal.reserved, 0.);
        assert_eq!(p.viewport.width, 200.);
        assert_eq!(p.viewport.height, 100.);
    }
    view.set_bar_visibility(ScrollBarVisibility::AlwaysVisible);
    view.layout(Size::new(200., 550.));
    let p = view.scroll_bar_properties();
    assert_eq!(p.vertical.reserved, 0.);
    assert_eq!(p.horizontal.reserved, 0.);
}
