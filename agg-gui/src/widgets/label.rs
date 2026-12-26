//! `Label` — static text display widget.
//!
//! Labels are non-interactive by design (`hit_test` always returns `false`
//! and `on_event` always returns `Ignored`).  This makes them safe to use as
//! transparent overlay children inside interactive parents like `Button` — the
//! parent retains full hit-test and focus ownership.
//!
//! Wrapped text breaks at word boundaries to the available width, and through
//! words wider than that when asked to (`label/wrap.rs`); its lines advance by
//! the label's line spacing (`label/line_spacing.rs`), each runs the way its
//! first letter does or always left to right (`label/direction.rs`), and the
//! ellipsis modes for clipped single lines live in `label/ellipsis.rs`.
//! The face and size each layout and paint use — the system font, its bold
//! companion for a bold label, and the text-size scale — are resolved in
//! `label/font_choice.rs`.
//!
//! # Backbuffer
//!
//! While `buffered` is `true` (the default) the label paints into a CPU
//! backbuffer on every backend (`widget/backbuffer.rs`): an `LcdCoverage`
//! buffer while LCD text is on, an `Rgba` one otherwise (`backbuffer_mode`).
//! It rasters on the first paint — and again whenever `text`, `font_size`,
//! `color`, the size or the wrapped lines change — and every other frame
//! blits the cached pixels (`draw_lcd_backbuffer_arc` / `draw_image_rgba_arc`),
//! with no font shaping or rasterisation.  The size and wrapped lines are
//! judged against what the bitmap was painted with when the framework decides
//! whether to raster (`label/raster_state.rs`), not as each layout pass sets
//! them, so a parent that measures its label at trial sizes leaves the cache
//! alone.  With `buffered` `false` the label draws through `fill_text` onto
//! its parent every paint.

use std::sync::Arc;

use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult};
use crate::geometry::{Point, Rect, Size};
use crate::layout_props::{HAnchor, Insets, VAnchor, WidgetBase};
use crate::text::{EllipsisMode, Font};
use crate::widget::Widget;

pub(crate) mod direction;
mod ellipsis;
mod font_choice;
mod line_box;
mod line_spacing;
mod raster_state;
mod wrap;
#[cfg(test)]
pub(crate) use wrap::wrap_text;

