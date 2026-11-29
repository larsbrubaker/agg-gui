//! `QrView` — renders a QR code for an arbitrary string.
//!
//! Adapted from the Marbles project's `qr_widget` into agg-gui proper so any
//! app can show a scannable code (per the project rule: missing widgets are
//! added to agg-gui, not worked around downstream).
//!
//! The encoded text can be fixed (`QrView::new`) or pulled live from a shared
//! `Rc<RefCell<String>>` (`with_text_source`) — handy when the value (e.g. a
//! LAN URL with a freshly-minted peer id) isn't known until after the widget
//! tree is built.  An optional visibility cell lets a parent hide the code
//! once it has served its purpose.
//!
//! Opts into agg-gui's per-widget backbuffer so the modules are rasterised
//! once and reused as a cached bitmap on subsequent frames.  `paint` records
//! the text and size it draws, and `backbuffer_cache_mut`, which the framework
//! calls before deciding whether to raster (`widget/paint/offscreen.rs`),
//! drops the bitmap when the current ones differ.  The comparison sits there,
//! not in `paint` (which does not run while the bitmap is clean) or `layout`
//! (a host may paint without laying out), so a text source written with no
//! other invalidation shows on the next frame that paints the view.  A clean
//! retained layer above it (a `Window` on a GPU backend) is composited without
//! visiting it, and a draw request outside event dispatch dirties no layer, so
//! a writer outside dispatch signals `animation::signal_async_state_change`:
//! the async-state walk marks that layer dirty, it paints again, and the
//! view's comparison finds the new text.  Text and size are
//! everything the pixels depend on (the colours are fixed and the quiet zone
//! is set at construction), so the view answers
//! `Widget::depends_on_async_state` with `false` while it has no children.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use qrcodegen::{QrCode, QrCodeEcc};

use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult};
use crate::geometry::{Point, Rect, Size};
use crate::widget::Widget;

pub struct QrView {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>, // always empty
    /// Fixed text; ignored when `text_source` is set.
    text: String,
    /// Optional live text source. When present its value wins over `text`.
    text_source: Option<Rc<RefCell<String>>>,
    /// Text the cached bitmap was painted for. If the live text diverges,
    /// `backbuffer_cache_mut` invalidates the cache so the frame re-rasterises.
    rasterised_text: String,
    /// Size (width, height) the cached bitmap was painted at, `None` before
    /// the first paint; compared exactly, as a sub-pixel change that keeps the
    /// bitmap's pixel size still moves the modules.
    rasterised_size: Option<(f64, f64)>,
    cache: crate::widget::BackbufferCache,
    /// Optional visibility flag; `None` means always visible.
    visible: Option<Rc<Cell<bool>>>,
    /// Quiet-zone padding as a fraction of the smaller side (default 0.08).
    quiet_zone: f64,
}

impl QrView {
    /// A QR view with fixed text.
    pub fn new<S: Into<String>>(text: S) -> Self {
        Self {
            bounds: Rect::new(0.0, 0.0, 160.0, 160.0),
            children: Vec::new(),
            text: text.into(),
            text_source: None,
            rasterised_text: String::new(),
            rasterised_size: None,
            cache: crate::widget::BackbufferCache::new(),
            visible: None,
            quiet_zone: 0.08,
        }
    }

    /// Pull the encoded text from a shared cell. A new value shows on the next
    /// frame that paints the view: the cell is compared with the text the
    /// cached bitmap shows when the framework decides whether to raster.
    /// Writing the cell requests no frame and dirties no ancestor layer, so a
    /// writer outside event dispatch, whose view may sit under a clean
    /// retained layer (a `Window` on a GPU backend), calls
    /// [`animation::signal_async_state_change`](crate::animation::signal_async_state_change)
    /// after writing: it wakes the host and marks that layer dirty.
    pub fn with_text_source(mut self, source: Rc<RefCell<String>>) -> Self {
        self.text_source = Some(source);
        self
    }

    /// Gate visibility on a shared flag (e.g. hide once connected).
    pub fn with_visibility(mut self, visible: Rc<Cell<bool>>) -> Self {
        self.visible = Some(visible);
        self
    }

    pub fn with_quiet_zone(mut self, fraction: f64) -> Self {
        self.quiet_zone = fraction.max(0.0);
        self
    }

    /// Replace the fixed text. No effect on the `text_source` path.
    pub fn set_text(&mut self, text: &str) {
        if self.text == text {
            return;
        }
        self.text.clear();
        self.text.push_str(text);
        self.cache.invalidate();
    }

    /// The text that should be encoded this frame.
    fn current_text(&self) -> String {
        match &self.text_source {
            Some(src) => src.borrow().clone(),
            None => self.text.clone(),
        }
    }

