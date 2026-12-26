//! Remote image loading for `MarkdownView` and the rich editor's image cache.
//!
//! **The host fetches.** `MarkdownView` never opens a connection by itself:
//! a remote image (`![alt](https://…)`) loads through a host-supplied
//! [`RemoteImageLoader`]: the view's own
//! ([`super::MarkdownView::with_remote_image_loader`]), else the painting
//! thread's ([`set_remote_image_loader_on_this_thread`]), else the
//! process-wide default ([`set_default_remote_image_loader`]). With none
//! installed (or a thread override of "no loader") the
//! image stays an alt-text placeholder (behind the view's placeholder icon,
//! when it has one) and no request is made, so tests and offline hosts never
//! touch the network. This mirrors MatterCAD's `ImageLinkSimpleX`, which
//! fetches through the app's `WebCache`, not by itself.
//! A view with nothing to load pictures with also copies an image as its
//! description, not its address, so nothing it is pasted into loads it either.
//! The thread's loader exists so UI threads running side by side in one
//! process (headless tests, one App each) never serve each other's views.
//! [`HttpRemoteImageLoader`] is agg-gui's own fetcher
//! ([`crate::http_fetch::fetch_bytes`]: pure-Rust TLS on native, the
//! browser's fetch on wasm), opt-in in one line.
//!
//! A `file://` picture is offered to an installed loader too (the same one an
//! http(s) picture would use), so a host can read local pictures off the frame; with no
//! loader it stays a placeholder. [`super::MarkdownView::with_image_url_resolver`]
//! turns an image's source url into the url that loads (agg-sharp's
//! `ResolveImageSource`), e.g. a relative path against a content folder.
//!
//! A loader gets the url and a [`RemoteImageDone`], which it completes from
//! any thread with the image's bytes (decoded here: PNG/JPEG/…, SVG, and an
//! animated GIF as an image sequence; a PNG's pixel density, read by
//! `crate::image_density`, comes along), decoded pixels (with the density
//! the host read, `deliver_rgba_at_density`), or a sequence. The
//! completion stores the image and wakes the queue of the UI thread that
//! started the load ([`crate::ui_thread::current_queue`], captured up front),
//! not whatever queue a worker would post to, so that thread redraws.
//! [`remote_images_in_flight`] counts the loads started and not yet completed,
//! across the process; [`remote_images_in_flight_on_this_thread`] counts only
//! those that will wake the calling thread's queue, for a test harness waiting
//! for its own App's images while other tests load theirs (a thread bound
//! with [`crate::ui_thread::mark_current_thread_as_ui_thread_with_own_queue`]
//! counts only its own loads).
//!
//! A loader that passes its loads on to another hears how each came out with
//! [`RemoteImageDone::on_finished`], which hands it the picture too: a [`LoadedImage`] any later
//! load is answered with ([`RemoteImageDone::deliver_loaded`]), so views built again, or several
//! showing one picture, share one request.
//!
//! [`decode_image_bytes`] is the same decoder for a host that keeps pictures it decoded itself
//! and serves them to views through an image provider.

use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use crate::framebuffer::unpremultiply_rgba_inplace;
use crate::image_sequence::ImageSequence;

use super::{is_fetchable_url, ImageEntry, ImagePixels, ImageState};

/// Fetches remote images for markdown views on the host's behalf. A `file://`
/// url reaches it too (when it is installed), so a host can read local pictures.
///
/// `load` must not block: start the request and return, then complete `done`
/// (from any thread) when the bytes arrive. Dropping `done` uncompleted
/// counts as a failed load, so the view shows its placeholder.
pub trait RemoteImageLoader: Send + Sync {
    /// Start loading `url`; complete `done` with the result.
    fn load(&self, url: &str, done: RemoteImageDone);