/// Horizontal alignment for `Label` text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LabelAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// A non-interactive text widget.
///
/// Used directly as a standalone label, and as a child of composite widgets
/// such as [`Button`] and (in the future) `Checkbox`, `RadioGroup`, etc.
///
/// When no explicit color is set via [`with_color`](Label::with_color), the
/// label reads its text color from the active [`Visuals`](crate::theme::Visuals)
/// at paint time (`ctx.visuals().text_color`), so it automatically adapts to
/// dark / light mode switches.
pub struct Label {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>, // always empty
    base: WidgetBase,
    text: String,
    font: Arc<Font>,
    font_size: f64,
    /// `None` → use a theme colour at paint time (`text_dim` when `dim`,
    /// else `text_color`).
    /// `Some(c)` → explicit override (e.g. accent-coloured text).
    color: Option<Color>,
    /// When `true` and no explicit `color` is set, follow the theme's
    /// dimmed/secondary text colour (`visuals().text_dim`) for hints and
    /// captions.  Resolves at paint time like the `text_color` default, so
    /// it tracks live dark/light switches.
    dim: bool,
    /// When `true` and no explicit `color` is set, render with an
    /// emphasised "strong" text colour — agg-gui's analog of egui's
    /// `ui.strong(...)` / `Visuals::strong_text_color()`.  agg-gui has no
    /// bold font weight, so emphasis is expressed by pushing `text_color`
    /// toward the theme's extreme (whiter on dark, blacker on light),
    /// exactly as egui's strong colour brightens body text.  Resolves at
    /// paint time so it tracks live dark/light switches.
    strong: bool,
    align: LabelAlign,
    /// When `true` (the default), this Label owns a CPU backbuffer
    /// that's re-rasterised on dirty and blitted every frame.  Set to
    /// `false` only for text that changes every frame (e.g. live
    /// counters) where caching adds overhead with no benefit — those
    /// go through `ctx.fill_text` direct every paint.
    pub buffered: bool,
    /// Per-widget CPU bitmap cache.  Populated by `paint_subtree` when
    /// `buffered = true`; invalidated by Label's setters (text, color,
    /// align, etc.) so the next paint re-rasterises.
    cache: crate::widget::BackbufferCache,
    /// When `true`, long lines are broken at word boundaries to fit
    /// `available.width`.  The label height expands to fit all lines.
    /// Disabled by default; enable with `.with_wrap(true)`.
    wrap: bool,
    /// Whether a wrapped label breaks words wider than itself
    /// ([`with_break_long_words`](Self::with_break_long_words)).
    break_long_words: bool,
    /// Whether every line runs left to right, whatever it starts with; see
    /// `label/direction.rs`.
    left_to_right: bool,
    /// How a single line wider than the label's bounds is shortened instead
    /// of being cut mid-glyph by the clip: `Some(End)` is agg-sharp's
    /// `TextWidget.EllipsisIfClipped` ("..." at the end), `Some(Middle)` /
    /// `Some(PathMiddle)` cut the middle (see [`crate::text::elide_text`]).
    /// Off (`None`) by default; see `label/ellipsis.rs` for the builders.
    ellipsis: Option<EllipsisMode>,
    /// When `true`, this Label ignores the system-wide font override
    /// (`font_settings::current_system_font`) and always renders with
    /// the specific `self.font` passed to `Label::new`.  Used by font
    /// preview widgets (ComboBox item labels in the System window's
    /// font selector) where each entry must render in its OWN face
    /// regardless of the current global font choice.
    ignore_system_font: bool,
    /// Draw with the bold companion of the system font (or this label's
    /// face thickened); see `label/font_choice.rs`.
    bold: bool,
    /// The thickened variant of the last face a bold label resolved when
    /// no bold companion is set, with the [`Font::id`] of that face: kept so
    /// the variant's id stays the same from frame to frame.
    faux_bold: std::cell::RefCell<Option<(u64, Arc<Font>)>>,
    /// Per-instance LCD preference: `Some(true)` always LCD, `Some(false)`
    /// always grayscale, `None` defers to the global
    /// `font_settings::lcd_enabled()`.  Exposed on every widget via
    /// `Widget::lcd_preference`; Label is the only widget that reads it
    /// today.
    lcd_pref: Option<bool>,
    /// Per-instance line box; `None` follows
    /// [`font_settings::current_line_box`](crate::font_settings::current_line_box).
    line_box: Option<crate::font_settings::LineBox>,
    /// Advance between wrapped lines in line heights (agg-sharp
    /// `TextWidget.LineSpacing`); see `label/line_spacing.rs`.
    line_spacing: f64,

    // ── Layout measurement cache ──────────────────────────────────────────────
    /// Cached text advance width from last `measure_advance()` call.
    /// Avoids calling `rustybuzz::shape()` every frame — only re-measures
    /// when `text` or `font_size` changes.
    layout_text: String,
    layout_font_size: f64,
    layout_width: f64,
    /// [`Font::id`] of the font used for the last measurement (0 before the
    /// first).  If the system-wide font override (see
    /// [`font_settings::current_system_font`](crate::font_settings::current_system_font))
    /// is swapped, the id changes and we re-measure to pick up the new
    /// font's glyph metrics.  An id, not the `Arc`'s address: a new font
    /// can be allocated where the swapped-out one was freed.
    layout_font_id: u64,
    /// Width used for the last word-wrap computation.
    wrap_at_width: f64,
    /// Letter spacing the last word-wrap measured with (read only by
    /// `break_long_words`; see `label/wrap.rs`).
    wrap_interval: f64,
    /// Lines produced by the last word-wrap computation.
    wrapped_lines: Vec<String>,
    /// The size and wrapped lines the latest paint drew with, and those the
    /// cached bitmap shows; see `label/raster_state.rs`.
    raster_record: raster_state::RasterRecord,
}

