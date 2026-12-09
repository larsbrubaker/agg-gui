//! The public picture decoder and fetcher a host uses to keep its own decoded pictures
//! (`agg_gui::decode_image_bytes`, `agg_gui::fetch_bytes`; `widgets/markdown/image_loader.rs`
//! and `http_fetch.rs`). A host that serves pictures through an image provider decodes them
//! the same way a remote image loader's bytes are decoded, density included, and can fetch
//! bytes it then caches.

use agg_gui::{decode_image_bytes, encode_png_rgba_at_density, DecodedImage};

#[test]
fn a_png_decodes_with_its_pixels_and_density() {
    let rgba = [10u8, 20, 30, 255].repeat(6 * 4);
    let png = encode_png_rgba_at_density(&rgba, 6, 4, 2).expect("encodes");
    let DecodedImage {
        rgba: pixels,
        width,
        height,
        density,
    } = decode_image_bytes(&png).expect("decodes");
    assert_eq!((width, height, density), (6, 4, 2));
    assert_eq!(pixels.len(), 6 * 4 * 4);
    assert_eq!(&pixels[..4], &[10, 20, 30, 255]);
}

#[test]
fn an_svg_decodes() {
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="5">
        <rect width="8" height="5" fill="#ff00ff"/></svg>"##;
    let image = decode_image_bytes(svg).expect("decodes");
    assert_eq!((image.width, image.height, image.density), (8, 5, 1));
    assert_eq!(image.rgba.len(), 8 * 5 * 4);
    assert_eq!(&image.rgba[..4], &[255, 0, 255, 255]);
}

#[test]
fn bytes_that_are_not_a_picture_do_not_decode() {
    assert!(decode_image_bytes(b"not a picture").is_none());
    assert!(decode_image_bytes(b"").is_none());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_fetch_that_cannot_connect_reports_an_error() {
    use std::sync::mpsc;
    use std::time::Duration;
    // Port 9 (discard) on the loopback address: refused at once, no network involved.
    let (tx, rx) = mpsc::channel();
    agg_gui::fetch_bytes("http://127.0.0.1:9/x.png".to_owned(), move |result| {
        let _ = tx.send(result);
    });
    let result = rx
        .recv_timeout(Duration::from_secs(30))
        .expect("the fetch completes");
    assert!(result.is_err(), "{result:?}");
}

/// A solid magenta PNG, 4 × 4.
fn magenta_png() -> Vec<u8> {
    let rgba = [255u8, 0, 255, 255].repeat(16);
    encode_png_rgba_at_density(&rgba, 4, 4, 1).expect("encodes")
}

/// An 8 × 8 SVG whose only content is an `<image>` covering it, from `href`.
fn svg_with_image(href: &str) -> Vec<u8> {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"
               width="8" height="8">
             <image x="0" y="0" width="8" height="8" xlink:href="{href}"/>
           </svg>"#
    )
    .into_bytes()
}

fn magenta_pixels(image: &DecodedImage) -> usize {
    image
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] > 200 && p[1] < 60 && p[2] > 200 && p[3] > 200)
        .count()
}

#[test]
fn an_svg_from_elsewhere_reads_no_file_its_image_names() {
    // The decoder takes bytes from the web or a document: its `<image>` must not open a
    // local file (or a share, device or pipe the path names).
    let dir = std::env::temp_dir().join(format!("agg-gui-svg-href-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp folder");
    let png_path = dir.join("magenta.png");
    std::fs::write(&png_path, magenta_png()).expect("writes the png");
    let href = png_path.to_string_lossy().replace('\\', "/");
    let decoded = decode_image_bytes(&svg_with_image(&href));
    let file_url = decode_image_bytes(&svg_with_image(&format!("file:///{href}")));
    let _ = std::fs::remove_dir_all(&dir);
    let decoded = decoded.expect("the SVG itself still decodes");
    assert_eq!(
        magenta_pixels(&decoded),
        0,
        "the file's pixels are not drawn"
    );
    if let Some(file_url) = file_url {
        assert_eq!(magenta_pixels(&file_url), 0, "nor through a file url");
    }
}

#[test]
fn an_svg_data_url_image_still_draws() {
    use base64::Engine;
    let encoded = base64::engine::general_purpose::STANDARD.encode(magenta_png());
    let decoded = decode_image_bytes(&svg_with_image(&format!("data:image/png;base64,{encoded}")))
        .expect("decodes");
    assert!(magenta_pixels(&decoded) >= 32, "the embedded picture draws");
}
