//! The rich editor's image cache — a port of agg-sharp's `RichImageCache.cs`.
//!
//! Loads the images a rich document's image atoms point at, one load per url,
//! through the markdown viewer's own loading: the host's image provider (the
//! viewer's `with_image_provider` contract: RGBA8, top row first) and, for an
//! http(s) or `file://` url the provider does not supply, the viewer's remote
//! image loader (`markdown::image_loader`: this cache's own, else the
//! painting thread's override, else the process default; with none, or a
//! thread override of "no loader", the image does not load and no request is
//! made).  A
//! `file://` picture is offered to the loader exactly as `MarkdownView` offers
//! it, so a host reads local pictures off the frame; a file the loader cannot
//! read ends as the same failed load the viewer shows.  The edit widget hands
//! [`RichImageCache::loaded`] to its painter and layout style.
//!
//! Differences from C#, where a loaded image raised a callback that the
//! document view turned into a relayout on the UI thread:
//! - A fetch completes on a worker, so the cache keeps each url's load state
//!   behind a mutex and the widget polls it: [`RichImageCache::take_arrived`]
//!   hands back each url whose image has arrived since the last call, once,
//!   and the widget re-lays out the blocks showing it (C#'s `ImageLoaded`).
//! - [`RichImageCache::loading`] tells the widget to keep drawing while a
//!   fetch is in flight, so the arrival is noticed (agg-gui's `needs_draw`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use pulldown_cmark::{Event, Parser, Tag};

use super::block_painter::RichImage;
use super::inline::InlineAtom;
use crate::widgets::markdown::image_loader::{load_remote_image, RemoteImageLoader};
use crate::widgets::markdown::{is_fetchable_url, ImagePixels, ImageState};

/// Whether `url` is one the remote image loader is offered: http(s) or a
/// `file://` picture.
fn is_loader_url(url: &str) -> bool {
    url.starts_with("file://")
        || (is_fetchable_url(url) && (url.starts_with("http://") || url.starts_with("https://")))
}

/// Supplies an image's RGBA8 pixels (top row first) and size, or `None`.
pub type RichImageProvider = Box<dyn Fn(&str) -> Option<(Vec<u8>, u32, u32)>>;

/// Maps an image's url as written in the markdown to what the loader fetches.
pub type RichResolveUrl = Box<dyn Fn(&str) -> String>;

struct Load {
    state: Arc<Mutex<ImageState>>,
    /// Whether the arrival has been handed to the widget.
    reported: bool,
}

/// The rich editor's image cache (C#'s `RichImageCache`).
#[derive(Default)]
pub struct RichImageCache {
    url_by_markdown: RefCell<HashMap<String, String>>,
    loads: RefCell<HashMap<String, Load>>,
    provider: Option<RichImageProvider>,
    resolve_url: Option<RichResolveUrl>,
    /// Fetches http(s) and `file://` images; `None` uses the painting thread's
    /// loader or the process default
    /// (`markdown::remote_image_loader_on_this_thread`), and with neither such
    /// an image does not load.
    remote_loader: Option<Arc<dyn RemoteImageLoader>>,
}

impl RichImageCache {
    /// An empty cache with no provider: only http(s) and `file://` images load, and
    /// only through an installed loader.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets where images come from (the viewer's image provider contract).
    pub fn set_provider(&mut self, provider: Option<RichImageProvider>) {
        self.provider = provider;
    }

    /// Sets how an image's markdown url maps to what the loader fetches (a
    /// relative path to a file or an asset url); C#'s `ResolveUrl`.
    pub fn set_resolve_url(&mut self, resolve: Option<RichResolveUrl>) {
        self.resolve_url = resolve;
    }

    /// Sets the loader that fetches http(s) and `file://` images (the viewer's
    /// `with_remote_image_loader`); `None` uses the painting thread's loader
    /// (`markdown::set_remote_image_loader_on_this_thread`, whose own `None`
    /// means no loads on that thread), else the process default.
    pub fn set_remote_image_loader(&mut self, loader: Option<Arc<dyn RemoteImageLoader>>) {
        self.remote_loader = loader;
    }

