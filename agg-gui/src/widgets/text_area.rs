//! `TextArea` — a multiline text editor.
//!
//! Built for W5 of the Window Resize Test (egui's "↔ resizable with
//! TextEdit") — a widget that **fills its available area** and lets
//! the user edit a paragraph of text across many wrapped visual
//! lines.  Shares the underlying `TextEditState` with `TextField` so
//! the same keyboard shortcuts are in reach.
//!
//! # Scope (Stage 4)
//!
//! Covers the behaviour W5 actually needs and what a mobile user
//! would expect from an editable paragraph:
//!   * word-wrap to the widget's inner width;
//!   * typing / backspace / delete / Enter produce visible edits;
//!   * arrow keys navigate by char or visual line;
//!   * click positions cursor; drag selects;
//!   * cursor blink with focus state;
//!   * copy / cut / paste via the standard clipboard shortcuts.
//!
//! Beyond W5, this widget also backs the standalone **TextEdit demo**
//! (`demo-ui`'s `text_edit_demo.rs`, mirroring egui's `text_edit.rs`), so it
//! grew the following egui-parity capabilities:
//!   * configurable hint / placeholder text ([`with_hint_text`](TextArea::with_hint_text));
//!   * content alignment — horizontal [`TextHAlign`] and vertical [`TextVAlign`],
//!     settable statically or bound to a live `Rc<Cell<_>>`;
//!   * selection introspection ([`selection`](TextArea::selection) /
//!     [`selected_text`](TextArea::selected_text));
//!   * a shared, externally-mutable edit state ([`with_edit_state`](TextArea::with_edit_state)
//!     / [`edit_state`](TextArea::edit_state)) with content-epoch cache
//!     invalidation, so a caller can clear/replace the text or move the cursor
//!     from outside the widget tree;
//!   * a programmatic focus id + cursor-to-start/end helpers;
//!   * a pre-default key-chord interceptor ([`with_key_intercept`](TextArea::with_key_intercept)),
//!     used by the demo for the Ctrl/Cmd+Y "toggle case of selection" shortcut.
//!   * a whole-edit judge ([`with_text_filter`](TextArea::with_text_filter),
//!     `text_filter.rs`) that refuses an insertion or cuts it to what fits.
//!   * change and edit-complete callbacks ([`on_change`](TextArea::on_change) /
//!     [`on_edit_complete`](TextArea::on_edit_complete)), mirroring `TextField`.
//!   * agg-sharp `InternalTextEditWidget`'s caret API (`caret_api.rs`): line
//!     spacing, `insert_bar_position`, clamping caret/selection index setters,
//!     `copy_selection`; and `Widget::scroll_rect_into_view` (`scroll.rs`).
//!   * a frameless mode ([`with_frame`](TextArea::with_frame), `frame.rs`): no
//!     background and no border, for a host that draws its own field frame.
//!   * an unwrapped mode ([`with_word_wrap`](TextArea::with_word_wrap)`(false)`,
//!     `no_wrap.rs`, agg-sharp `TextEditWidget.WordWrap = false`): each line
//!     stays whole and the area scrolls sideways to keep the caret in view.
//!   * a read-only mode ([`with_read_only`](TextArea::with_read_only),
//!     `read_only.rs`): focus, caret, selection, copy and scrolling without
//!     edits, unlike a disabled area (`enabled.rs`), which takes no input.
//!
//!   * a highlighter that carries state between source lines
//!     ([`with_stateful_highlighter`](TextArea::with_stateful_highlighter),
//!     `stateful_highlight.rs`), cached per line so an edit re-highlights only
//!     the lines whose state it changed, and only down to the last painted row.
//!
//!   * undo / redo (`undo.rs`, agg-sharp's `TextEditUndoHistory`): every
//!     edit one step, Cmd/Ctrl+Z, Cmd/Ctrl+Shift+Z and Ctrl+Y, and
//!     [`set_text_as_undo_baseline`](TextArea::set_text_as_undo_baseline) so
//!     loading a document is not a step; text holds only `'\n'` line ends.
//!     The history and scroll position can live in a shared
//!     [`TextAreaHistory`] handle ([`with_history`](TextArea::with_history),
//!     `history.rs`), so an area rebuilt on it continues both.
//!
//! Deferred (known gaps, filed for later polish):
//!   * input-method composition;
//!   * BiDi and RTL layout.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use web_time::Instant;