    /// Whether this loader ever brings a picture. One that refuses them all
    /// says `false`: a view that uses it copies its pictures as their
    /// descriptions, without their addresses, as a view with no loader does.
    /// That goes for copied text: the picture's right-click menu still copies
    /// the address when asked to ("Copy Image URL", and "Copy Image", which has
    /// no picture to copy). It is asked at each copy, so the answer can change.
    fn loads_pictures(&self) -> bool {
        true
    }
}

/// The completion of one remote image load (see [`RemoteImageLoader`]).
///
/// Completing it stores the image (or the failure) and wakes the UI thread
/// that started the load, which redraws. Each method consumes it, so a load
/// completes once.
pub struct RemoteImageDone {
    state: Arc<Mutex<ImageState>>,
    ui_queue: crate::ui_thread::UiQueue,
    completed: bool,
    /// Told how the load came out ([`Self::on_finished`]).
    listeners: Vec<FinishedListener>,
}

/// Hears how a load came out: its picture, or `None` when it failed.
type FinishedListener = Box<dyn FnOnce(Option<LoadedImage>) + Send>;

/// A picture that has loaded, an animated one with all its frames, as
/// [`RemoteImageDone::on_finished`] hands it to a host and
/// [`RemoteImageDone::deliver_loaded`] takes it. Cloning shares the pixels.
#[derive(Clone)]
pub struct LoadedImage(ImagePixels);

/// Loads started and not yet completed, process-wide.
static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);

/// The loader views without their own use ([`set_default_remote_image_loader`]).
static DEFAULT_LOADER: RwLock<Option<Arc<dyn RemoteImageLoader>>> = RwLock::new(None);

thread_local! {
    /// This thread's override of [`DEFAULT_LOADER`]: `None` follows the
    /// process default; `Some(None)` loads nothing on this thread.
    static THREAD_LOADER: RefCell<Option<Option<Arc<dyn RemoteImageLoader>>>> =
        const { RefCell::new(None) };
}

/// Remote image loads started and not yet completed, across the process.
/// With several UI threads in one process (parallel headless tests) this
/// includes every thread's loads; a harness waiting for its own App's images
/// uses [`remote_images_in_flight_on_this_thread`].
pub fn remote_images_in_flight() -> usize {
    IN_FLIGHT.load(Ordering::SeqCst)
}

/// Remote image loads started on threads that use the calling thread's UI
/// queue ([`crate::ui_thread::current_queue`]) and not yet completed: the
/// loads whose arrival wakes this thread. A load counts here from the moment
/// it starts until it is completed from any thread or its [`RemoteImageDone`]
/// is dropped. Loads started by other UI threads, each bound to a queue of its
/// own, are not counted, so a test harness waits for this to reach zero
/// before checking its own App's pixels.
///
/// The main queue's count is shared: an unbound thread's loads count on the
/// main queue, so every unbound thread sees them all, and so does the UI
/// thread that owns (adopted) the main queue, together with any loads a
/// previous owner left in flight. A thread bound with
/// [`crate::ui_thread::mark_current_thread_as_ui_thread_with_own_queue`] never
/// owns the main queue, so its count is its own loads only.
pub fn remote_images_in_flight_on_this_thread() -> usize {
    crate::ui_thread::current_queue().remote_images_in_flight()
}

/// Install a remote image loader for the views painted on the calling thread
/// only, taking precedence over the process default
/// ([`set_default_remote_image_loader`]); a view's own loader still comes
/// first. `None` makes this thread load no remote images whatever the process
/// default is. [`clear_remote_image_loader_on_this_thread`] returns the thread
/// to the process default. For hosts running several Apps on threads of their
/// own in one process (parallel headless tests), whose loaders must not serve
/// each other's views.
pub fn set_remote_image_loader_on_this_thread(loader: Option<Arc<dyn RemoteImageLoader>>) {
    THREAD_LOADER.with(|slot| *slot.borrow_mut() = Some(loader));
}

/// Remove the calling thread's override
/// ([`set_remote_image_loader_on_this_thread`]): its views use the process
/// default again.
pub fn clear_remote_image_loader_on_this_thread() {
    THREAD_LOADER.with(|slot| *slot.borrow_mut() = None);
}

