//! The decode budget: the most memory one decoded picture may take, checked against the
//! dimensions a file declares before any pixel is decoded.
//!
//! A picture file's header says how big it is, and a few bytes can claim a huge one: a 35-byte
//! GIF can claim a 12000×12000 screen (576 MB of RGBA), a PNG of under a megabyte a
//! 22000×22000 grey picture (1.9 GB once widened to RGBA). Every decoder agg-gui runs on
//! bytes it is handed reads the dimensions first and refuses a picture whose RGBA would be over
//! [`MAX_DECODED_IMAGE_BYTES`]: [`crate::decode_image_bytes`], the markdown views' remote
//! images, and [`crate::image_sequence::ImageSequence::load_gif`], whose frames together stay
//! within it (it keeps the frames that fit and drops the rest). An SVG is drawn at its declared
//! size scaled down to fit. The budget counts the picture that is kept; while one is made, a
//! grey picture's own pixels or an SVG's framebuffer sit beside it for a moment.
//!
//! The budget is 512 MiB natively, the `image` crate's own default allocation limit: a
//! 100-megapixel camera picture (400 MB) fits, and the largest square is about 11 585 pixels on
//! a side. In the browser it is 256 MiB (8192×8192), as a wasm32 module's whole memory is at
//! most 4 GiB and the picture still has to reach the GPU.

/// The most RGBA bytes one decoded picture (or all of an animation's frames) may take; see the
/// module header.
pub const MAX_DECODED_IMAGE_BYTES: u64 = if cfg!(target_arch = "wasm32") {
    256 * 1024 * 1024
} else {
    512 * 1024 * 1024
};

/// The bytes a `width`×`height` RGBA8 picture takes, without overflow.
pub fn rgba_bytes(width: u32, height: u32) -> u64 {
    u64::from(width) * u64::from(height) * 4
}

/// Whether a `width`×`height` picture's RGBA fits [`MAX_DECODED_IMAGE_BYTES`].
pub fn fits_decode_budget(width: u32, height: u32) -> bool {
    rgba_bytes(width, height) <= MAX_DECODED_IMAGE_BYTES
}

/// The `image` crate's limits for a decode within `budget` bytes, so a decoder that allocates
/// more than the dimensions suggest (a GIF frame's working buffer) is refused too.
pub(crate) fn decode_limits(budget: u64) -> image::io::Limits {
    let mut limits = image::io::Limits::default();
    limits.max_alloc = Some(budget);
    limits
}
