//! The stock vector icons (`crate::stock_icons`) painted through the software
//! [`GfxCtx`] at device scale 1 and 2, read back pixel by pixel: the icon
//! stays inside its rect, uses exactly the colour it is given, and its
//! straight edges are crisp (whole device pixels, no half-covered fringe).

use super::*;
use crate::draw_ctx::DrawCtx;
use crate::geometry::Rect;
use crate::stock_icons::paint_panel_left_icon;

/// A colour no channel of which is 0 or 255, so a blend or a wrong colour shows.
const INK: Color = Color {
    r: 0.2,
    g: 0.6,
    b: 0.8,
    a: 1.0,
};
const INK_RGB: [u8; 3] = [51, 153, 204];
/// The icon's rect in logical units (Y up).
const RECT: Rect = Rect {
    x: 4.0,
    y: 5.0,
    width: 14.0,
    height: 12.0,
};

/// Paints the icon at `scale` over black and returns the framebuffer.
fn paint_at(scale: f64) -> Framebuffer {
    let side = (24.0 * scale) as u32;
    let mut fb = Framebuffer::new(side, side);
    {
        let mut gfx = GfxCtx::new(&mut fb);
        let ctx: &mut dyn DrawCtx = &mut gfx;
        ctx.clear(Color::rgba(0.0, 0.0, 0.0, 1.0));
        ctx.scale(scale, scale);
        paint_panel_left_icon(ctx, RECT, INK);
    }
    fb
}

fn is_ink(p: [u8; 4]) -> bool {
    (0..3).all(|i| (p[i] as i32 - INK_RGB[i] as i32).abs() <= 1)
}

fn is_background(p: [u8; 4]) -> bool {
    p[0] == 0 && p[1] == 0 && p[2] == 0
}

/// The device-pixel box of [`RECT`] at `scale`: (x0, y0, x1, y1), end-exclusive.
fn device_box(scale: f64) -> (u32, u32, u32, u32) {
    let d = |v: f64| (v * scale).round() as u32;
    (
        d(RECT.x),
        d(RECT.y),
        d(RECT.x + RECT.width),
        d(RECT.y + RECT.height),
    )
}

fn check_scale(scale: f64) {
    let fb = paint_at(scale);
    let (x0, y0, x1, y1) = device_box(scale);
    let line = (scale * 1.2).round().max(1.0) as u32;
    let mid_y = (y0 + y1) / 2;
    let mid_x = (x0 + x1) / 2;
    // Nothing outside the rect.
    for y in 0..fb.height() {
        for x in 0..fb.width() {
            let inside = (x0..x1).contains(&x) && (y0..y1).contains(&y);
            if !inside {
                assert!(
                    is_background(sample(&fb, x, y)),
                    "scale {scale}: ink outside the rect at ({x}, {y})"
                );
            }
        }
    }
    // The outline's straight edges: every pixel of the line is full ink, the next one in is
    // untouched (crisp, no fringe).
    for i in 0..line {
        assert!(
            is_ink(sample(&fb, x0 + i, mid_y)),
            "scale {scale}: left edge"
        );
        assert!(
            is_ink(sample(&fb, x1 - 1 - i, mid_y)),
            "scale {scale}: right edge"
        );
        assert!(
            is_ink(sample(&fb, mid_x, y0 + i)),
            "scale {scale}: bottom edge"
        );
        assert!(
            is_ink(sample(&fb, mid_x, y1 - 1 - i)),
            "scale {scale}: top edge"
        );
    }
    assert!(
        is_background(sample(&fb, x0 + line, mid_y)),
        "scale {scale}: inside the left edge"
    );
    assert!(
        is_background(sample(&fb, x1 - 1 - line, mid_y)),
        "scale {scale}: inside the right edge"
    );
    // The divider, a third of the way across, with hollow panes on both sides of it.
    let divider = x0 + ((x1 - x0) as f64 / 3.0).round() as u32;
    for i in 0..line {
        assert!(
            is_ink(sample(&fb, divider + i, mid_y)),
            "scale {scale}: divider"
        );
    }
    assert!(
        is_background(sample(&fb, divider - 1, mid_y)),
        "scale {scale}: left pane is hollow"
    );
    assert!(
        is_background(sample(&fb, divider + line, mid_y)),
        "scale {scale}: left of the right pane is hollow"
    );
    assert!(
        is_background(sample(&fb, (divider + x1) / 2, mid_y)),
        "scale {scale}: right pane is hollow"
    );
}