/// The loader a view painted on the calling thread uses when it has none of
/// its own: this thread's override, else the process default.
pub fn remote_image_loader_on_this_thread() -> Option<Arc<dyn RemoteImageLoader>> {
    // While thread-locals are torn down the override is gone: the process
    // default applies.
    match THREAD_LOADER.try_with(|slot| slot.borrow().clone()) {
        Ok(Some(thread_loader)) => thread_loader,
        _ => default_remote_image_loader(),
    }
}

/// Install (or with `None`, remove) the process-wide remote image loader,
/// used by every `MarkdownView` and rich editor image cache that has no
/// loader of its own, on every thread without an override
/// ([`set_remote_image_loader_on_this_thread`]). None is installed by
/// default: remote images do not load.
pub fn set_default_remote_image_loader(loader: Option<Arc<dyn RemoteImageLoader>>) {
    if let Ok(mut slot) = DEFAULT_LOADER.write() {
        *slot = loader;
    }
}

/// The process-wide remote image loader, if one is installed.
pub fn default_remote_image_loader() -> Option<Arc<dyn RemoteImageLoader>> {
    DEFAULT_LOADER.read().ok().and_then(|slot| slot.clone())
}

impl RemoteImageDone {
    /// Complete with the image file's bytes, decoded here (on the calling
    /// thread); bytes that do not decode fail the load.
    pub fn deliver_bytes(self, bytes: &[u8]) {
        let next = decode_image(bytes)
            .map(|image| ImageState::Ready { image, seen: false })
            .unwrap_or(ImageState::Failed);
        self.finish(next);
    }

    /// Complete with decoded RGBA8 pixels, top row first, `width × height`,
    /// laid out one pixel per logical point.
    pub fn deliver_rgba(self, data: Vec<u8>, width: u32, height: u32) {
        self.deliver_rgba_at_density(data, width, height, 1);
    }

    /// Complete with decoded RGBA8 pixels, top row first, `width × height`,
    /// that spend `density` pixels on a logical point (clamped to
    /// 1..=[`crate::image_density::MAX_IMAGE_DENSITY`]): a host that decodes
    /// a picture itself passes on what [`crate::image_pixel_density`] read
    /// from its bytes, so the view lays it out at its intended size.
    pub fn deliver_rgba_at_density(self, data: Vec<u8>, width: u32, height: u32, density: u32) {
        let next = if width > 0 && height > 0 && data.len() == width as usize * height as usize * 4
        {
            ImageState::Ready {
                image: ImagePixels {
                    data: Arc::new(data),
                    width,
                    height,
                    sequence: None,
                    density: density.clamp(1, crate::image_density::MAX_IMAGE_DENSITY),
                },
                seen: false,
            }
        } else {
            ImageState::Failed
        };
        self.finish(next);
    }

    /// Complete with an image sequence; one with several frames animates.
    pub fn deliver_sequence(self, sequence: ImageSequence) {
        let next = super::animated_image::pixels_of_sequence(sequence)
            .map(|image| ImageState::Ready { image, seen: false })
            .unwrap_or(ImageState::Failed);
        self.finish(next);
    }

    /// Complete with a picture an earlier load brought ([`Self::on_finished`]).
    pub fn deliver_loaded(self, image: &LoadedImage) {
        self.finish(ImageState::Ready {
            image: image.0.clone(),
            seen: false,
        });
    }

    /// Has `finished` told how this load comes out, once: the picture, or `None`
    /// when it fails, or is dropped uncompleted. It is called on the thread that
    /// completes the load, before the load counts as completed.
    pub fn on_finished(
        mut self,
        finished: impl FnOnce(Option<LoadedImage>) + Send + 'static,
    ) -> Self {
        self.listeners.push(Box::new(finished));
        self
    }

    /// Complete as failed: the view shows the image's placeholder.
    pub fn fail(self) {
        self.finish(ImageState::Failed);
    }