use super::text_key_bindings;
use crate::cursor::{set_cursor_icon, CursorIcon};
use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult, Key, Modifiers, MouseButton};
use crate::focus::FocusId;
use crate::geometry::{Point, Rect, Size};
use crate::layout_props::{HAnchor, Insets, VAnchor, WidgetBase};
use crate::text::{measure_advance, Font};
use crate::widget::{BackbufferCache, BackbufferMode, Widget};
use crate::widgets::multi_click::{MultiClickTracker, SelectGranularity};
use crate::widgets::scrollbar::ScrollbarAxis;
use crate::widgets::text_field_core::{
    next_char_boundary, next_word_boundary, paragraph_range_at, prev_char_boundary,
    prev_word_boundary, word_range_at, TextEditState,
};

/// Horizontal alignment of the wrapped text content inside a [`TextArea`]'s
/// padded inner rect. Mirrors egui's `TextEdit::horizontal_align`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum TextHAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// Vertical alignment of the wrapped text block inside a [`TextArea`]'s padded
/// inner rect. Mirrors egui's `TextEdit::vertical_align`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum TextVAlign {
    #[default]
    Top,
    Center,
    Bottom,
}

/// Signature of a pre-default key-chord interceptor. Returns `true` to consume
/// the event and suppress the widget's built-in handling for that key.
pub type KeyIntercept = dyn FnMut(&Key, &Modifiers) -> bool;

/// Signature of a per-visual-line syntax highlighter. Given one wrapped line's
/// rendered text, it returns a list of `(start_byte, end_byte, color)` runs
/// (byte offsets relative to that line). Bytes not covered by any run are
/// drawn in the ambient text colour. Runs are expected to be non-overlapping
/// and sorted; overlaps simply repaint. Keeping it line-oriented sidesteps
/// span-across-wrap bookkeeping and matches the simple fallback highlighter in
/// egui's Code Editor demo.
pub type LineHighlighter = dyn Fn(&str) -> Vec<(usize, usize, crate::color::Color)>;

/// agg-gui's default line pitch: a little slacker than one em so descenders
/// from line N don't kiss ascenders from N+1.
const DEFAULT_LINE_SPACING: f64 = 1.35;

fn clipboard_get() -> Option<String> {
    crate::clipboard::get_text()
}

fn clipboard_set(text: &str) {
    crate::clipboard::set_text(text);
}

// ─── TextArea widget ─────────────────────────────────────────────────────────

/// A callback handed the current text.
type TextCallback = Box<dyn FnMut(&str)>;

/// A multiline text editor that fills its available area.
pub struct TextArea {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>, // always empty
    base: WidgetBase,

    font: Arc<Font>,
    font_size: f64,
    /// Line advance as a multiple of `font_size` set with
    /// [`with_line_spacing`](TextArea::with_line_spacing); `None` is agg-gui's
    /// default pitch.
    line_spacing: Option<f64>,
    padding: f64,

    /// Placeholder shown (dimmed) while the buffer is empty. Mirrors egui's
    /// `TextEdit::hint_text`.
    hint: String,

    /// Static content alignment. Ignored on the axis where a `*_align_cell`
    /// binding is present (the cell wins so external toggles apply live).
    content_h_align: TextHAlign,
    content_v_align: TextVAlign,
    /// Optional live bindings for content alignment — lets a caller flip
    /// alignment from a segmented control without rebuilding the widget.
    h_align_cell: Option<Rc<Cell<TextHAlign>>>,
    v_align_cell: Option<Rc<Cell<TextVAlign>>>,

    /// Stable id for the programmatic focus channel
    /// ([`crate::focus::request_focus`]); `None` opts out.
    focus_request_id: Option<FocusId>,

    /// Pre-default key-chord interceptor. Invoked at the top of `KeyDown`
    /// handling; when it returns `true` the event is consumed and the
    /// built-in key handling is skipped.
    on_key_chord: Option<Rc<RefCell<KeyIntercept>>>,