impl Label {
    pub fn new(text: impl Into<String>, font: Arc<Font>) -> Self {
        Self {
            bounds: Rect::default(),
            children: Vec::new(),
            base: WidgetBase::new(),
            text: text.into(),
            font,
            font_size: crate::font_settings::default_font_size_or(14.0),
            color: None, // resolved from ctx.visuals() at paint time
            dim: false,
            strong: false,
            align: LabelAlign::Left,
            // Cached by default, on every backend: the text is rastered by
            // AGG into the label's own buffer and blitted until it changes.
            // `buffered` is the opt-out; `backbuffer_mode` picks LCD or
            // grayscale coverage from the global LCD flag.
            buffered: true,
            cache: crate::widget::BackbufferCache::new(),
            wrap: false,
            break_long_words: false,
            left_to_right: false,
            ellipsis: None,
            ignore_system_font: false,
            bold: false,
            faux_bold: std::cell::RefCell::new(None),
            lcd_pref: None,
            line_box: None,
            line_spacing: 1.0,
            layout_text: String::new(),
            layout_font_size: 0.0,
            layout_width: 0.0,
            layout_font_id: 0,
            wrap_at_width: -1.0,
            wrap_interval: 0.0,
            wrapped_lines: Vec::new(),
            raster_record: raster_state::RasterRecord::default(),
        }
    }

    // ── builder methods ───────────────────────────────────────────────────────

    pub fn with_font_size(mut self, size: f64) -> Self {
        self.font_size = size;
        self
    }
    /// Override the label colour.  Pass an explicit `Color` to always use that
    /// colour regardless of the active theme.  Omit this call to follow the
    /// theme's `text_color` automatically.
    pub fn with_color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }
    /// Follow the theme's *dimmed* text colour (`visuals().text_dim`)
    /// instead of the primary `text_color` — for secondary / hint /
    /// caption text.  Has no effect when an explicit
    /// [`with_color`](Label::with_color) is also set.  Like the default
    /// `text_color` path this resolves at paint time, so it stays readable
    /// across live dark/light theme switches (unlike a hard-coded grey).
    pub fn with_dim(mut self, dim: bool) -> Self {
        self.dim = dim;
        self
    }
    /// Setter form of [`with_dim`](Label::with_dim).
    pub fn set_dim(&mut self, dim: bool) {
        if self.dim != dim {
            self.dim = dim;
            self.cache.invalidate();
        }
    }
    /// Emphasise this label with a "strong" text colour, agg-gui's analog
    /// of egui's `ui.strong(...)`.  Has no effect when an explicit
    /// [`with_color`](Label::with_color) is also set.  Like the default
    /// colour path this resolves at paint time, so it tracks live
    /// dark/light theme switches.
    pub fn with_strong(mut self, strong: bool) -> Self {
        self.strong = strong;
        self
    }
    /// Pin this label's line box, ignoring the app-wide
    /// [`font_settings::set_line_box`](crate::font_settings::set_line_box).
    pub fn with_line_box(mut self, line_box: crate::font_settings::LineBox) -> Self {
        self.line_box = Some(line_box);
        self
    }
    pub fn with_align(mut self, align: LabelAlign) -> Self {
        self.align = align;
        self
    }
    pub fn with_has_backbuffer(mut self, v: bool) -> Self {
        self.buffered = v;
        self
    }
    /// Enable or disable word-wrapping.  When `true`, long lines are broken at
    /// word boundaries to fit the available width; the label height expands to
    /// accommodate all lines.  Newlines in the text are always honoured.  A word
    /// wider than the label is cut off at its edge unless
    /// [`with_break_long_words`](Self::with_break_long_words) is on.
    pub fn with_wrap(mut self, wrap: bool) -> Self {
        self.wrap = wrap;
        self
    }

    /// Pin this label's LCD setting: `Some(true)` always LCD, `Some(false)`
    /// always grayscale, `None` (default) defers to the global toggle.
    pub fn with_lcd(mut self, pref: Option<bool>) -> Self {
        self.lcd_pref = pref;
        self
    }

    /// Opt OUT of the system-wide font override for this Label.  The
    /// Label will render with `self.font` (passed to `Label::new`)
    /// regardless of what `font_settings::set_system_font` is pointing
    /// at, and at its own size, without the system size scale.  Useful for
    /// font-preview UI — each entry in a font picker dropdown needs its OWN
    /// face, not the currently selected one.
    pub fn with_ignore_system_font(mut self, ignore: bool) -> Self {
        self.ignore_system_font = ignore;
        self
    }

    pub fn with_margin(mut self, m: Insets) -> Self {
        self.base.margin = m;
        self
    }
    pub fn with_h_anchor(mut self, h: HAnchor) -> Self {
        self.base.h_anchor = h;
        self
    }
    pub fn with_v_anchor(mut self, v: VAnchor) -> Self {
        self.base.v_anchor = v;
        self
    }
    pub fn with_min_size(mut self, s: Size) -> Self {
        self.base.min_size = s;
        self
    }
    pub fn with_max_size(mut self, s: Size) -> Self {
        self.base.max_size = s;
        self
    }
    /// Whether a layout rounds this label's size and position to whole pixels
    /// (agg-sharp's per-widget `EnforceIntegerBounds`). A label starts with the
    /// process default at construction; `false` keeps its exact fractional
    /// text size, as agg-sharp's `TextWidget` has it under C#'s default.
    pub fn with_enforce_integer_bounds(mut self, enforce: bool) -> Self {
        self.base.enforce_integer_bounds = enforce;
        self
    }

    // ── getter methods ────────────────────────────────────────────────────────

    /// Return the current label text as a `&str`.
    pub fn text_str(&self) -> &str {
        &self.text
    }

    // ── setter methods (for post-construction mutation) ───────────────────────

    pub fn set_font_size(&mut self, size: f64) {
        if (self.font_size - size).abs() > 1e-9 {
            self.font_size = size;
            self.cache.invalidate();
        }
    }

    pub fn set_text(&mut self, text: impl Into<String>) {
        let text = text.into();
        if text != self.text {
            self.text = text;
            self.cache.invalidate();
        }
    }
    pub fn set_color(&mut self, color: Color) {
        if self.color != Some(color) {
            self.color = Some(color);
            self.cache.invalidate();
        }
    }
    pub fn clear_color(&mut self) {
        if self.color.is_some() {
            self.color = None;
            self.cache.invalidate();
        }
    }
    pub fn set_align(&mut self, align: LabelAlign) {
        if self.align != align {
            self.align = align;
            self.cache.invalidate();
        }
    }
}