    fn finish(mut self, next: ImageState) {
        self.store(next);
    }

    fn store(&mut self, next: ImageState) {
        if self.completed {
            return;
        }
        self.completed = true;
        let loaded = match &next {
            ImageState::Ready { image, .. } => Some(LoadedImage(image.clone())),
            _ => None,
        };
        if let Ok(mut state) = self.state.lock() {
            *state = next;
        }
        for finished in self.listeners.drain(..) {
            finished(loaded.clone());
        }
        // Bump the async-state epoch so retained backbuffers
        // (Window FBOs, in-process bitmap caches) re-rasterise on
        // the next frame.  Without this, the freshly-decoded image's
        // dimensions land in the markdown's next layout but the
        // parent Window's cached FBO keeps compositing the previous
        // frame's placeholder rendering — the SVG-badge "wrong
        // scale until first re-draw" bug.
        self.ui_queue.signal_async_state_change();
        // Settled only after the wakeup: a harness that waits for its count
        // to reach zero and then runs a frame must find the epoch already
        // bumped, or that frame could reuse the placeholder rendering.
        IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
        self.ui_queue.remote_image_settled();
    }
}

impl Drop for RemoteImageDone {
    fn drop(&mut self) {
        // A loader that gave up without completing: a failed load.
        self.store(ImageState::Failed);
    }
}

/// agg-gui's own HTTP(S) image fetcher ([`crate::http_fetch::fetch_bytes`]).
/// Install it to have remote markdown images fetched directly, e.g.
/// `set_default_remote_image_loader(Some(Arc::new(HttpRemoteImageLoader)))`.
#[derive(Clone, Copy, Debug, Default)]
pub struct HttpRemoteImageLoader;

impl RemoteImageLoader for HttpRemoteImageLoader {
    fn load(&self, url: &str, done: RemoteImageDone) {
        crate::http_fetch::fetch_bytes(url.to_string(), move |result| match result {
            Ok(bytes) => done.deliver_bytes(&bytes),
            Err(_) => done.fail(),
        });
    }
}

impl super::MarkdownView {
    /// Whether an image is still loading or has arrived unseen, so the view
    /// must draw again (part of [`Widget::needs_draw`](crate::Widget::needs_draw)).
    pub(super) fn images_need_draw(&self) -> bool {
        self.image_cache.iter().any(|entry| {
            entry
                .state
                .lock()
                .map(|state| {
                    matches!(
                        *state,
                        ImageState::Loading | ImageState::Ready { seen: false, .. }
                    )
                })
                .unwrap_or(false)
        })
    }

    /// Fetch this view's remote images through `loader` (instead of the
    /// thread's or the process default, [`set_remote_image_loader_on_this_thread`],
    /// [`set_default_remote_image_loader`]). A host routes
    /// them through its own cache and network policy this way, as MatterCAD's
    /// `ImageLinkSimpleX` goes through its `WebCache`.
    pub fn with_remote_image_loader(mut self, loader: Arc<dyn RemoteImageLoader>) -> Self {
        self.remote_image_loader = Some(loader);
        self
    }

    /// Return the cache index for `url`, loading it via the provider if not yet cached.
    pub(super) fn get_or_load_image(&mut self, url: &str) -> usize {
        // Check if already cached.
        if let Some(idx) = self.image_cache.iter().position(|e| e.url == url) {
            return idx;
        }

        let load_url = self.resolve_image_url(url);
        let state = Arc::new(Mutex::new(self.first_image_state(&load_url)));

        let idx = self.image_cache.len();
        self.image_cache.push(ImageEntry {
            url: url.to_string(),
            load_url,
            state,
            animation: Default::default(),
        });
        idx
    }