    /// Whole-edit judge. See [`with_text_filter`](TextArea::with_text_filter).
    text_filter: Option<Rc<text_filter::TextFilter>>,

    /// Optional per-line syntax highlighter (see [`LineHighlighter`]). When
    /// present, each wrapped line is painted as coloured runs instead of a
    /// single ambient-colour string.
    highlighter: Option<Rc<LineHighlighter>>,
    /// Optional highlighter carrying state between source lines, with its
    /// per-line cache (`stateful_highlight.rs`, `highlight_cache.rs`).
    /// Exclusive with `highlighter`.
    stateful: Option<Box<dyn highlight_cache::HighlightEngine>>,
    /// Inclusive wrapped-row range the stateful highlighter recoloured in this
    /// `layout`, folded into the dirty strip by `plan_dirty_strip`. Transient.
    highlight_change: Option<(usize, usize)>,
    /// Bytes of the buffer painted in the muted (hint) colour (`muted.rs`).
    muted: Option<muted::MutedRange>,

    /// Fired after any text mutation (typing, delete, paste, cut, and
    /// key-intercept edits that advance the content epoch). Mirrors
    /// TextField's `on_change`. Builder + dispatcher live in
    /// `text_area/callbacks.rs`.
    on_change: Option<TextCallback>,

    /// Fired when focus leaves after the text changed. Mirrors TextField's
    /// `on_edit_complete`; builder + dispatcher live in `text_area/callbacks.rs`.
    on_edit_complete: Option<TextCallback>,
    /// Text snapshot taken on `FocusGained` while `on_edit_complete` is
    /// installed; `FocusLost` compares against it to decide whether the
    /// callback fires (`callbacks.rs`).
    text_on_focus: Option<String>,
    /// The content epoch at `FocusGained` (or the last `FocusLost`): an
    /// unmoved epoch means no change, without reading the text.
    epoch_on_focus: u64,

    /// Live edit state.  Shared with future undo / clipboard wiring, and with
    /// external callers via [`with_edit_state`](Self::with_edit_state).
    edit: Rc<RefCell<TextEditState>>,
    /// Undo / redo history and saved scroll position, shared with other areas
    /// on the same buffer through [`with_history`](Self::with_history)
    /// (`history.rs`, `undo.rs`).
    history: TextAreaHistory,
    /// Scroll back to the history's saved position at the next layout with a
    /// real size; set by [`with_history`](Self::with_history).
    restore_scroll: bool,
    /// The text came from [`with_text`](Self::with_text), so a later
    /// [`with_history`](Self::with_history) carries it into the handle's
    /// buffer.
    text_from_builder: bool,

    /// Cached layout — invalidated when text / font / width changes.
    cached_wrap_width: f64,
    /// The inner width the rows were last wrapped at; unlike
    /// `cached_wrap_width`, which `mark_dirty` clears to force a re-wrap, it
    /// keeps that width (see `refresh_wrap`).
    wrapped_width: f64,
    cached_line_h: f64,
    /// `edit.epoch` observed when the rows were last (re)built. A
    /// mismatch means the text was mutated through the shared handle by an
    /// external owner, so the wrap cache is stale even at the same width.
    cached_epoch: u64,
    /// The source lines and the rows they wrap into, as byte ranges of the
    /// buffer (`line_index.rs`, read through `rows.rs`), so an edit re-wraps
    /// only the lines it touched (`wrap_cache.rs`).
    wrap_cache: wrap_cache::WrapCache,
    /// The history's parked layout was looked for (`layout_park.rs`).
    parked_checked: bool,

    /// Internal vertical scroll state. Reuses `ScrollView`'s [`ScrollbarAxis`]
    /// so overflow math, thumb geometry, drag/hover and painting stay
    /// pixel-consistent with the app's other scroll bars. `offset` is the
    /// scroll distance from the top (0 = first line visible); it is folded into
    /// [`content_top_y`](Self::content_top_y). See `text_area/scroll.rs`.
    vbar: ScrollbarAxis,