#[test]
fn panel_left_icon_is_a_crisp_box_with_a_left_divider_at_1x() {
    check_scale(1.0);
}

#[test]
fn panel_left_icon_is_a_crisp_box_with_a_left_divider_at_2x() {
    check_scale(2.0);
}

#[test]
fn panel_left_icon_paints_nothing_for_an_empty_rect() {
    let mut fb = Framebuffer::new(8, 8);
    {
        let mut gfx = GfxCtx::new(&mut fb);
        let ctx: &mut dyn DrawCtx = &mut gfx;
        ctx.clear(Color::rgba(0.0, 0.0, 0.0, 1.0));
        paint_panel_left_icon(ctx, Rect::new(2.0, 2.0, 0.0, 4.0), INK);
    }
    for y in 0..8 {
        for x in 0..8 {
            assert!(is_background(sample(&fb, x, y)));
        }
    }
}

/// Through a toolbar-style icon-only `Button`, the icon takes the button's text colour,
/// which follows the theme.
#[test]
fn panel_left_icon_in_a_button_uses_the_theme_text_colour() {
    let font = std::sync::Arc::new(crate::text::Font::from_slice(TEST_FONT).expect("font"));
    for visuals in [
        crate::theme::Visuals::dark(),
        crate::theme::Visuals::light(),
    ] {
        crate::theme::set_visuals(visuals.clone());
        let mut button = Button::new("", std::sync::Arc::clone(&font))
            .with_ghost()
            .with_active_fn(|| false)
            .with_min_size(Size::new(30.0, 28.0))
            .with_icon_painter(|ctx, size, color| {
                let r = Rect::new(
                    (size.width - 14.0) / 2.0,
                    (size.height - 12.0) / 2.0,
                    14.0,
                    12.0,
                );
                paint_panel_left_icon(ctx, r, color)
            });
        let used = button.layout(Size::new(100.0, 40.0));
        button.set_bounds(crate::geometry::Rect::new(
            0.0,
            0.0,
            used.width,
            used.height,
        ));
        let mut fb = Framebuffer::new(used.width as u32, used.height as u32);
        {
            let mut gfx = GfxCtx::new(&mut fb);
            gfx.clear(visuals.panel_fill);
            crate::widget::paint_subtree(&mut button, &mut gfx);
        }
        let text = visuals.text_color;
        let want = [text.r, text.g, text.b].map(|c| (c * 255.0).round() as i32);
        // The left edge of the icon box, half way up.
        let x = ((used.width - 14.0) / 2.0).round() as u32;
        let y = (used.height / 2.0) as u32;
        let p = sample(&fb, x, y);
        assert!(
            (0..3).all(|i| (p[i] as i32 - want[i]).abs() <= 2),
            "icon pixel {p:?}, text colour {want:?}"
        );
    }
    crate::theme::set_visuals(crate::theme::Visuals::dark());
}