    /// The state an image starts in: its pixels when a provider has them,
    /// else waiting for its first paint to ask the loader.
    fn first_image_state(&self, load_url: &str) -> ImageState {
        if let Some(image) = self.provided_sequence(load_url) {
            ImageState::Ready { image, seen: false }
        } else if let Some((data, width, height)) =
            self.image_provider.as_ref().and_then(|p| p(load_url))
        {
            ImageState::Ready {
                image: ImagePixels {
                    data: Arc::new(data),
                    width,
                    height,
                    sequence: None,
                    density: 1,
                },
                seen: false,
            }
        } else if is_fetchable_url(load_url) || self.file_url_has_loader(load_url) {
            ImageState::RemotePending
        } else {
            ImageState::Failed
        }
    }

    /// Forget what came of loading the image the markdown writes as `url` and
    /// ask for it again when it is next painted; the other images keep theirs.
    /// A failed load is otherwise final, so a host whose loader refused a
    /// picture (one the user had not clicked yet) calls this once it would
    /// answer. An answer still on its way to the old load is dropped. Does
    /// nothing for a url the view does not show.
    pub fn reload_image(&mut self, url: &str) {
        let Some(idx) = self.image_cache.iter().position(|e| e.url == url) else {
            return;
        };
        let state = self.first_image_state(&self.image_cache[idx].load_url);
        let entry = &mut self.image_cache[idx];
        entry.state = Arc::new(Mutex::new(state));
        entry.animation = Default::default();
        crate::animation::request_layout();
    }

    /// Whether this view loads pictures: it has an image or sequence provider,
    /// its loader (its own, else this thread's, else the process default)
    /// loads any ([`RemoteImageLoader::loads_pictures`]), or it shows a
    /// picture already loaded. A view that does not copies the pictures in a
    /// selection as their descriptions.
    pub(super) fn loads_pictures(&self) -> bool {
        self.image_provider.is_some()
            || self.sequence_provider.is_some()
            || self
                .remote_image_loader
                .clone()
                .or_else(remote_image_loader_on_this_thread)
                .is_some_and(|loader| loader.loads_pictures())
            || self.images_ready() > 0
    }

    /// How many of this view's images have their pixels.
    pub(crate) fn images_ready(&self) -> usize {
        self.image_cache
            .iter()
            .filter(|entry| {
                entry
                    .state
                    .lock()
                    .is_ok_and(|state| matches!(*state, ImageState::Ready { .. }))
            })
            .count()
    }

    /// Resolve every image's source url through `resolver` before it loads
    /// (agg-sharp's `MarkdownWidget.ResolveImageSource`, which
    /// `ImageLinkSimpleX` asks before retrieving a picture), e.g. a relative
    /// path made absolute against a content folder. The resolved url is what
    /// the image providers, the loader and the sequence provider are handed;
    /// the markdown's own url still names the image for clicks, copying
    /// and [`MarkdownView::is_image_animating`]. With no resolver the url
    /// loads as written.
    pub fn with_image_url_resolver(mut self, resolver: impl Fn(&str) -> String + 'static) -> Self {
        self.image_url_resolver = Some(Box::new(resolver));
        self
    }

    /// The url `url` loads from: the resolver's answer, else `url` itself.
    pub(super) fn resolve_image_url(&self, url: &str) -> String {
        match &self.image_url_resolver {
            Some(resolver) if !url.trim().is_empty() => resolver(url),
            _ => url.to_string(),
        }
    }

    /// Whether `url` is a `file://` picture and a loader (the view's, this
    /// thread's or the process default) is installed to read it. Without one a local picture
    /// stays failed, so no host is asked to open files it never offered.
    pub(super) fn file_url_has_loader(&self, url: &str) -> bool {
        url.starts_with("file://")
            && (self.remote_image_loader.is_some()
                || remote_image_loader_on_this_thread().is_some())
    }

    /// Replace (or with `None`, remove) this view's own remote image loader.
    pub fn set_remote_image_loader(&mut self, loader: Option<Arc<dyn RemoteImageLoader>>) {
        self.remote_image_loader = loader;
    }