    /// Optional publish channel exposing scroll state ([`scroll::TextAreaScrollInfo`])
    /// to a sibling widget outside this subtree — e.g. the Code Editor demo's
    /// line-number gutter, which has no access to the internal scroll bar yet
    /// must follow the viewport pixel-for-pixel *and* map its source-line
    /// numbers onto the wrapped visual rows. See
    /// [`with_scroll_watch`](Self::with_scroll_watch).
    scroll_watch: Option<Rc<RefCell<scroll::TextAreaScrollInfo>>>,

    /// Cursor byte offset observed at the previous `layout`. `None` until the
    /// first layout. A change between layouts that the widget's own edit funnel
    /// didn't already scroll for (i.e. an *external* mutation of the shared
    /// [`TextEditState`], as the demo's "start"/"end" buttons do) triggers
    /// [`ensure_cursor_visible`](Self::ensure_cursor_visible) so programmatic
    /// caret moves scroll into view just like typed navigation.
    last_layout_cursor: Option<usize>,

    /// Ephemeral input state.
    focused: bool,
    hovered: bool,
    selecting_drag: bool,
    focus_time: Option<Instant>,
    blink_last_phase: Cell<u64>,

    /// Multi-click (single / double / triple) detection and the granularity of
    /// the active selection drag. A double-click selects the word, a
    /// triple-click the logical line (paragraph), and dragging afterwards
    /// extends by whole words / paragraphs. `select_pivot` is the byte range
    /// the initiating click selected.
    multi_click: MultiClickTracker,
    select_granularity: SelectGranularity,
    select_pivot: (usize, usize),

    /// Per-widget CPU bitmap cache. Routes the whole editor (bg + selection +
    /// text) through the same LCD-subpixel / grayscale pipeline as `Label` and
    /// `TextField`: `paint_subtree_backbuffered` renders this subtree into an
    /// `LcdBuffer` (LCD on) or RGBA `Framebuffer` (LCD off) and blits it, so the
    /// editor gets the app's best text rendering by default and follows the
    /// System settings live.
    cache: BackbufferCache,
    /// Last painted signature; a change invalidates [`Self::cache`] in `layout`.
    last_sig: Option<TextAreaSig>,
    /// The bounds' size bits at the last raster (`sig.rs`), which a host may
    /// set after `layout` stored [`Self::last_sig`].
    raster_size: Option<(u64, u64)>,
    /// A signature change [`Self::cache`] has not re-rastered for yet: another `layout` before
    /// the paint finds the same signature and must not clear the invalidation.
    sig_unrastered: bool,

    /// Over-scan band state (anchor + margins) so scrolling within the band is a
    /// pure blit offset instead of a re-raster. Recomputed each `layout`; see
    /// `text_area/band.rs`.
    band: band::BandState,
    /// `Some(anchor)` only while painting into the band buffer, so content
    /// geometry uses the band's fixed anchor there while hit-test / caret /
    /// scroll math outside paint keep using the live offset. See
    /// [`Self::content_top_y`].
    render_band_offset: Cell<Option<f64>>,
    /// Count of real backbuffer re-rasters (bumped in `paint`). Introspection
    /// hook for the band tests — scrolling within a band must not bump it.
    raster_count: Cell<u64>,
    /// Count of *partial* (dirty-line-strip) re-rasters (bumped in `paint` when
    /// it repaints only the edited strip). Introspection hook for the edit
    /// tests — a localized edit must bump this, a re-anchor must not.
    strip_raster_count: Cell<u64>,
    /// What the band buffer is missing since its last raster: widened by every
    /// `refresh_wrap` re-wrap (an event's or a layout's) and by the rows the
    /// stateful highlighter recolours, checked each layout by
    /// [`Self::plan_dirty_strip`], cleared by `paint`. See `band.rs`.
    pending_repaint: band::PendingRepaint,
    /// Inclusive visual-line range to repaint into the retained band buffer for
    /// a strip-only edit; `None` means repaint the whole band. Set in `layout`
    /// (see [`Self::plan_dirty_strip`]), consumed + cleared in `paint`.
    render_dirty_lines: Cell<Option<(usize, usize)>>,