    /// Forgets what came of loading `url` (as the markdown writes it), so the
    /// next [`Self::loaded`] asks for it again; an answer still on its way to
    /// the old load is dropped.
    pub fn forget(&mut self, url: &str) {
        self.loads.borrow_mut().remove(url);
    }

    /// The image atom's url, read with the markdown parser so titles, angle
    /// brackets and escapes come out as the viewer reads them.
    pub fn url_of(&self, atom: &InlineAtom) -> String {
        if let Some(url) = self.url_by_markdown.borrow().get(&atom.raw_markdown) {
            return url.clone();
        }
        let url = Parser::new(&atom.raw_markdown)
            .find_map(|event| match event {
                Event::Start(Tag::Image { dest_url, .. }) => Some(dest_url.to_string()),
                _ => None,
            })
            .unwrap_or_default();
        self.url_by_markdown
            .borrow_mut()
            .insert(atom.raw_markdown.clone(), url.clone());
        url
    }

    /// The atom's image once it has loaded, or `None` while it is loading (or
    /// has no loader or url).  The first call for a url starts its load.
    pub fn loaded(&self, atom: &InlineAtom) -> Option<RichImage> {
        self.loaded_with_density(atom).map(|(image, _)| image)
    }

    /// [`Self::loaded`] with the image's pixel density (`crate::image_density`:
    /// image pixels per logical point, 1 for a picture that says none), which
    /// the layout divides its size by.
    pub fn loaded_with_density(&self, atom: &InlineAtom) -> Option<(RichImage, u32)> {
        let url = self.url_of(atom);
        if url.trim().is_empty() {
            return None;
        }

        let mut loads = self.loads.borrow_mut();
        let load = loads.entry(url.clone()).or_insert_with(|| self.start(&url));
        let state = load.state.lock().ok()?;
        match &*state {
            ImageState::Ready { image, .. } if image.width > 0 && image.height > 0 => Some((
                RichImage {
                    data: Arc::clone(&image.data),
                    width: image.width,
                    height: image.height,
                },
                image.density,
            )),
            _ => None,
        }
    }

    fn start(&self, url: &str) -> Load {
        let resolved = self
            .resolve_url
            .as_ref()
            .map_or_else(|| url.to_string(), |resolve| resolve(url));
        let provided = self.provider.as_ref().and_then(|p| p(&resolved));
        let (state, reported) = match provided {
            // In at once: the layout asking for it sizes it, so there is nothing to report.
            Some((data, width, height)) => (
                ImageState::Ready {
                    image: ImagePixels {
                        data: Arc::new(data),
                        width,
                        height,
                        sequence: None,
                        density: 1,
                    },
                    seen: true,
                },
                true,
            ),
            // `file://` goes to the loader like an http(s) url (the viewer's rule,
            // `MarkdownView::file_url_has_loader`); with no loader installed
            // `load_remote_image` below leaves it failed and nothing is asked.
            None if is_loader_url(&resolved) => (ImageState::Loading, false),
            None => (ImageState::Failed, true),
        };
        let state = Arc::new(Mutex::new(state));
        let mut reported = reported;
        if !reported && !load_remote_image(self.remote_loader.clone(), resolved, Arc::clone(&state))
        {
            // No loader: nothing is fetched, and nothing will arrive.
            if let Ok(mut s) = state.lock() {
                *s = ImageState::Failed;
            }
            reported = true;
        }
        Load { state, reported }
    }

    /// Whether a fetch is still in flight, or has arrived unreported.
    pub fn loading(&self) -> bool {
        self.loads.borrow().values().any(|load| {
            !load.reported
                && load
                    .state
                    .lock()
                    .is_ok_and(|s| !matches!(*s, ImageState::Failed))
        })
    }

    /// The urls whose images arrived since the last call, each once: the
    /// widget re-lays out the blocks showing them.
    pub fn take_arrived(&self) -> Vec<String> {
        let mut arrived = Vec::new();
        for (url, load) in self.loads.borrow_mut().iter_mut() {
            if load.reported {
                continue;
            }
            let Ok(state) = load.state.lock() else {
                continue;
            };
            match &*state {
                ImageState::Ready { .. } => {
                    load.reported = true;
                    arrived.push(url.clone());
                }
                ImageState::Failed => load.reported = true,
                _ => {}
            }
        }
        arrived.sort();
        arrived
    }
}