    /// How many of this view's remote images are loading (requested from a
    /// loader and not yet delivered).
    pub fn remote_images_in_flight(&self) -> usize {
        self.image_cache
            .iter()
            .filter(|entry| {
                entry
                    .state
                    .lock()
                    .is_ok_and(|state| matches!(*state, ImageState::Loading))
            })
            .count()
    }
}

/// Start loading `url` into `state` through `loader` (else this thread's
/// loader or the process default, [`remote_image_loader_on_this_thread`]), or,
/// with none, leave it as it is and return `false` (no request is made).
///
/// Called on the painting UI thread: the completion may run on an unbound
/// worker, whose own `current_queue()` is the process's main queue — the
/// wrong thread for an App on a UI thread bound to a queue of its own — so
/// the queue is captured here, and the load counts against it until it
/// completes. Unbound callers capture the main queue.
pub(crate) fn load_remote_image(
    loader: Option<Arc<dyn RemoteImageLoader>>,
    url: String,
    state: Arc<Mutex<ImageState>>,
) -> bool {
    let Some(loader) = loader.or_else(remote_image_loader_on_this_thread) else {
        return false;
    };
    if let Ok(mut s) = state.lock() {
        *s = ImageState::Loading;
    }
    IN_FLIGHT.fetch_add(1, Ordering::SeqCst);
    let ui_queue = crate::ui_thread::current_queue();
    // Counted before the loader runs: it may complete at once.
    ui_queue.remote_image_started();
    let done = RemoteImageDone {
        state,
        ui_queue,
        completed: false,
        listeners: Vec::new(),
    };
    loader.load(&url, done);
    true
}

/// A picture decoded by [`decode_image_bytes`]: RGBA8 pixels (straight alpha), top row first,
/// `width × height`, and the pixel density its file declares (image pixels per logical point,
/// 1 when it declares none; `crate::image_density`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedImage {
    /// The pixels, `width * height * 4` bytes.
    pub rgba: Vec<u8>,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Image pixels per logical point.
    pub density: u32,
}

/// Decode a picture file's bytes as [`RemoteImageDone::deliver_bytes`] does (PNG, JPEG, GIF,
/// WebP, BMP, ICO and SVG), for a host that keeps decoded pictures itself and hands them to
/// views through an image provider (`MarkdownView::with_image_provider`, the rich editor's
/// `set_image_provider`), so a view built again has its pictures at its first layout. An
/// animated GIF gives its first frame, and only that frame is decoded. `None` when the bytes
/// are not a picture, or when it is bigger than [`crate::MAX_DECODED_IMAGE_BYTES`] allows
/// (`crate::image_budget`).
pub fn decode_image_bytes(bytes: &[u8]) -> Option<DecodedImage> {
    let image = decode_image_frames(bytes, false)?;
    Some(DecodedImage {
        rgba: Arc::try_unwrap(image.data).unwrap_or_else(|shared| (*shared).clone()),
        width: image.width,
        height: image.height,
        density: image.density,
    })
}

fn decode_image(bytes: &[u8]) -> Option<ImagePixels> {
    decode_image_frames(bytes, true)
}

/// Decode `bytes`; `all_frames` keeps an animated GIF's frames (as many as the animation budget
/// holds), otherwise only its first frame is decoded.
fn decode_image_frames(bytes: &[u8], all_frames: bool) -> Option<ImagePixels> {
    if looks_like_svg(bytes) {
        return decode_svg_within(bytes, crate::MAX_DECODED_IMAGE_BYTES);
    }
    // An animated GIF keeps its frames (`ImageSequence::load_gif`, C#'s
    // `ImageIO.LoadImageData(Stream, ImageSequence)`); a one-frame GIF
    // comes back as a plain still.
    if all_frames && ImageSequence::is_gif(bytes) {
        if let Some(sequence) = ImageSequence::load_gif(bytes) {
            return super::animated_image::pixels_of_sequence(sequence);
        }
    }

    let image = decode_raster_within(bytes, crate::MAX_DECODED_IMAGE_BYTES)?;
    let (width, height) = image.dimensions();
    Some(ImagePixels {
        data: Arc::new(image.into_raw()),
        width,
        height,
        sequence: None,
        density: crate::image_density::image_pixel_density(bytes),
    })
}