    fn is_shown(&self) -> bool {
        self.visible.as_ref().map(|c| c.get()).unwrap_or(true)
    }

    /// Whether the cached bitmap shows the text and size the view would paint
    /// now. Borrows the text source rather than cloning it, as the framework
    /// asks several times a frame; a source borrowed for writing right now
    /// (this is also reached from `mark_dirty` during event dispatch) counts
    /// as changed.
    fn raster_is_current(&self) -> bool {
        let text_current = match &self.text_source {
            Some(src) => src
                .try_borrow()
                .is_ok_and(|text| *text == self.rasterised_text),
            None => self.text == self.rasterised_text,
        };
        text_current && self.rasterised_size == Some((self.bounds.width, self.bounds.height))
    }
}

impl Widget for QrView {
    crate::widgets::widget_as_any!();
    fn type_name(&self) -> &'static str {
        "QrView"
    }

    fn bounds(&self) -> Rect {
        self.bounds
    }

    fn set_bounds(&mut self, bounds: Rect) {
        // The size the bitmap was painted at is compared at the raster
        // decision (`backbuffer_cache_mut`), which also sees the size
        // `layout` sets without coming through here.
        self.bounds = bounds;
    }

    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }

    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }

    fn hit_test(&self, _local_pos: Point) -> bool {
        false
    }

    fn is_visible(&self) -> bool {
        self.is_shown()
    }

    /// The inspector's `visible` row: sets the bound visibility cell, or
    /// gives the view one when it had none (it was always shown).
    fn try_set_visible(&mut self, visible: bool) -> bool {
        match &self.visible {
            Some(cell) => cell.set(visible),
            None => self.visible = Some(Rc::new(Cell::new(visible))),
        }
        true
    }

    fn layout(&mut self, available: Size) -> Size {
        self.bounds = Rect::new(0.0, 0.0, available.width, available.height);
        available
    }

    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        let text = self.current_text();
        if text != self.rasterised_text {
            self.rasterised_text.clear();
            self.rasterised_text.push_str(&text);
        }
        self.rasterised_size = Some((self.bounds.width, self.bounds.height));

        let w = self.bounds.width;
        let h = self.bounds.height;
        if w <= 0.0 || h <= 0.0 {
            return;
        }

        // The code is drawn into a centred square so it stays scannable even
        // when the host area is non-square.
        let side = w.min(h);
        let ox = (w - side) * 0.5;
        let oy = (h - side) * 0.5;

        // White background behind the (potentially) larger area keeps the
        // quiet zone clean and LCD text caches happy with an opaque dst.
        ctx.set_fill_color(Color::from_rgb8(255, 255, 255));
        ctx.begin_path();
        ctx.rect(ox, oy, side, side);
        ctx.fill();

        let qr = match QrCode::encode_text(&text, QrCodeEcc::Low) {
            Ok(qr) => qr,
            Err(_) => return,
        };
        let modules = qr.size();
        if modules <= 0 {
            return;
        }

        let pad = side * self.quiet_zone;
        let inner = side - 2.0 * pad;
        if inner <= 0.0 {
            return;
        }
        let module_size = inner / modules as f64;
        let origin_x = ox + pad;
        // qrcodegen is row-major top-down; agg-gui is Y-up, so flip the row.
        let origin_y = oy + pad;

        ctx.set_fill_color(Color::from_rgb8(0, 0, 0));
        for j in 0..modules {
            for i in 0..modules {
                if !qr.get_module(i, j) {
                    continue;
                }
                let x = origin_x + i as f64 * module_size;
                let y = origin_y + (modules - 1 - j) as f64 * module_size;
                ctx.begin_path();
                ctx.rect(x, y, module_size + 0.5, module_size + 0.5);
                ctx.fill();
            }
        }
    }

    fn on_event(&mut self, _event: &Event) -> EventResult {
        EventResult::Ignored
    }

    fn backbuffer_cache_mut(&mut self) -> Option<&mut crate::widget::BackbufferCache> {
        // Hidden → drop the cached blit so the framework's invisible-widget
        // branch doesn't composite a stale bitmap.
        if !self.is_shown() {
            return None;
        }
        // Asked before the raster decision: a text source written or a size
        // changed since the last paint drops the bitmap here.
        if !self.raster_is_current() {
            self.cache.invalidate();
        }
        Some(&mut self.cache)
    }

    /// Its pixels are its text and size, both compared at the raster
    /// decision, so a worker's result or queued idle work leaves its bitmap
    /// cached, unless a child was pushed into it, which would paint into that
    /// bitmap too.
    fn depends_on_async_state(&self) -> bool {
        !self.children.is_empty()
    }
}
