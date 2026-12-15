//! Clipboard helpers shared by text widgets, rich Markdown copy and picture
//! paste.
//!
//! Native builds with the `clipboard` feature start on an **in-process
//! clipboard**: copy and paste work inside the program, and the user's real
//! clipboard is never read or overwritten. A windowed app calls
//! [`use_system_clipboard`] once at startup to switch to the system clipboard
//! (`arboard`); `agg-gui-shell`'s `run` does this for every app it hosts. So a
//! test binary that links the feature (often only through Cargo feature
//! unification) can copy freely without touching the developer's clipboard.
//! Without the feature there is no native clipboard at all.
//!
//! WASM builds use the in-process clipboard (`wasm_clipboard`) that
//! `web_adapter::install_keyboard_listeners` bridges to the browser's
//! `copy` / `cut` / `paste` events; a paste's text, HTML and picture arrive
//! through the `paste` event (`web_paste`), so in the browser [`get_text`],
//! [`get_html`] and [`get_image_rgba`] answer what the latest paste carried,
//! or this page's own latest copy when that came after it. Every copy is also
//! handed to the browser's asynchronous Clipboard API, so it reaches the
//! user's clipboard: text and HTML as themselves, a picture
//! ([`set_image_rgba`]) as `image/png`.
//!
//! [`simulate`] swaps in an in-process clipboard for the calling thread (C#
//! agg-sharp's `Clipboard.SetSystemClipboard(new SimulatedClipboard())`), so
//! a test can copy and paste text, HTML and pictures in isolation, and read
//! back what a copy wrote ([`get_text`], [`get_html`], [`get_image_rgba`]);
//! it takes precedence over both the in-process and the system clipboard.
//!
//! Rich text ([`set_rich_text`]) is plain text plus an HTML flavour: the
//! native system clipboard gets both (`arboard`'s HTML format, with the plain
//! text as its fallback), the browser's `copy` / `cut` events put both on the
//! page's clipboard (`text/plain` and `text/html`), and the in-process and
//! simulated clipboards keep both, so [`get_html`] reads the HTML back.
//!
//! `router.rs` decides between the in-process and the system clipboard;
//! `backend.rs` holds the per-build instance it runs on; `system_paste.rs`
//! reads the system clipboard for a Paste button where that is asynchronous
//! (the browser); `line_copy.rs` remembers which text a whole-line copy wrote
//! ([`set_line_text`], [`is_line_copy`]), and every other write here forgets
//! it.

mod backend;
mod line_copy;
pub(crate) mod system_paste;
// The router only exists where there is a native clipboard to route.
#[cfg(all(not(target_arch = "wasm32"), any(feature = "clipboard", test)))]
mod router;

pub use line_copy::{is_line_copy, set_line_rich_text, set_line_text};