/// A disabled ghost button stays clear, as an idle one is: only its dimmed icon shows, with no
/// box around it that would make it stand out from the tools beside it that can be used.
#[test]
fn a_disabled_ghost_button_paints_no_box() {
    let font = std::sync::Arc::new(crate::text::Font::from_slice(TEST_FONT).expect("font"));
    let visuals = crate::theme::Visuals::light();
    crate::theme::set_visuals(visuals.clone());
    let paint = |enabled: bool| {
        let mut button = Button::new("", std::sync::Arc::clone(&font))
            .with_ghost()
            .with_active_fn(|| false)
            .with_enabled_fn(move || enabled)
            .with_min_size(Size::new(30.0, 28.0))
            .with_icon_painter(|ctx, size, color| {
                ctx.set_fill_color(color);
                ctx.begin_path();
                ctx.rect(size.width / 2.0 - 3.0, size.height / 2.0 - 3.0, 6.0, 6.0);
                ctx.fill();
            });
        let used = button.layout(Size::new(100.0, 40.0));
        button.set_bounds(Rect::new(0.0, 0.0, used.width, used.height));
        let mut fb = Framebuffer::new(used.width as u32, used.height as u32);
        let mut gfx = GfxCtx::new(&mut fb);
        gfx.clear(Color::rgb(1.0, 0.0, 0.0));
        crate::widget::paint_subtree(&mut button, &mut gfx);
        drop(gfx);
        let (w, h) = (used.width as u32, used.height as u32);
        let near_edge = sample(&fb, 0, h / 2);
        let inside = sample(&fb, 5, h / 2);
        (near_edge, inside, sample(&fb, w / 2, h / 2))
    };
    let (edge, inside, icon) = paint(false);
    let (_, clear, full) = paint(true);
    assert_eq!(clear[..3], [255, 0, 0], "an idle ghost button is clear");
    assert_eq!(inside, clear, "no fill");
    assert_eq!(edge, clear, "no outline");
    assert_ne!(icon, clear, "the icon still shows");
    assert_ne!(icon, full, "and is dimmed");
}

/// Paints a disabled ghost button on red and returns the picture.
fn disabled_ghost(label: &str, outlined: bool) -> Framebuffer {
    let font = std::sync::Arc::new(crate::text::Font::from_slice(TEST_FONT).expect("font"));
    let mut button = Button::new(label, font)
        .with_ghost()
        .with_active_fn(|| false)
        .with_enabled_fn(|| false)
        .with_min_size(Size::new(60.0, 28.0));
    if outlined {
        button = button.with_outlined();
    }
    let used = button.layout(Size::new(100.0, 40.0));
    button.set_bounds(Rect::new(0.0, 0.0, used.width, used.height));
    let mut fb = Framebuffer::new(used.width as u32, used.height as u32);
    let mut gfx = GfxCtx::new(&mut fb);
    gfx.clear(Color::rgb(1.0, 0.0, 0.0));
    crate::widget::paint_subtree(&mut button, &mut gfx);
    drop(gfx);
    fb
}

/// A ghost button that has an outline keeps it when disabled, in the colour every disabled
/// button's outline has, and still has no fill.
#[test]
fn a_disabled_outlined_ghost_button_keeps_a_dimmed_outline() {
    for visuals in [
        crate::theme::Visuals::light(),
        crate::theme::Visuals::dark(),
    ] {
        crate::theme::set_visuals(visuals.clone());
        let fb = disabled_ghost("", true);
        let stroke = Button::disabled_colors(&visuals).1;
        let edge = sample(&fb, 0, fb.height() / 2);
        let expected = [
            stroke.r * stroke.a + 1.0 - stroke.a,
            stroke.g * stroke.a,
            stroke.b * stroke.a,
        ];
        for (got, want) in edge.iter().zip(expected) {
            assert!(
                (f32::from(*got) - want * 255.0).abs() <= 3.0,
                "outline {edge:?}, not {expected:?}"
            );
        }
        assert_eq!(sample(&fb, 5, fb.height() / 2)[..3], [255, 0, 0], "no fill");
    }
    crate::theme::set_visuals(crate::theme::Visuals::dark());
}

/// The label of a disabled ghost button is drawn, in the disabled text colour.
#[test]
fn a_disabled_ghost_buttons_label_is_dimmed() {
    let visuals = crate::theme::Visuals::light();
    crate::theme::set_visuals(visuals.clone());
    let fb = disabled_ghost("HHHH", false);
    let pixels = (0..fb.height()).flat_map(|y| (0..fb.width()).map(move |x| (x, y)));
    // The background is pure red, so the least red pixel is the most covered.
    let ink = pixels
        .map(|(x, y)| sample(&fb, x, y))
        .min_by_key(|p| p[0])
        .expect("pixels");
    let dim = Button::disabled_colors(&visuals).2;
    let want = 255.0 * (dim.r * dim.a + 1.0 - dim.a);
    assert!(
        (f32::from(ink[0]) - want).abs() <= 6.0,
        "ink {ink:?}, not {dim:?}"
    );
    assert!(dim != visuals.text_color, "the theme dims disabled text");
    crate::theme::set_visuals(crate::theme::Visuals::dark());
}