    /// Default-on right-click Cut/Copy/Paste/Select-All menu. Opt out with
    /// [`with_context_menu(false)`](Self::with_context_menu).
    context_menu: crate::widgets::text_context_menu::TextContextMenu,
    context_menu_enabled: bool,
    /// Word suggestions on the on-screen keyboard (`keyboard_hints.rs`).
    autocorrect: bool,
    /// Handles and edit toolbar for a selection made by touch; see
    /// `text_area/touch_select.rs`.
    touch_selection: crate::widgets::touch_selection::TouchSelection,

    /// Paint the background fill and the border (the default). `false` leaves
    /// both to the host; see [`with_frame`](Self::with_frame) in `frame.rs`.
    frame: bool,
    /// Per-widget colour overrides, as `TextField`'s; see `with_theme` in
    /// `frame.rs`.
    theme: crate::widgets::TextFieldTheme,

    /// Wrap lines at the inner width (the default). `false` keeps each line
    /// whole and scrolls sideways to the caret; see `no_wrap.rs`.
    word_wrap: bool,
    /// How far the text has scrolled left while unwrapped (C#'s
    /// `-TopLeftOffset.X`): `0` shows the start of every line.
    h_offset: f64,
    /// The input-method composition placed in the buffer, if one is in
    /// progress. See `text_area/ime.rs`.
    composition: Option<ime::Composition>,
    /// Enabled state; see `text_area/enabled.rs`.
    enabled: bool,
    enabled_cell: Option<Rc<Cell<bool>>>,
    /// Read-only: focus, selection and copy without edits; see
    /// `text_area/read_only.rs`.
    read_only: bool,
}

impl TextArea {
    pub fn new(font: Arc<Font>) -> Self {
        let edit = Rc::new(RefCell::new(TextEditState::default()));
        Self {
            bounds: Rect::default(),
            children: Vec::new(),
            base: WidgetBase::new(),
            font,
            font_size: crate::font_settings::default_font_size_or(13.0),
            line_spacing: None,
            padding: 8.0,
            hint: "Type here…".to_string(),
            content_h_align: TextHAlign::Left,
            content_v_align: TextVAlign::Top,
            h_align_cell: None,
            v_align_cell: None,
            focus_request_id: None,
            on_key_chord: None,
            text_filter: None,
            highlighter: None,
            stateful: None,
            highlight_change: None,
            muted: None,
            on_change: None,
            on_edit_complete: None,
            text_on_focus: None,
            epoch_on_focus: 0,
            history: TextAreaHistory::new(Rc::clone(&edit)),
            restore_scroll: false,
            text_from_builder: false,
            edit,
            cached_wrap_width: -1.0,
            wrapped_width: -1.0,
            cached_line_h: 0.0,
            cached_epoch: 0,
            wrap_cache: wrap_cache::WrapCache::default(),
            parked_checked: false,
            vbar: ScrollbarAxis {
                enabled: true,
                ..ScrollbarAxis::default()
            },
            scroll_watch: None,
            last_layout_cursor: None,
            focused: false,
            hovered: false,
            selecting_drag: false,
            focus_time: None,
            blink_last_phase: Cell::new(0),
            multi_click: MultiClickTracker::default(),
            select_granularity: SelectGranularity::default(),
            select_pivot: (0, 0),
            cache: BackbufferCache::default(),
            last_sig: None,
            raster_size: None,
            sig_unrastered: false,
            band: band::BandState::default(),
            render_band_offset: Cell::new(None),
            raster_count: Cell::new(0),
            strip_raster_count: Cell::new(0),
            pending_repaint: band::PendingRepaint::Clean,
            render_dirty_lines: Cell::new(None),
            context_menu: crate::widgets::text_context_menu::TextContextMenu::new(),
            context_menu_enabled: true,
            autocorrect: true,
            touch_selection: Default::default(),
            frame: true,
            theme: crate::widgets::TextFieldTheme::default(),
            word_wrap: true,
            h_offset: 0.0,
            composition: None,
            enabled: true,
            enabled_cell: None,
            read_only: false,
        }
    }

