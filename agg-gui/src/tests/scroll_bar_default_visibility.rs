//! The default scroll-bar policy: a bar shows whenever its content overflows
//! the view and is hidden when it does not, with no hover needed. Auto-hide
//! (a floating bar that stays out of sight until hovered) is the opt-in
//! [`ScrollBarVisibility::VisibleWhenNeeded`]; its behaviour is pinned in
//! `scroll_bar_appearance_tests`.
//!
//! Every scrolling widget reads the global policy (`current_scroll_visibility`)
//! and paints through the same `ScrollbarAxis::prepare_paint`: `ScrollView`
//! (and the list views and panels built on it), `TextArea`, `RichTextEdit`,
//! the Markdown editor and the combo-box popup. The `ScrollView` and
//! `TextArea` cases here drive real widgets; the axis case covers the shared
//! painting path the others use.

use super::*;
use crate::widget::paint_subtree;
use crate::widgets::scroll_view::{current_scroll_style, current_scroll_visibility};
use crate::widgets::scrollbar::{ScrollbarAxis, ScrollbarGeometry, ScrollbarOrientation};
use crate::widgets::TextArea;
use crate::{clock, Event, Point, Rect, ScrollBarVisibility};
use std::sync::Arc;

#[test]
fn the_default_policy_shows_a_bar_whenever_content_overflows() {
    assert_eq!(
        ScrollBarVisibility::default(),
        ScrollBarVisibility::AlwaysVisible
    );
    assert_eq!(
        current_scroll_visibility(),
        ScrollBarVisibility::AlwaysVisible
    );
}

/// A 200 x 100 `ScrollView` with the default style and visibility over
/// `w` x `h` content.
fn default_view(w: f64, h: f64) -> ScrollView {
    let content = SizedBox::new().with_width(w).with_height(h);
    let mut scroll = ScrollView::new(Box::new(content)).horizontal(true);
    scroll.layout(Size::new(200.0, 100.0));
    scroll.set_bounds(Rect::new(0.0, 0.0, 200.0, 100.0));
    scroll
}

fn paint_bars(scroll: &mut ScrollView) {
    let mut fb = Framebuffer::new(200, 100);
    let mut ctx = GfxCtx::new(&mut fb);
    scroll.paint_overlay(&mut ctx);
}

#[test]
fn a_default_scroll_view_shows_its_bars_at_full_opacity_on_overflow_without_hover() {
    let _clock = clock::scoped_virtual(None);
    let mut scroll = default_view(500.0, 500.0);
    paint_bars(&mut scroll);
    let p = scroll.scroll_bar_properties();
    for (name, axis) in [("vertical", p.vertical), ("horizontal", p.horizontal)] {
        assert!(axis.showing, "{name}");
        assert_eq!(axis.fade_target, 1.0, "{name}");
        // At full opacity from its first frame: no fade-in to wait for.
        assert_eq!(axis.opacity, 1.0, "{name}");
    }
    // Scrolling and the cursor leaving change nothing.
    scroll.set_scroll_offset(50.0);
    scroll.on_event(&Event::MouseMove {
        pos: Point::new(20.0, 50.0),
    });
    paint_bars(&mut scroll);
    assert_eq!(scroll.scroll_bar_properties().vertical.opacity, 1.0);
}

#[test]
fn a_default_scroll_view_hides_its_bars_when_the_content_fits() {
    let _clock = clock::scoped_virtual(None);
    let mut scroll = default_view(100.0, 50.0);
    paint_bars(&mut scroll);
    let p = scroll.scroll_bar_properties();
    for (name, axis) in [("vertical", p.vertical), ("horizontal", p.horizontal)] {
        assert!(!axis.showing, "{name}");
        assert_eq!(axis.fade_target, 0.0, "{name}");
        assert_eq!(axis.opacity, 0.0, "{name}");
    }
    // Only the axis that overflows shows its bar.
    let mut tall = default_view(100.0, 500.0);
    paint_bars(&mut tall);
    let p = tall.scroll_bar_properties();
    assert_eq!(p.vertical.opacity, 1.0);
    assert_eq!(p.horizontal.opacity, 0.0);
}

/// The painting path `TextArea`, `RichTextEdit`, the Markdown editor and the
/// combo-box popup share, fed the global defaults as they feed it.
#[test]
fn the_shared_bar_paints_with_the_global_defaults_only_on_overflow() {
    let _clock = clock::scoped_virtual(None);
    let geom = ScrollbarGeometry {
        orientation: ScrollbarOrientation::Vertical,
        track_start: 0.0,
        track_end: 100.0,
        cross_end: 200.0,
        hit_margin: 0.0,
    };
    let mut axis = ScrollbarAxis {
        enabled: true,
        content: 500.0,
        ..ScrollbarAxis::default()
    };
    let bar = axis.prepare_paint(
        100.0,
        current_scroll_style(),
        current_scroll_visibility(),
        geom,
    );
    let bar = bar.expect("an overflowing bar paints without hover");
    assert_eq!(bar.alpha, 1.0);

    axis.content = 80.0;
    assert!(axis
        .prepare_paint(
            100.0,
            current_scroll_style(),
            current_scroll_visibility(),
            geom
        )
        .is_none());
}

fn font() -> Arc<crate::text::Font> {
    Arc::new(crate::text::Font::from_slice(TEST_FONT).expect("test font loads"))
}