/// One raster picture (a GIF's first frame) as RGBA8 within `budget` bytes, refused before
/// decoding when the size its header declares is over it, whatever its colour type: a grey or
/// palette picture is decoded at one byte a pixel and widened to four here, so it is counted
/// at four.
fn decode_raster_within(bytes: &[u8], budget: u64) -> Option<image::RgbaImage> {
    let reader = image::io::Reader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let (width, height) = reader.into_dimensions().ok()?;
    if crate::image_budget::rgba_bytes(width, height) > budget {
        return None;
    }
    let mut reader = image::io::Reader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    reader.limits(crate::image_budget::decode_limits(budget));
    // `into_rgba8` keeps an RGBA picture's buffer instead of copying it.
    Some(reader.decode().ok()?.into_rgba8())
}

fn looks_like_svg(bytes: &[u8]) -> bool {
    let prefix_len = bytes.len().min(256);
    let prefix = std::str::from_utf8(&bytes[..prefix_len]).unwrap_or("");
    let trimmed = prefix.trim_start();
    trimmed.starts_with("<svg") || trimmed.starts_with("<?xml")
}

/// An SVG drawn at the size it declares, or smaller, keeping its shape, when that size is over
/// `budget` bytes of RGBA (an SVG can declare any size in a few bytes).
fn decode_svg_within(bytes: &[u8], budget: u64) -> Option<ImagePixels> {
    // The bytes come from the web or a user's document: their `<image>` hrefs read no file.
    let options = crate::svg::untrusted_svg_parse_options();
    let tree = crate::svg::parse_svg(bytes, &options).ok()?;
    let declared_w = f64::from(tree.size().width()).ceil().max(1.0);
    let declared_h = f64::from(tree.size().height()).ceil().max(1.0);
    let declared_bytes = declared_w * declared_h * 4.0;
    let scale = if declared_bytes > budget as f64 {
        (budget as f64 / declared_bytes).sqrt()
    } else {
        1.0
    };
    // Rounded down, so the drawn size stays within the budget.
    let width = (declared_w * scale).floor().clamp(1.0, f64::from(u32::MAX)) as u32;
    let height = (declared_h * scale).floor().clamp(1.0, f64::from(u32::MAX)) as u32;
    let fb = crate::svg::render_svg_tree_to_framebuffer_at_size(&tree, width, height).ok()?;
    let width = fb.width();
    let height = fb.height();
    let mut pixels = fb.pixels_flipped();
    unpremultiply_rgba_inplace(&mut pixels);
    Some(ImagePixels {
        data: Arc::new(pixels),
        width,
        height,
        sequence: None,
        density: 1,
    })
}

#[cfg(test)]
mod tests {
    use super::{decode_image, decode_raster_within, decode_svg_within};
    use crate::image_sequence::tests::gif_bytes;
    use crate::image_sequence::ImageSequence;

    #[test]
    fn a_fetched_png_keeps_the_density_its_file_says() {
        let rgba = [10u8, 20, 30, 255].repeat(8 * 4);
        let marked =
            crate::image_density::encode_png_rgba_at_density(&rgba, 8, 4, 2).expect("encodes");
        let image = decode_image(&marked).expect("decodes");
        assert_eq!((image.width, image.height, image.density), (8, 4, 2));
        let plain = crate::screenshot::encode_png_rgba(&rgba, 8, 4).expect("encodes");
        assert_eq!(decode_image(&plain).expect("decodes").density, 1);
    }