    /// Ensure the wrap cache matches the current text + width. An edit
    /// re-wraps only the source lines it touched (`wrap_cache.rs`).
    fn refresh_wrap(&mut self, inner_w: f64) {
        let st = self.edit.borrow();
        let same_width = (self.cached_wrap_width - inner_w).abs() < 0.5;
        // An external owner of the shared edit state may have replaced the
        // text without touching our width or calling `mark_dirty`; the epoch
        // catches that case so the cache never blits stale wrapping.
        let same_epoch = self.cached_epoch == st.epoch;
        if same_width && same_epoch && self.row_count() > 0 {
            return;
        }
        drop(st);
        // Within the same tolerance the rows stay wrapped at the width they
        // were. An edit's own re-wrap (`ensure_cursor_visible`) measures the
        // bounds, which a host that rounds its children's rects set after
        // `layout`; wrapping at that width would wrap every row afresh, and
        // the next layout would wrap them all again at its own, so each key
        // would repaint the whole band instead of its strip.
        let inner_w = if (self.wrapped_width - inner_w).abs() < 0.5 {
            self.wrapped_width
        } else {
            inner_w
        };
        // An area rebuilt on the same history takes over the wrap and
        // highlighting of the one before it (`layout_park.rs`).
        let adopted = self.adopt_parked_layout();
        // The rows the muted range falls on before the edit: the edit moves
        // the text under the range, so they may change colour (`muted.rs`).
        let muted = self.muted_range();
        let muted_before = muted.and_then(|r| muted::muted_rows(&self.rows(), r));
        let st = self.edit.borrow();
        // A write from outside the area that the history has not recorded
        // yet is journaled by comparing it with the history's text, so the
        // wrap follows it as an edit (and the strip repaint still applies).
        if self.wrap_cache.index().epoch() != Some(st.epoch) {
            if let Some(mut inner) = self.history.try_inner_mut() {
                if Rc::ptr_eq(&inner.edit, &self.edit) {
                    inner.undo.journal_outside_change(&st);
                }
            }
        }
        // The edits the history saw since the rows were wrapped, which the
        // wrap follows (`edit_journal.rs`); when the history is busy or is
        // another buffer's, the wrap indexes the text afresh.
        let inner = self
            .history
            .try_inner()
            .filter(|h| Rc::ptr_eq(&h.edit, &self.edit));
        let source = wrap_cache::WrapSource {
            text: &st.text,
            buffer: Rc::as_ptr(&self.edit) as usize,
            epoch: st.epoch,
            journal: inner.as_ref().map(|h| h.undo.journal()),
        };
        let (update, splice) = self.wrap_cache.update(
            &self.font,
            &source,
            self.font_size,
            self.wrap_width(inner_w),
        );
        drop(inner);
        // The index now holds the buffer at this epoch: the history handle's
        // line queries read it from here on (`line_query.rs`).
        self.history
            .follow_line_index(&self.edit, self.wrap_cache.shared_index());
        if let (Some(engine), Some(splice)) = (self.stateful.as_mut(), splice) {
            engine.follow(splice);
        }
        // The changed row range lets an in-place edit re-raster just that
        // strip. It widens the pending repaint, which waits for the paint: an
        // edit re-wraps here from its own funnel (`ensure_cursor_visible`)
        // before the next layout runs, and every edit until the paint adds to
        // it (`band.rs`). A from-scratch wrap (first build, a new width or
        // font, rows taken over from a parked layout) has no old rows to
        // compare, so the next raster repaints the whole band.
        let rows_moved = match update {
            wrap_cache::WrapUpdate::Unchanged => {
                if adopted {
                    self.pending_repaint = band::PendingRepaint::Full;
                }
                adopted
            }
            wrap_cache::WrapUpdate::Rebuilt => {
                self.pending_repaint = band::PendingRepaint::Full;
                true
            }
            wrap_cache::WrapUpdate::Spliced(change) => {
                let mut pending = self.pending_repaint;
                if let Some((first, last, count_changed)) = change {
                    pending = pending.widen(first, last, count_changed);
                }
                if muted.is_some() {
                    let after = muted.and_then(|r| muted::muted_rows(&self.rows(), r));
                    for (first, last) in muted_before.into_iter().chain(after) {
                        pending = pending.widen(first, last, false);
                    }
                }
                self.pending_repaint = pending;
                true
            }
        };
        self.cached_wrap_width = inner_w;
        self.wrapped_width = inner_w;
        self.cached_epoch = st.epoch;
        drop(st);
        // Line height — a little slacker than tight metrics so
        // descenders from line N don't kiss ascenders from N+1.
        self.cached_line_h = self.line_advance();
        // The wrap just changed: point a sibling gutter's row queries at this
        // area's rows (the sole re-wrap choke point, reached only past the
        // early return above, so scroll-only frames skip it). The queries
        // read the line index as it is, so an edit rewrites nothing there.
        if rows_moved {
            self.publish_scroll_rows();
        }
    }