/// Push `c` toward the theme's extreme to express egui-style "strong" text
/// emphasis.  Light body text (on a dark theme) brightens toward white;
/// dark body text (on a light theme) deepens toward black — mirroring how
/// egui's `strong_text_color()` sits above the ordinary body colour.
fn strengthen(c: Color) -> Color {
    const BLEND: f32 = 0.5;
    let lum = 0.299 * c.r + 0.587 * c.g + 0.114 * c.b;
    if lum > 0.5 {
        Color::rgba(
            c.r + (1.0 - c.r) * BLEND,
            c.g + (1.0 - c.g) * BLEND,
            c.b + (1.0 - c.b) * BLEND,
            c.a,
        )
    } else {
        Color::rgba(
            c.r * (1.0 - BLEND),
            c.g * (1.0 - BLEND),
            c.b * (1.0 - BLEND),
            c.a,
        )
    }
}

impl Label {
    /// How far `(below, above)` the face's ink reaches past the label's
    /// bounds at the baselines `paint` uses: the one-em line box
    /// ([`LineBox::Em`](crate::font_settings::LineBox::Em)) is shorter than
    /// most faces' ink span, so its text overhangs the box a little. The reach
    /// is [`Font::ink_extent_px`](crate::text::Font::ink_extent_px), which a
    /// vertical-metrics override cannot shrink below the face's own.
    fn ink_overhang(&self) -> (f64, f64) {
        let font = self.active_font();
        let size = self.active_font_size();
        let h = self.bounds.height;
        let m = crate::text::measure_text_metrics(&font, "", size);
        let (ink_ascent, ink_descent) = font.ink_extent_px(size);
        let (lowest, highest) = if self.wrap && !self.wrapped_lines.is_empty() {
            // Line i is centred at total_h - line_offset(i) (see `paint`), so the
            // top line's box is the top `line_h` of the text.
            let line_h = self.line_height(&font, size);
            let total_h = self.wrapped_height(self.wrapped_lines.len(), line_h);
            let baseline = self.text_baseline(&m, line_h);
            (baseline, total_h - line_h + baseline)
        } else {
            let baseline = self.text_baseline(&m, h);
            (baseline, baseline)
        };
        // Y hinting snaps each baseline to the nearest whole pixel, which can
        // move it half a pixel either way.
        let snap = if crate::font_settings::hinting_enabled() {
            0.5
        } else {
            0.0
        };
        (
            (ink_descent - lowest + snap).max(0.0),
            (highest + ink_ascent - h + snap).max(0.0),
        )
    }
}