/// The right-hand strip of a 200 x 100 `TextArea` holding `lines` lines,
/// where its vertical bar sits.
fn text_area_bar_strip(lines: usize) -> Vec<u8> {
    let text = (1..=lines)
        .map(|n| format!("{n}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut area = TextArea::new(font()).with_text(text);
    area.layout(Size::new(200.0, 100.0));
    area.set_bounds(Rect::new(0.0, 0.0, 200.0, 100.0));
    let mut fb = Framebuffer::new(200, 100);
    {
        let mut ctx = GfxCtx::new(&mut fb);
        ctx.clear(Color::rgba(1.0, 1.0, 1.0, 1.0));
        paint_subtree(&mut area, &mut ctx);
    }
    let px = fb.pixels();
    let mut strip = Vec::new();
    for y in 0..100usize {
        for x in 180..200usize {
            let i = (y * 200 + x) * 4;
            strip.extend_from_slice(&px[i..i + 4]);
        }
    }
    strip
}

#[test]
fn a_default_text_area_shows_its_bar_on_overflow_and_auto_hide_is_opt_in() {
    let _clock = clock::scoped_virtual(None);
    let shown = text_area_bar_strip(60);
    let fits = text_area_bar_strip(2);

    crate::set_scroll_visibility(ScrollBarVisibility::VisibleWhenNeeded);
    let auto_hidden = text_area_bar_strip(60);
    let fits_auto_hidden = text_area_bar_strip(2);
    crate::set_scroll_visibility(ScrollBarVisibility::default());

    // The same text with and without auto-hide differs only by the bar.
    assert_ne!(
        shown, auto_hidden,
        "an overflowing TextArea paints its bar without hover"
    );
    assert_eq!(
        fits, fits_auto_hidden,
        "text that fits paints no bar under either policy"
    );
}

/// Restores the thread's visuals when a test that switches theme ends.
struct VisualsGuard(crate::Visuals);

impl Drop for VisualsGuard {
    fn drop(&mut self) {
        crate::set_visuals(self.0.clone());
    }
}

/// WCAG relative luminance of an 8-bit sRGB pixel.
fn luminance(px: [u8; 3]) -> f64 {
    let lin = |c: u8| {
        let c = c as f64 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(px[0]) + 0.7152 * lin(px[1]) + 0.0722 * lin(px[2])
}

/// WCAG contrast ratio between two pixels.
fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

fn pixel_at(fb: &Framebuffer, x: f64, y: f64) -> [u8; 3] {
    let i = (y as usize * fb.width() as usize + x as usize) * 4;
    let px = fb.pixels();
    [px[i], px[i + 1], px[i + 2]]
}

#[test]
fn a_default_bar_rests_at_full_width_with_a_contrasting_thumb_in_both_themes() {
    let _clock = clock::scoped_virtual(None);
    let _visuals = VisualsGuard(crate::current_visuals());
    for (name, visuals) in [
        ("light", crate::Visuals::light()),
        ("dark", crate::Visuals::dark()),
    ] {
        crate::set_visuals(visuals.clone());
        let mut scroll = default_view(100.0, 500.0);
        let mut fb = Framebuffer::new(200, 100);
        {
            let mut ctx = GfxCtx::new(&mut fb);
            ctx.clear(visuals.window_fill);
            scroll.paint_overlay(&mut ctx);
        }
        let style = current_scroll_style();
        let bar = scroll.scroll_bar_properties().vertical;
        // Not hovered, yet the bar is at its full (hover) width, not the
        // thin floating width.
        assert_eq!(bar.track.width, style.bar_width, "{name} track");
        assert_eq!(bar.thumb.width, style.bar_width, "{name} thumb");

        // The thumb (at the top, offset 0) stands out from the track below it.
        let cx = bar.thumb.x + bar.thumb.width * 0.5;
        let thumb_px = pixel_at(&fb, cx, bar.thumb.y + bar.thumb.height * 0.5);
        let track_px = pixel_at(&fb, cx, bar.track.y + 5.0);
        assert!(
            bar.track.y + 5.0 < bar.thumb.y,
            "{name}: the sampled track point lies below the thumb"
        );
        let ratio = contrast(thumb_px, track_px);
        assert!(
            ratio >= 3.0,
            "{name}: thumb {thumb_px:?} on track {track_px:?} is {ratio:.2}:1, want >= 3:1"
        );
    }
}

#[test]
fn an_auto_hiding_bar_still_rests_thin_and_grows_on_hover() {
    let _clock = clock::scoped_virtual(None);
    let content = SizedBox::new().with_width(100.0).with_height(500.0);
    let mut scroll = ScrollView::new(Box::new(content))
        .with_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded);
    scroll.layout(Size::new(200.0, 100.0));
    scroll.set_bounds(Rect::new(0.0, 0.0, 200.0, 100.0));
    let style = current_scroll_style();
    paint_bars(&mut scroll);
    let bar = scroll.scroll_bar_properties().vertical;
    assert_eq!(bar.track.width, style.floating_width);
    assert_eq!(bar.thumb.width, style.floating_width);

    // Hovering it grows it to full width over the grow tween.
    scroll.on_event(&Event::MouseMove {
        pos: Point::new(bar.strip.x + bar.strip.width * 0.5, 50.0),
    });
    paint_bars(&mut scroll);
    clock::advance(std::time::Duration::from_secs(1));
    paint_bars(&mut scroll);
    assert_eq!(
        scroll.scroll_bar_properties().vertical.thumb.width,
        style.bar_width
    );
}