    /// Make the next layout bring the wrap up to the text, even at the same
    /// width and epoch. An edit re-wraps only the source lines it changed
    /// (`wrap_cache.rs`); a new width or font wraps everything.
    fn mark_dirty(&mut self) {
        self.cached_wrap_width = -1.0;
    }

    // ── Content-alignment geometry ────────────────────────────────────────
    //
    // Alignment shifts where wrapped lines sit inside the padded inner rect.
    // These helpers are the single source of truth for that offset math so
    // paint, cursor overlay, hit-testing and cursor-position queries all agree.

    /// Resolved horizontal alignment (cell binding wins over the static value).
    fn resolved_h_align(&self) -> TextHAlign {
        self.h_align_cell
            .as_ref()
            .map(|c| c.get())
            .unwrap_or(self.content_h_align)
    }

    /// Resolved vertical alignment (cell binding wins over the static value).
    fn resolved_v_align(&self) -> TextVAlign {
        self.v_align_cell
            .as_ref()
            .map(|c| c.get())
            .unwrap_or(self.content_v_align)
    }

    /// Inner content width (widget width minus horizontal padding).
    fn inner_width(&self) -> f64 {
        (self.bounds.width
            - self.padding * 2.0
            - crate::widgets::scrollbar::editor_gutter(self.vbar.content, self.inner_height()))
        .max(0.0)
    }

    /// Vertical shift (downward, in the Y-up frame) applied to the whole line
    /// block to honour [`TextVAlign`]. `0` for `Top`.
    fn v_align_shift(&self) -> f64 {
        let content_h = self.row_count() as f64 * self.cached_line_h;
        let inner_h = (self.bounds.height - self.padding * 2.0).max(0.0);
        let slack = (inner_h - content_h).max(0.0);
        match self.resolved_v_align() {
            TextVAlign::Top => 0.0,
            TextVAlign::Center => slack * 0.5,
            TextVAlign::Bottom => slack,
        }
    }

    /// Y coordinate (Y-up) of the TOP edge of visual line 0.
    ///
    /// Folds in the internal vertical scroll offset: as the user scrolls down
    /// (`vbar.offset` grows), line 0 rises above the visible top edge and lower
    /// lines come into view. Every geometry query (paint, hit-test, cursor
    /// overlay, scroll-to-cursor) routes through here, so they all agree.
    fn content_top_y(&self) -> f64 {
        // While rastering the over-scan band, positioning uses the band's fixed
        // anchor (set in `paint`), so the cached bitmap is stable as the user
        // scrolls and only the blit offset moves. Everywhere else (hit-test,
        // caret overlay, scroll math) uses the live offset.
        let offset = self.render_band_offset.get().unwrap_or(self.vbar.offset);
        self.bounds.height - self.padding - self.v_align_shift() + offset
    }

    /// Y coordinate (Y-up) of the top edge of visual line `i`.
    fn line_top_y(&self, i: usize) -> f64 {
        self.content_top_y() - i as f64 * self.cached_line_h
    }

    /// Horizontal start (x) of a line's rendered text, honouring [`TextHAlign`].
    /// Only a centred or right-aligned line is measured: a left-aligned one
    /// starts at the padding whatever its width, and an unwrapped line can be
    /// megabytes long.
    fn line_x_start(&self, line: &RowRef<'_>) -> f64 {
        let slack = || {
            // Kept with a long row once measured (`long_row.rs`).
            let line_w = self.row_width(line);
            (self.inner_width() - line_w).max(0.0)
        };
        let shift = match self.resolved_h_align() {
            TextHAlign::Left => 0.0,
            TextHAlign::Center => slack() * 0.5,
            TextHAlign::Right => slack(),
        };
        self.padding + shift - self.h_offset
    }
}