    #[test]
    fn rust_only_fetched_animated_gif_keeps_its_frames() {
        let bytes = gif_bytes(3, 2, &[([255, 0, 0, 255], 5), ([0, 255, 0, 255], 5)]);
        let image = decode_image(&bytes).expect("decodes");
        assert_eq!((image.width, image.height), (3, 2));
        assert_eq!(&image.data[..4], &[255, 0, 0, 255]);
        assert_eq!(image.sequence.expect("animated").num_frames(), 2);
    }

    #[test]
    fn rust_only_fetched_single_frame_gif_is_a_still() {
        let bytes = gif_bytes(3, 2, &[([0, 0, 255, 255], 5)]);
        let image = decode_image(&bytes).expect("decodes");
        assert!(image.sequence.is_none());
        assert_eq!(&image.data[..4], &[0, 0, 255, 255]);
    }

    /// `decode_image_bytes` returns one picture, so it decodes an animated GIF's first frame
    /// only: a GIF of 400 frames costs it what one frame costs, not what all 400 cost
    /// (`ImageSequence::load_gif` over the same bytes, timed beside it; its 400 screens of
    /// 250×250 are 100 MB, within the animation budget, so it keeps every frame).
    #[test]
    fn rust_only_decode_image_bytes_reads_a_gifs_first_frame_only() {
        let bytes = crate::image_sequence::tests::tiny_frames_on_a_big_screen(250, 250, 400);
        let started = std::time::Instant::now();
        let all = ImageSequence::load_gif(&bytes).expect("decodes");
        let every_frame = started.elapsed();
        assert_eq!(all.num_frames(), 400);
        drop(all);
        let started = std::time::Instant::now();
        let image = crate::decode_image_bytes(&bytes).expect("decodes");
        let first_frame = started.elapsed();
        assert_eq!((image.width, image.height), (250, 250));
        assert!(
            first_frame * 20 < every_frame,
            "the first frame took {first_frame:?}, all of them {every_frame:?}"
        );
        let coloured = gif_bytes(3, 2, &[([255, 0, 0, 255], 5), ([0, 255, 0, 255], 5)]);
        let first = crate::decode_image_bytes(&coloured).expect("decodes");
        assert_eq!(&first.rgba[..4], &[255, 0, 0, 255]);
        let bomb = crate::image_sequence::tests::tiny_frames_on_a_big_screen(12000, 12000, 1);
        assert!(crate::decode_image_bytes(&bomb).is_none());
    }

    /// A grey picture is decoded at one byte a pixel and then widened to four: its budget is
    /// counted at four, from the size its header declares, before anything is decoded.
    #[test]
    fn rust_only_a_grey_picture_is_counted_at_four_bytes_a_pixel() {
        use image::ImageEncoder;
        // 100×100 grey: 10 000 bytes decoded, 40 000 as RGBA.
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&[128u8; 100 * 100], 100, 100, image::ColorType::L8)
            .expect("encodes");
        let image = decode_raster_within(&png, 40_000).expect("fits");
        assert_eq!(image.dimensions(), (100, 100));
        assert!(decode_raster_within(&png, 39_999).is_none());
    }

    /// An SVG over the budget at the size it declares is drawn smaller, to fit.
    #[test]
    fn rust_only_an_svg_is_drawn_within_the_budget() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">
            <rect width="200" height="100" fill="#ff0000"/></svg>"##;
        let full = decode_svg_within(svg, 1 << 20).expect("draws");
        assert_eq!((full.width, full.height), (200, 100));
        let fitted = decode_svg_within(svg, 20_000).expect("draws");
        assert_eq!((fitted.width, fitted.height), (100, 50));
        assert_eq!(&fitted.data[..4], &[255, 0, 0, 255]);
        let huge = br#"<svg xmlns="http://www.w3.org/2000/svg" width="100000" height="50000"/>"#;
        let image = decode_svg_within(huge, 1 << 20).expect("draws");
        let bytes = crate::image_budget::rgba_bytes(image.width, image.height);
        assert!(bytes <= 1 << 20, "{}x{}", image.width, image.height);
        assert_eq!((image.width, image.height), (724, 362));
    }
}