impl Widget for Label {
    crate::widgets::widget_as_any!();
    fn type_name(&self) -> &'static str {
        "Label"
    }
    fn bounds(&self) -> Rect {
        self.bounds
    }
    fn set_bounds(&mut self, b: Rect) {
        // No invalidation here: a parent measuring at trial sizes passes
        // through sizes that are never painted. The size the bitmap was
        // painted at is compared with the current one at the raster decision
        // (`backbuffer_cache_mut`, `label/raster_state.rs`); the position
        // never matters (the bitmap is painted at the local origin).
        self.bounds = b;
    }
    fn children(&self) -> &[Box<dyn Widget>] {
        &self.children
    }
    fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
        &mut self.children
    }

    fn lcd_preference(&self) -> Option<bool> {
        self.lcd_pref
    }

    fn set_label_color(&mut self, color: Color) {
        self.set_color(color);
    }

    fn set_label_text(&mut self, text: &str) {
        self.set_text(text);
    }

    fn backbuffer_cache_mut(&mut self) -> Option<&mut crate::widget::BackbufferCache> {
        // Cache always when `buffered`.  Mode is chosen by
        // `backbuffer_mode` below — LCD on → per-channel LcdCoverage
        // buffer, LCD off → Rgba buffer.  Per-channel alpha means
        // unpainted pixels stay `alpha = 0` and blit leaves parent
        // unchanged there, so no scroll-stale cache problem (that
        // was a dead end from the seed-from-parent approach we ripped
        // out).  The framework asks for the cache before deciding whether
        // to raster, so this is where a size or line change is noticed.
        if self.buffered {
            self.invalidate_if_raster_state_moved();
            Some(&mut self.cache)
        } else {
            None
        }
    }

    /// A label's bitmap shows only its own text and styling: every setter
    /// invalidates it, `layout` drops it on a font or size swap, the raster
    /// decision compares its size and wrapped lines, and the theme and
    /// typography epochs cover the rest. A worker's
    /// result or queued idle work therefore leaves it cached, unless a child
    /// was pushed into it, which would paint into that bitmap too.
    fn depends_on_async_state(&self) -> bool {
        !self.children.is_empty()
    }

    fn backbuffer_ink_outset(&self) -> Option<(f64, f64)> {
        let (below, above) = self.ink_overhang();
        (below > 0.0 || above > 0.0).then_some((below, above))
    }

    fn backbuffer_mode(&self) -> crate::widget::BackbufferMode {
        // Dispatching on the global LCD flag means toggling the
        // setting automatically rebuilds every cached label in the
        // right format — `paint_subtree_backbuffered` detects the
        // mode flip via `cache.lcd_alpha.is_some()` vs the requested
        // mode and forces a re-raster.
        if crate::font_settings::lcd_enabled() {
            crate::widget::BackbufferMode::LcdCoverage
        } else {
            crate::widget::BackbufferMode::Rgba
        }
    }

    /// Labels are never independently hittable.  This lets their interactive
    /// parent (e.g., Button) retain full hit-test and focus ownership even
    /// when the label fills the parent's entire bounds.
    fn hit_test(&self, _: Point) -> bool {
        false
    }

    fn layout(&mut self, available: Size) -> Size {
        // Resolve the effective font + size ONCE per layout so this call
        // and the paint that follows agree on glyph metrics even if the
        // system scale is mid-transition.
        let font = self.active_font();
        let size = self.active_font_size();
        let line_h = self.line_height(&font, size);

        // Drop the pre-rasterized bitmap the moment we notice a font or size
        // swap — unconditionally, before any other branching.  Without this
        // a buffered Label (the default) keeps blitting glyphs drawn with
        // the previous typeface / point size until a bounds change or a
        // text edit happens to invalidate the cache.  DragValue hits this
        // hardest: its `value_label` often measures the same width for two
        // different fonts ("14.0" in Arial vs the default is identical
        // within a pixel), so the size comparison at the raster decision
        // (`label/raster_state.rs`) never fires and the stale bitmap lingers until the user hovers
        // (which triggers some other layout-affecting update).
        let font_changed = font.id() != self.layout_font_id;
        let size_changed = (self.layout_font_size - size).abs() > 0.01;
        if font_changed || size_changed {
            self.cache.invalidate();
        }

        if self.wrap && available.width > 0.0 {
            let text_changed = self.layout_text != self.text || size_changed;
            let width_changed = self.wrap_is_stale(available.width);
            if text_changed || width_changed || font_changed {
                self.wrapped_lines = self.wrap_lines(&font, size, available.width);
                self.wrap_at_width = available.width;
                self.wrap_interval = crate::font_settings::current_interval();
                self.layout_text = self.text.clone();
                self.layout_font_size = size;
                self.layout_font_id = font.id();
                // Text changes also need a bitmap rebuild.
                if text_changed {
                    self.cache.invalidate();
                }
            }
            let total_h = self.wrapped_height(self.wrapped_lines.len(), line_h);
            Size::new(available.width, total_h)
        } else {
            // Single-line path: tight bounds matching rendered text width.
            if self.layout_text != self.text || size_changed || font_changed {
                let hints = self.line_hints(&self.text);
                self.layout_width =
                    crate::text::measure_advance_with(&font, &self.text, size, &hints);
                // The lines a wrapped label had are not this text's.
                self.wrap_at_width = -1.0;
                self.layout_text = self.text.clone();
                self.layout_font_size = size;
                self.layout_font_id = font.id();
            }
            let width = if self.effective_line_box() == crate::font_settings::LineBox::EmSnapped {
                crate::text::snapped_text_width(
                    self.layout_width,
                    crate::ux_scale::effective_scale(),
                )
            } else {
                self.layout_width
            };
            Size::new(width.min(available.width), line_h)
        }
    }

    fn paint(&mut self, ctx: &mut dyn DrawCtx) {
        self.record_painted_state();
        let w = self.bounds.width;
        let h = self.bounds.height;

        // Resolve the font to use THIS PAINT: prefer the system-wide override
        // (set by the System window) so font changes propagate live; fall
        // back to the per-instance font otherwise.  The same resolution runs
        // in `layout()` so the two stages agree on metrics.
        let font = self.active_font();
        let size = self.active_font_size();

        ctx.set_font(Arc::clone(&font));
        ctx.set_font_size(size);
        // If no explicit colour was set, follow the active theme — the
        // dimmed secondary colour for hint labels, otherwise body text.
        let color = self.color.unwrap_or_else(|| {
            let v = ctx.visuals();
            if self.dim {
                v.text_dim
            } else if self.strong {
                strengthen(v.text_color)
            } else {
                v.text_color
            }
        });

        let is_wrapped = self.wrap && !self.wrapped_lines.is_empty();

        // Clip text rendering to the label's bounds.  `Label::layout`
        // clamps its returned width to `available.width`, so a long
        // label inside a narrow parent gets bounds narrower than the
        // text's natural width.  The backbuffered path (grayscale cache)
        // implicitly clips at the bitmap's edges; the direct-paint path
        // (LCD mode) would otherwise draw glyphs past the bounds.  An
        // explicit clip makes both modes behave identically — text
        // never escapes the label's rect.
        // Vertically the clip reaches as far as the text's ink overhangs the
        // box (a one-em line box is shorter than the face's ascent + descent),
        // so descenders and tall ascenders are never cut off.
        let (below, above) = self.ink_overhang();
        ctx.save();
        ctx.clip_rect(0.0, -below, w, h + below + above);

        // Labels always paint through `ctx.fill_text` — the backend
        // decides LCD vs grayscale AA internally based on
        // `font_settings::lcd_enabled()` and whether it can composite
        // per-channel coverage.  No backbuffer, no LCD-specific logic
        // lives here.  Label is just a widget that draws text.
        ctx.set_fill_color(color);
        if is_wrapped {
            let line_h = self.line_height(&font, size);
            let total_h = self.wrapped_height(self.wrapped_lines.len(), line_h);
            for (i, line) in self.wrapped_lines.iter().enumerate() {
                if line.is_empty() {
                    continue;
                }
                let hints = self.line_hints(line);
                if let Some(m) = direction::measure_line(ctx, line, &hints) {
                    let line_center_y = total_h - self.line_offset(i, line_h);
                    let ty = line_center_y - line_h * 0.5 + self.text_baseline(&m, line_h);
                    let tx = match self.align {
                        LabelAlign::Left => 0.0,
                        LabelAlign::Center => (w - m.width) * 0.5,
                        LabelAlign::Right => w - m.width,
                    };
                    direction::draw_line(ctx, line, tx, ty, &hints);
                }
            }
        } else {
            // Ellipsis is measured with the paint context, the same metrics the
            // line is drawn with, so the shortened line lands inside the box.
            let measure = |s: &str| direction::measure_line(ctx, s, &self.line_hints(s));
            let text = match (self.ellipsis, measure(&self.text)) {
                (Some(mode), Some(full)) if full.width > w => {
                    crate::text::elide_text(&self.text, w, mode, |s| {
                        measure(s).map_or(0.0, |m| m.width)
                    })
                }
                _ => self.text.clone(),
            };
            let hints = self.line_hints(&text);
            if let Some(m) = direction::measure_line(ctx, &text, &hints) {
                let ty = self.text_baseline(&m, h);
                let tx = match self.align {
                    LabelAlign::Left => 0.0,
                    LabelAlign::Center => (w - m.width) * 0.5,
                    LabelAlign::Right => w - m.width,
                };
                direction::draw_line(ctx, &text, tx, ty, &hints);
            }
        }

        ctx.restore();
    }

    fn margin(&self) -> Insets {
        self.base.margin
    }
    fn widget_base(&self) -> Option<&WidgetBase> {
        Some(&self.base)
    }
    fn widget_base_mut(&mut self) -> Option<&mut WidgetBase> {
        Some(&mut self.base)
    }
    fn enforce_integer_bounds(&self) -> bool {
        self.base.enforce_integer_bounds
    }
    fn h_anchor(&self) -> HAnchor {
        self.base.h_anchor
    }
    fn v_anchor(&self) -> VAnchor {
        self.base.v_anchor
    }
    fn min_size(&self) -> Size {
        self.base.min_size
    }
    fn max_size(&self) -> Size {
        self.base.max_size
    }

    /// An ellipsizing single-line label gives way in a crowded row: it
    /// shortens its line with an ellipsis instead of pushing its neighbours
    /// out.
    fn shrink_min_width(&self) -> Option<f64> {
        (self.ellipsis.is_some() && !self.wrap).then_some(self.base.min_size.width)
    }

    /// agg-sharp `TextWidget.ToolTipText`: with no tip of its own, a label cut
    /// back to "..." shows its full text as its tooltip.
    fn tooltip_text(&self) -> Option<&str> {
        match self.base.tooltip.as_deref() {
            Some(tip) if !tip.is_empty() => Some(tip),
            _ if self.ellipsis_active() => Some(self.text.as_str()),
            tip => tip,
        }
    }

    fn measure_min_height(&self, available_w: f64) -> f64 {
        // Wrapped: count lines at the supplied width.  Non-wrapped:
        // a single line tall.  Used by ancestor `Window::tight_content_fit`
        // to compute a content-bound for height.
        let font = self.active_font();
        let size = self.active_font_size();
        let line_h = self.line_height(&font, size);
        if self.wrap && available_w > 0.0 {
            let lines = self.count_lines(&font, size, available_w);
            self.wrapped_height(lines.max(1), line_h)
        } else {
            line_h
        }
    }

    fn on_event(&mut self, _: &Event) -> EventResult {
        EventResult::Ignored
    }

    fn access_node(&self) -> Option<crate::access::AccessNode> {
        use crate::access::{AccessNode, AccessRole};
        Some(AccessNode::new(AccessRole::Label).with_name(self.text_str()))
    }

    fn properties(&self) -> Vec<(&'static str, String)> {
        vec![
            ("text", self.text.clone()),
            ("font_size", format!("{:.1}", self.font_size)),
            ("align", format!("{:?}", self.align)),
            ("ellipsis_active", self.ellipsis_active().to_string()),
            (
                "has_backbuffer",
                if self.buffered { "true" } else { "false" }.to_string(),
            ),
        ]
    }
}
