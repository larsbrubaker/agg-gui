//! The decode budgets: the most memory one decoded picture, and all of one animation's frames,
//! may take, checked against the dimensions a file declares before any pixel is decoded.
//!
//! A picture file's header says how big it is, and a few bytes can claim a huge one: a 35-byte
//! GIF can claim a 12000×12000 screen (576 MB of RGBA), a PNG of under a megabyte a
//! 22000×22000 grey picture (1.9 GB once widened to RGBA). Every decoder agg-gui runs on
//! bytes it is handed reads the dimensions first and refuses a picture whose RGBA would be over
//! [`MAX_DECODED_IMAGE_BYTES`]: [`crate::decode_image_bytes`], the markdown views' remote
//! images, and [`crate::image_sequence::ImageSequence::load_gif`] for a GIF's screen (each of its
//! frames is the whole screen). An SVG is drawn at its declared size scaled down to fit. The budget counts the picture that is kept; while one
//! is made, a grey picture's own pixels or an SVG's framebuffer sit beside it for a moment.
//!
//! An animation's frames together have the smaller [`MAX_ANIMATION_BYTES`]: `load_gif` keeps the
//! frames that fit it and drops the rest, but keeps the first frame even when it alone is over
//! the animation budget, so a big GIF still shows (as a still) rather than nothing.
//!
//! The picture budget is 512 MiB natively, the `image` crate's own default allocation limit: a
//! 100-megapixel camera picture (400 MB) fits, and the largest square is about 11 585 pixels on
//! a side. In the browser it is 256 MiB (8192×8192), as a wasm32 module's whole memory is at
//! most 4 GiB and the picture still has to reach the GPU.
//!
//! The animation budget is 128 MiB natively and 64 MiB in the browser: every kept frame is the
//! whole screen and stays in memory while the animation plays, so a 300-frame 1920×1080 screen
//! recording keeps 16 frames (8 on wasm32) instead of holding half a gigabyte.

/// The most RGBA bytes one decoded picture may take; see the module header.
pub const MAX_DECODED_IMAGE_BYTES: u64 = if cfg!(target_arch = "wasm32") {
    256 * 1024 * 1024
} else {
    512 * 1024 * 1024
};

/// The most RGBA bytes all of one animation's frames together may take (its first frame is
/// kept even when it alone is over this, if it fits [`MAX_DECODED_IMAGE_BYTES`]); see the module
/// header.
pub const MAX_ANIMATION_BYTES: u64 = if cfg!(target_arch = "wasm32") {
    64 * 1024 * 1024
} else {
    128 * 1024 * 1024
};

// One frame that fits the picture budget may be over the animation budget, never the reverse.
const _: () = assert!(MAX_ANIMATION_BYTES < MAX_DECODED_IMAGE_BYTES);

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