/// A picture on the clipboard: RGBA8 pixels, rows top to bottom, alpha not
/// premultiplied (what `arboard` and the browser's `getImageData` both hand
/// out).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardImage {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl ClipboardImage {
    /// A picture of `width` x `height` pixels from `rgba` (4 bytes a pixel).
    /// `None` when either side is zero (no picture) or `rgba` is not exactly
    /// `width * height * 4` bytes long.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        let expected = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if width == 0 || height == 0 || rgba.len() != expected {
            return None;
        }
        Some(Self {
            width,
            height,
            rgba,
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// The pixels, `width * height * 4` bytes of RGBA8, top row first.
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    /// The pixels, taken out of the picture.
    pub fn into_rgba(self) -> Vec<u8> {
        self.rgba
    }

    /// The picture as a PNG file: the `image/png` the browser's clipboard
    /// takes (it has no raw-pixel picture format).
    #[cfg(any(test, target_arch = "wasm32"))]
    pub(crate) fn to_png(&self) -> Result<Vec<u8>, crate::screenshot::ScreenshotExportError> {
        crate::screenshot::encode_png_rgba(&self.rgba, self.width, self.height)
    }
}

/// What an in-process clipboard holds. Like a system clipboard it holds one
/// copy at a time: writing text drops the HTML and the picture, writing rich
/// text drops the picture, writing a picture drops the text and HTML, and a
/// paste replaces all three with what it carried. The browser's clipboard
/// (`wasm_clipboard`) keeps one of these too.
#[derive(Clone, Debug, Default)]
pub(crate) struct Contents {
    pub(crate) text: Option<String>,
    pub(crate) html: Option<String>,
    pub(crate) image: Option<ClipboardImage>,
}

impl Contents {
    pub(crate) fn put_text(&mut self, text: &str) {
        self.text = Some(text.to_string());
        self.html = None;
        self.image = None;
    }

    pub(crate) fn put_rich_text(&mut self, plain_text: &str, html_text: &str) {
        self.text = Some(plain_text.to_string());
        self.html = Some(html_text.to_string());
        self.image = None;
    }

    pub(crate) fn put_image(&mut self, image: ClipboardImage) {
        self.text = None;
        self.html = None;
        self.image = Some(image);
    }

    /// Hold what a paste from outside the program carried: its plain text
    /// and HTML (each empty when the paste had none) and its picture. All
    /// three are replaced, so a paste without HTML leaves no HTML from an
    /// earlier copy or paste to be read with its text.
    #[cfg(any(test, target_arch = "wasm32"))]
    pub(crate) fn put_paste(&mut self, text: &str, html: &str, image: Option<ClipboardImage>) {
        self.text = (!text.is_empty()).then(|| text.to_string());
        self.html = (!html.is_empty()).then(|| html.to_string());
        self.image = image;
    }
}

thread_local! {
    /// The calling thread's simulated clipboard while one is installed
    /// (`None` when none is).
    static SIMULATED: std::cell::RefCell<Option<Contents>> = const { std::cell::RefCell::new(None) };
}

/// A simulated clipboard installed by [`simulate`]; dropping it puts back
/// whatever clipboard the thread had before.
#[must_use = "dropping the guard uninstalls the simulated clipboard"]
pub struct SimulatedClipboard {
    previous: Option<Contents>,
    /// The thread's line-copy marker before the simulation (`line_copy.rs`).
    previous_line_copy: Option<String>,
}

impl Drop for SimulatedClipboard {
    fn drop(&mut self) {
        let previous = self.previous.take();
        let _ = SIMULATED.try_with(|slot| *slot.borrow_mut() = previous);
        line_copy::replace(self.previous_line_copy.take());
    }
}

/// Install an empty in-process clipboard for this thread until the returned
/// guard is dropped: every read and write of plain or rich text and of
/// pictures goes to it instead of the system clipboard. It starts without a
/// line-copy marker ([`is_line_copy`]); the outer marker comes back with the
/// outer clipboard.
pub fn simulate() -> SimulatedClipboard {
    let previous = SIMULATED.with(|slot| slot.borrow_mut().replace(Contents::default()));
    let previous_line_copy = line_copy::replace(None);
    SimulatedClipboard {
        previous,
        previous_line_copy,
    }
}

/// Use the operating system's clipboard from now on, for the whole process.
///
/// Until this is called, a native build's clipboard is an in-process one
/// (text or a picture, shared by every thread), so programs that are not
/// interactive apps, test binaries above all, never overwrite the user's
/// clipboard. A windowed app calls it once at startup; `agg-gui-shell`'s `run`
/// already does. The system connection is made on first use and then kept for
/// the life of the process (on X11 the copying process serves its clipboard,
/// so it must stay connected); when it can't be made, the in-process clipboard
/// answers and the next call tries again. A [`simulate`]d clipboard still takes
/// precedence.
///
/// The switch is sticky: nothing switches back, for the rest of the process.
/// A test that calls it (or that runs `agg_gui_shell::run`) puts every later
/// test in the same test binary on the OS clipboard too, unless those tests
/// [`simulate`]. Does nothing without the `clipboard` feature (there is no
/// native clipboard then) or in the browser (the web shell bridges the page's
/// clipboard events already).
pub fn use_system_clipboard() {
    backend::use_system();
}

/// Close the system clipboard connection [`use_system_clipboard`] keeps.
/// Call it as the app shuts down: on X11, closing the last connection hands
/// the copied contents to the desktop's clipboard manager, so they outlive the
/// app (this can take up to about 100 ms). A later clipboard call reconnects.
/// `agg-gui-shell`'s `run` calls it when its event loop ends.
pub fn release_system_clipboard() {
    backend::release_system();
}

/// Read plain text from the clipboard.
pub fn get_text() -> Option<String> {
    if let Some(text) = SIMULATED.with(|slot| slot.borrow().as_ref().map(|c| c.text.clone())) {
        return text;
    }
    backend::get_text()
}

/// Write plain text to the clipboard. It is not a line copy
/// ([`set_line_text`] is).
pub fn set_text(text: &str) {
    line_copy::forget();
    if set_simulated(text) {
        return;
    }
    backend::set_text(text);
}

/// Write `text` to the simulated clipboard when one is installed.
fn set_simulated(text: &str) -> bool {
    SIMULATED.with(|slot| match slot.borrow_mut().as_mut() {
        Some(simulated) => {
            simulated.put_text(text);
            true
        }
        None => false,
    })
}

/// Write HTML plus a plain-text fallback to the clipboard.  A paste target
/// that takes HTML (mail, documents) gets the HTML, any other the plain text.
/// The system, browser and in-process clipboards get the HTML wrapped in
/// fragment markers ([`html_fragment_for_clipboard`]), as a paste from the
/// system clipboard would read it; a [`simulate`]d one keeps it as given (C#'s
/// `SimulatedClipboard.SetTextAndHtml`).
pub fn set_rich_text(plain_text: &str, html_text: &str) {
    line_copy::forget();
    let simulated = SIMULATED.with(|slot| match slot.borrow_mut().as_mut() {
        Some(simulated) => {
            simulated.put_rich_text(plain_text, html_text);
            true
        }
        None => false,
    });
    if simulated {
        return;
    }
    backend::set_rich_text(plain_text, &html_fragment_for_clipboard(html_text));
}

/// Read the HTML flavour of the clipboard: what the last rich-text copy
/// ([`set_rich_text`]) wrote, `None` when the clipboard holds plain text only,
/// a picture, or nothing. Read it next to [`get_text`] when pasting: the two
/// always come from the same copy.
///
/// Natively, after [`use_system_clipboard`], this is the system clipboard's
/// HTML, whatever program copied it: on macOS the pasteboard's HTML type, on
/// Windows the fragment of the "HTML Format" (the part between its
/// `StartFragment` / `EndFragment` offsets, without the header), on Linux the
/// X11 `text/html` target (a Wayland session answers through XWayland). In the
/// browser it is the `text/html` of the latest `paste` event (read in the
/// paste handler its synthesized `Ctrl+V` runs), or of this page's own latest
/// copy when that came after it; a paste without HTML clears it. Before
/// [`use_system_clipboard`] and under [`simulate`] it is the in-process HTML.
pub fn get_html() -> Option<String> {
    if let Some(html) = SIMULATED.with(|slot| slot.borrow().as_ref().map(|c| c.html.clone())) {
        return html;
    }
    backend::get_html()
}

/// Mark the selected HTML fragment explicitly for rich-text paste targets.
///
/// Windows CF_HTML wrappers also carry byte offsets, but browser editors such
/// as Gmail are more reliable when the payload itself includes these markers.
pub fn html_fragment_for_clipboard(html_text: &str) -> String {
    if html_text.contains("<!--StartFragment-->") && html_text.contains("<!--EndFragment-->") {
        html_text.to_string()
    } else {
        format!("<!--StartFragment-->{html_text}<!--EndFragment-->")
    }
}

/// Try to write an RGBA image to the clipboard: `width * height * 4` bytes
/// of RGBA8, top row first. `false` when the clipboard can't take it (a
/// malformed buffer, or no system clipboard).
///
/// In the browser the picture is kept for this page's own paste and written
/// to the user's clipboard as a PNG through `navigator.clipboard.write`;
/// `true` means that write was started. Call it from the click or menu
/// handler of the user's Copy: Safari only accepts a clipboard write made
/// inside the gesture. The write finishes asynchronously, and a refusal
/// (permission, an unsupported browser) is logged to the console. `false`
/// in the browser means it has no Clipboard API for pictures (no secure
/// context, or no `ClipboardItem`); the page's own paste still gets it.
pub fn set_image_rgba(data: &[u8], width: u32, height: u32) -> bool {
    let Some(image) = ClipboardImage::new(width, height, data.to_vec()) else {
        return false;
    };
    line_copy::forget();
    let image = match SIMULATED.with(|slot| match slot.borrow_mut().as_mut() {
        Some(simulated) => {
            simulated.put_image(image);
            None
        }
        None => Some(image),
    }) {
        Some(image) => image,
        None => return true,
    };
    backend::set_image(image)
}

/// Read the picture on the clipboard, `None` when there is none (or it can't
/// be read). Natively this is the system clipboard's picture (`arboard`, with
/// the `clipboard` feature, after [`use_system_clipboard`]); in the browser it
/// is the picture of the latest `paste` event, which arrives just before that
/// paste's synthesized `Ctrl+V`.
///
/// A browser paste can carry text and a picture together (a picture copied
/// from a web page brings its markup as text): both are then readable, through
/// [`get_text`] and this, and the consumer chooses which to paste. A browser
/// without `OffscreenCanvas` (Safari before 16.4) can't read a pasted
/// picture's pixels, so there only the paste's text is delivered.
pub fn get_image_rgba() -> Option<ClipboardImage> {
    if let Some(image) = SIMULATED.with(|slot| slot.borrow().as_ref().map(|c| c.image.clone())) {
        return image;
    }
    backend::get_image()
}

/// Whether the clipboard holds a picture, without handing it out: for a menu
/// that enables "Paste picture" when it opens, where [`get_image_rgba`] would
/// copy (natively, decode) a possibly screen-sized image. On macOS and
/// Windows the system clipboard is asked for a picture format and nothing is
/// read; on Linux (X11 / Wayland) arboard offers no format query, so the
/// picture is read and decoded as [`get_image_rgba`] would. The in-process,
/// simulated and browser clipboards answer from what they hold (in the
/// browser: the picture of the latest paste).
pub fn has_image() -> bool {
    if let Some(has) = SIMULATED.with(|slot| slot.borrow().as_ref().map(|c| c.image.is_some())) {
        return has;
    }
    backend::has_image()
}

#[cfg(test)]
mod tests {
    use super::{
        get_html, get_image_rgba, get_text, has_image, html_fragment_for_clipboard, set_image_rgba,
        set_rich_text, set_text, simulate, ClipboardImage, Contents,
    };

    const RED_THEN_CLEAR: [u8; 8] = [255, 0, 0, 255, 0, 0, 0, 0];

    #[test]
    fn picture_needs_four_bytes_a_pixel_and_a_size() {
        let image = ClipboardImage::new(2, 1, RED_THEN_CLEAR.to_vec()).expect("2x1 RGBA");
        assert_eq!((image.width(), image.height()), (2, 1));
        assert_eq!(image.rgba(), &RED_THEN_CLEAR);
        assert_eq!(image.into_rgba(), RED_THEN_CLEAR.to_vec());
        assert_eq!(ClipboardImage::new(1, 1, RED_THEN_CLEAR.to_vec()), None);
        assert_eq!(ClipboardImage::new(3, 1, RED_THEN_CLEAR.to_vec()), None);
        assert_eq!(ClipboardImage::new(0, 2, Vec::new()), None);
        assert_eq!(ClipboardImage::new(2, 0, Vec::new()), None);
        assert_eq!(ClipboardImage::new(u32::MAX, u32::MAX, Vec::new()), None);
    }

    #[test]
    fn copied_picture_is_pasted_back() {
        let _clipboard = simulate();
        assert_eq!(get_image_rgba(), None);
        assert!(set_image_rgba(&RED_THEN_CLEAR, 2, 1));
        assert_eq!(
            get_image_rgba(),
            ClipboardImage::new(2, 1, RED_THEN_CLEAR.to_vec())
        );
    }

    #[test]
    fn malformed_picture_is_refused_and_keeps_the_clipboard() {
        let _clipboard = simulate();
        set_text("kept");
        assert!(!set_image_rgba(&RED_THEN_CLEAR, 3, 1));
        assert_eq!(get_text().as_deref(), Some("kept"));
        assert_eq!(get_image_rgba(), None);
    }

    #[test]
    fn clipboard_holds_text_or_a_picture_not_both() {
        let _clipboard = simulate();
        set_text("words");
        assert!(set_image_rgba(&RED_THEN_CLEAR, 2, 1));
        assert_eq!(get_text(), None);
        set_text("again");
        assert_eq!(get_image_rgba(), None);
        assert_eq!(get_text().as_deref(), Some("again"));
    }

    #[test]
    fn ending_a_simulation_restores_the_outer_clipboard() {
        let _outer = simulate();
        assert!(set_image_rgba(&RED_THEN_CLEAR, 2, 1));
        {
            let _inner = simulate();
            assert_eq!(get_image_rgba(), None);
        }
        assert_eq!(
            get_image_rgba(),
            ClipboardImage::new(2, 1, RED_THEN_CLEAR.to_vec())
        );
    }

    #[test]
    fn unsimulated_clipboard_carries_pictures_too() {
        // Unit tests never opt in to the system clipboard, so this is the
        // in-process one (per thread in unit tests).
        assert!(set_image_rgba(&RED_THEN_CLEAR, 2, 1));
        assert_eq!(
            get_image_rgba(),
            ClipboardImage::new(2, 1, RED_THEN_CLEAR.to_vec())
        );
        set_text("text");
        assert_eq!(get_image_rgba(), None);
    }

    #[test]
    fn has_image_answers_without_handing_the_picture_out() {
        set_text("words");
        assert!(!has_image());
        assert!(set_image_rgba(&RED_THEN_CLEAR, 2, 1));
        assert!(has_image(), "the in-process clipboard holds a picture");
        {
            let _clipboard = simulate();
            assert!(!has_image(), "the simulated clipboard starts empty");
            assert!(set_image_rgba(&RED_THEN_CLEAR, 2, 1));
            assert!(has_image());
            set_text("replaced");
            assert!(!has_image());
        }
        assert!(has_image(), "the in-process picture is still there");
    }

    #[test]
    fn simulated_clipboard_takes_precedence_over_the_in_process_one() {
        set_text("outer");
        {
            let _clipboard = simulate();
            assert_eq!(get_text(), None);
            set_text("inner");
            assert_eq!(get_text().as_deref(), Some("inner"));
        }
        assert_eq!(get_text().as_deref(), Some("outer"));
    }

    #[test]
    fn simulated_clipboard_reads_rich_text_back_in_both_flavours() {
        let _clipboard = simulate();
        assert_eq!(get_html(), None);
        set_rich_text("bold", "<strong>bold</strong>");
        assert_eq!(get_text().as_deref(), Some("bold"));
        assert_eq!(get_html().as_deref(), Some("<strong>bold</strong>"));
        assert!(set_image_rgba(&RED_THEN_CLEAR, 2, 1));
        assert_eq!(get_html(), None, "a picture replaces the HTML");
        set_rich_text("again", "<em>again</em>");
        assert_eq!(get_image_rgba(), None, "rich text replaces the picture");
        set_text("plain");
        assert_eq!(get_html(), None, "plain text replaces the HTML");
    }

    #[test]
    fn paste_with_html_reads_back_both_flavours() {
        let mut contents = Contents::default();
        contents.put_paste("part", "<span data-part=\"AAEC\">part</span>", None);
        assert_eq!(contents.text.as_deref(), Some("part"));
        assert_eq!(
            contents.html.as_deref(),
            Some("<span data-part=\"AAEC\">part</span>")
        );
        assert_eq!(contents.image, None);
    }

    #[test]
    fn paste_without_html_drops_the_html_of_an_earlier_copy() {
        // An old payload must never be pasted along with new, unrelated text.
        let mut contents = Contents::default();
        contents.put_rich_text("old", "<b data-part=\"old\">old</b>");
        contents.put_paste("new words", "", None);
        assert_eq!(contents.text.as_deref(), Some("new words"));
        assert_eq!(contents.html, None);
        contents.put_paste("first", "<i>first</i>", None);
        contents.put_paste("second", "", None);
        assert_eq!(contents.html, None, "nor of an earlier paste");
    }

    #[test]
    fn paste_replaces_everything_and_empty_flavours_read_as_none() {
        let mut contents = Contents::default();
        let picture = ClipboardImage::new(2, 1, RED_THEN_CLEAR.to_vec()).expect("2x1 RGBA");
        contents.put_paste("", "", Some(picture.clone()));
        assert_eq!(contents.text, None, "a paste without text has none");
        assert_eq!(contents.html, None);
        assert_eq!(contents.image, Some(picture));
        contents.put_paste("", "<p>html only</p>", None);
        assert_eq!(contents.text, None);
        assert_eq!(contents.html.as_deref(), Some("<p>html only</p>"));
        assert_eq!(contents.image, None, "the earlier picture is gone");
    }

    #[test]
    fn picture_encodes_as_a_png_of_the_same_pixels() {
        // The browser's clipboard gets a copied picture as this PNG; pasted
        // anywhere it must show exactly the copied pixels, alpha included.
        let rgba: Vec<u8> = (0..3 * 2 * 4).map(|i| (i * 37 % 256) as u8).collect();
        let image = ClipboardImage::new(3, 2, rgba.clone()).expect("3x2 RGBA");
        let png = image.to_png().expect("encodes");
        let mut reader = png::Decoder::new(png.as_slice())
            .read_info()
            .expect("a PNG header");
        let mut decoded = vec![0; reader.output_buffer_size()];
        let frame = reader.next_frame(&mut decoded).expect("one frame");
        assert_eq!((frame.width, frame.height), (3, 2));
        assert_eq!(frame.color_type, png::ColorType::Rgba);
        assert_eq!(frame.bit_depth, png::BitDepth::Eight);
        assert_eq!(&decoded[..frame.buffer_size()], rgba.as_slice());
    }

    #[test]
    fn copied_picture_stays_until_a_text_copy_replaces_it() {
        // The browser keeps its own copy in a `Contents` so the page's paste
        // right after its own Copy Image gets the picture back.
        let mut contents = Contents::default();
        contents.put_rich_text("old", "<b>old</b>");
        let picture = ClipboardImage::new(2, 1, RED_THEN_CLEAR.to_vec()).expect("2x1 RGBA");
        contents.put_image(picture.clone());
        assert_eq!(contents.image, Some(picture));
        assert_eq!(contents.text, None, "the picture replaces the text");
        assert_eq!(contents.html, None, "and the HTML");
        contents.put_text("later");
        assert_eq!(contents.image, None, "a later text copy replaces it");
        assert_eq!(contents.text.as_deref(), Some("later"));
    }

    #[test]
    fn rich_html_is_wrapped_with_fragment_markers_for_gmail() {
        let html = html_fragment_for_clipboard("<h1>Hello</h1>");
        assert!(html.starts_with("<!--StartFragment-->"));
        assert!(html.ends_with("<!--EndFragment-->"));
        assert!(html.contains("<h1>Hello</h1>"));
    }

    #[test]
    fn rich_html_wrapper_is_idempotent() {
        let html = "<!--StartFragment--><b>Hello</b><!--EndFragment-->";
        assert_eq!(html_fragment_for_clipboard(html), html);
    }
}
