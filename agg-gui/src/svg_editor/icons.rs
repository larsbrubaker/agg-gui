//! MatterCAD static-data/Icons artwork (see icons/LICENSE), with local
//! rectangle and ellipse primitives. Embed the assets for native and web.
use super::*;
use crate::Size;
use std::{cell::RefCell, sync::Arc};

pub(super) fn icon(name: &str) -> (&'static str, impl Fn(&mut dyn DrawCtx, Size, Color)) {
    let (tip, svg): (&str, &[u8]) = match name {
        "Select" => (
            "Select and move points, handles or contours",
            include_bytes!("icons/partSelect.svg"),
        ),
        "Pen" => (
            "Pen — click for a corner, drag for a curve",
            include_bytes!("icons/edit.svg"),
        ),
        "Rectangle" => ("Draw a rectangle", include_bytes!("icons/rectangle.svg")),
        "Ellipse" => ("Draw an ellipse", include_bytes!("icons/ellipse.svg")),
        "Sharp" => (
            "Sharp corner — retract both handles",
            include_bytes!("icons/path_sharp.svg"),
        ),
        "Matched" => (
            "Matched — opposite handles with equal lengths",
            include_bytes!("icons/path_matched.svg"),
        ),
        "Aligned" => (
            "Aligned — opposite handles with independent lengths",
            include_bytes!("icons/path_aligned.svg"),
        ),
        "Free" => (
            "Free — move each handle independently",
            include_bytes!("icons/path_free.svg"),
        ),
        "Mirror Left/Right" => (
            "Mirror left/right — keep the selected side",
            include_bytes!("icons/mirror_32x32.svg"),
        ),
        "Mirror Top/Bottom" => (
            "Mirror top/bottom — keep the selected side",
            include_bytes!("icons/mirror_top_bottom_32x32.svg"),
        ),
        "Outline" => ("Toggle outline view", include_bytes!("icons/outline.svg")),
        "Fit curves" => (
            "Fit curves to selected samples or the whole drawing",
            include_bytes!("icons/fit.svg"),
        ),
        "Fit" => ("Fit drawing to canvas", include_bytes!("icons/home.svg")),
        "Undo" => ("Undo (Ctrl+Z)", include_bytes!("icons/undo.svg")),
        "Redo" => ("Redo (Ctrl+Y)", include_bytes!("icons/redo.svg")),
        "Paste SVG" => (
            "Paste SVG or path data (Ctrl+V)",
            include_bytes!("icons/paste.svg"),
        ),
        "Copy SVG" => (
            "Copy drawing as SVG (Ctrl+C)",
            include_bytes!("icons/copy.svg"),
        ),
        "Clear" => ("Clear drawing", include_bytes!("icons/remove.svg")),
        _ => unreachable!(),
    };
    // Rasterize the original fills and strokes once, then tint the alpha
    // mask for the current button state. Share the RGBA buffer across frames.
    const PIXELS: u32 = 40;
    let mask = crate::svg::render_svg_to_framebuffer_at_size(svg, PIXELS, PIXELS)
        .expect("embedded toolbar icon")
        .pixels_flipped();
    let cached = RefCell::new(None::<(Color, Arc<Vec<u8>>)>);
    (
        tip,
        move |ctx: &mut dyn DrawCtx, size: Size, color: Color| {
            let mut cache = cached.borrow_mut();
            if !cache.as_ref().is_some_and(|(c, _)| *c == color) {
                let c = color.to_rgba8();
                let rgba = mask
                    .chunks_exact(4)
                    .flat_map(|p| {
                        [
                            c.r,
                            c.g,
                            c.b,
                            ((p[3] as u16 * c.a as u16 + 127) / 255) as u8,
                        ]
                    })
                    .collect();
                *cache = Some((color, Arc::new(rgba)));
            }
            let (_, image) = cache.as_ref().unwrap();
            ctx.draw_image_rgba_arc(
                image,
                PIXELS,
                PIXELS,
                (size.width - 20.) / 2.,
                (size.height - 20.) / 2.,
                20.,
                20.,
            );
        },
    )
}