pub use history::TextAreaHistory;
pub use scroll::TextAreaScrollInfo;
pub use stateful_highlight::{HighlightSpan, StatefulHighlighter};
pub use undo::{normalize_line_endings, reserve_text_headroom, text_with_headroom};
pub use undo_stack::{DEFAULT_UNDO_BYTE_BUDGET, MAX_UNDO_STEPS, MIN_UNDO_STEPS};

mod band;
mod builders;
mod callbacks;
mod caret_api;
mod context_menu;
mod edit_journal;
mod edit_ops;
mod enabled;
mod event_impl;
mod frame;
mod geometry;
mod highlight;
mod highlight_cache;
mod highlight_store;
mod history;
mod ime;
mod keyboard_hints;
mod layout_park;
mod lazy_wrap;
mod line_index;
mod line_query;
mod line_tree;
mod long_row;
mod muted;
mod no_wrap;
mod read_only;
mod row_pens;
mod row_x;
mod rows;
mod scroll;
mod sig;
mod stateful_highlight;
mod text_edit;
mod text_filter;
mod touch_select;
mod undo;
mod undo_baseline;
mod undo_group;
mod undo_stack;
mod widget_impl;
mod wrap;
mod wrap_cache;
mod wrap_resume;

use rows::RowRef;
use sig::TextAreaSig;
#[cfg(test)]
use wrap::WrappedLine;

#[cfg(test)]
mod async_state_tests;
#[cfg(test)]
mod band_end_tests;
#[cfg(test)]
mod band_tests;
#[cfg(test)]
mod baseline_tests;
#[cfg(test)]
mod caret_api_tests;
#[cfg(test)]
mod caret_move_tests;
#[cfg(test)]
mod click_pen_tests;
#[cfg(test)]
mod disabled_tests;
#[cfg(test)]
mod edit_complete_tests;
#[cfg(test)]
mod edit_strip_tests;
#[cfg(test)]
mod frame_tests;
#[cfg(test)]
mod frameless_band_tests;
#[cfg(test)]
mod highlight_cache_tests;
#[cfg(test)]
mod highlight_paint_tests;
#[cfg(test)]
mod highlight_rebuild_tests;
#[cfg(test)]
mod history_edge_tests;
#[cfg(test)]
mod history_scroll_tests;
#[cfg(test)]
mod history_tests;
#[cfg(test)]
mod incremental_wrap_tests;
#[cfg(test)]
mod lazy_wrap_tests;
#[cfg(test)]
mod lazy_wrap_view_tests;
#[cfg(test)]
mod line_index_tests;
#[cfg(test)]
mod line_query_tests;
#[cfg(test)]
mod long_row_edge_tests;
#[cfg(test)]
mod long_row_tests;
#[cfg(test)]
mod muted_tests;
#[cfg(test)]
mod no_wrap_tests;
#[cfg(test)]
mod read_only_tests;
#[cfg(test)]
mod redraw_tests;
#[cfg(test)]
mod repeated_layout_tests;
#[cfg(test)]
mod resume_wrap_tests;
#[cfg(test)]
mod row_cost_tests;
#[cfg(test)]
mod script_hint_tests;
#[cfg(test)]
mod scroll_settle_tests;
#[cfg(test)]
mod scroll_watch_tests;
#[cfg(test)]
mod segment_highlight_tests;
#[cfg(test)]
mod selection_tests;
#[cfg(test)]
mod stateful_highlight_tests;
#[cfg(test)]
mod strip_edge_tests;
#[cfg(test)]
mod strip_highlight_tests;
#[cfg(test)]
mod strip_spacing_tests;
#[cfg(test)]
mod strip_stale_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod text_filter_tests;
#[cfg(test)]
mod theme_tests;
#[cfg(test)]
mod undo_edit_tests;
#[cfg(test)]
mod undo_group_tests;
#[cfg(test)]
mod undo_tests;
#[cfg(test)]
mod word_wrap_tests;
#[cfg(test)]
mod wrap_harness;
#[cfg(test)]
mod wrap_review_tests;
