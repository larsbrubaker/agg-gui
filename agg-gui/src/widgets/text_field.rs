//! `TextField` — single-line editable text input.
//!
//! See [`text_field_core`](super::text_field_core) for the internal helpers,
//! shared edit state, and undo command type.
//!
//! Feature set mirrors C# agg-sharp `InternalTextEditWidget`:
//! - Character / word navigation (arrows, Ctrl+arrow, Home, End)
//! - Up / Down / PageUp / PageDown and (read-only) Space are consumed, so they
//!   never leak to app shortcuts; wrappers claim keys first through
//!   `with_key_intercept` (see `text_field/vertical_keys.rs`). Ctrl/Cmd+PageUp
//!   and Ctrl/Cmd+PageDown are left to the app (switching document tabs)
//! - Keyboard selection (Shift+movement), Ctrl+A select-all
//! - Mouse click to position cursor, drag to extend selection
//! - Double-click to select the word under the cursor
//! - Touch selection: long press selects a word, handles and a floating
//!   edit toolbar (`text_field/touch_select.rs`)
//! - Cut / Copy / Paste (Ctrl+X/C/V, Shift+Del, Ctrl/Shift+Ins) — requires
//!   the `clipboard` crate feature; silently no-ops without it
//! - Undo / Redo via the shared [`UndoBuffer`](crate::undo::UndoBuffer)
//! - Blinking cursor (500 ms half-period from the moment focus is gained)
//! - Horizontal scroll to keep cursor visible
//! - Placeholder text, read-only mode, SelectAllOnFocus
//! - Callbacks: on_change, on_enter, on_edit_complete

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

// web-time provides a WASM-compatible Instant (uses performance.now() in the
// browser; falls back to Instant on native).
use web_time::Instant;

use super::text_field_core::{
    byte_at_x, next_char_boundary, next_word_boundary, prev_char_boundary, prev_word_boundary,
    word_range_at, TextEditCommand, TextEditState,
};
use super::text_key_bindings;
use crate::color::Color;
use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult, Key, Modifiers, MouseButton};
use crate::geometry::{Rect, Size};
use crate::layout_props::{HAnchor, Insets, VAnchor, WidgetBase};
use crate::text::{measure_advance, Font};
use crate::undo::UndoBuffer;
use crate::widget::{BackbufferCache, BackbufferMode, Widget};

// ---------------------------------------------------------------------------
// Clipboard stubs
// ---------------------------------------------------------------------------

mod access;
mod binding;
mod clipboard;
mod context_menu;
mod enabled;
mod event_inner;
mod filter;
mod ime;
mod keyboard_edit;
mod keyboard_mode;
mod keys;
mod layout_builders;
mod password;
mod placeholder;
mod pointer;
mod sig;
mod suggestions;
mod theme;
mod touch_select;
mod undo_ops;
mod vertical_keys;
mod widget_impl;

#[cfg(test)]
mod disabled_tests;
#[cfg(test)]
mod edit_field_state_color_tests;
#[cfg(test)]
mod escape_tests;
#[cfg(test)]
mod frame_tests;
#[cfg(test)]
mod inset_tests;
#[cfg(test)]
mod placeholder_tests;
#[cfg(test)]
mod replace_range_tests;
#[cfg(test)]
mod selection_tests;
#[cfg(test)]
mod text_edit_caret_tests;
#[cfg(test)]
mod themed_text_edit_widget_color_tests;

use crate::widgets::text_context_menu::TextContextMenu;
pub(crate) use access::AccessOwner;
use clipboard::{clipboard_get, clipboard_set};
use sig::TextFieldSig;
pub use theme::TextFieldTheme;

// ---------------------------------------------------------------------------
// TextField
// ---------------------------------------------------------------------------

/// A callback handed the current text.
type TextCallback = Box<dyn FnMut(&str)>;

/// Single-line editable text field.
pub struct TextField {
    bounds: Rect,
    children: Vec<Box<dyn Widget>>,
    base: WidgetBase,

    // All mutable editing state lives here — shared with undo commands.
    edit: Rc<RefCell<TextEditState>>,

    // Undo/redo history.
    undo: UndoBuffer,

    // Pending coalesced insert command (committed when action type changes).
    pending_insert: Option<TextEditCommand>,

    // Snapshot of text when focus was gained — used to decide if on_edit_complete fires.
    text_on_focus: String,

    // Font
    font: Arc<Font>,
    font_size: f64,

    // Editing options
    pub read_only: bool,
    pub select_all_on_focus: bool,
    /// When `true`, every character is displayed as '•' (U+2022).
    /// The actual text is stored and edited normally; only the render is masked.
    pub password_mode: bool,
    /// Optional runtime "reveal" override for password fields. When the cell is
    /// present and holds `true`, masking is suppressed and the plaintext shows
    /// even though `password_mode` is set — this backs a demo-side eye toggle
    /// without rebuilding the widget. `None`/`false` keeps the field masked.
    password_reveal: Option<Rc<Cell<bool>>>,

    // Interaction state
    focused: bool,
    hovered: bool,
    mouse_down: bool,
    scroll_x: f64,
    // Pointer-press epoch current when focus was gained (see
    // `crate::animation::pointer_press_epoch`). A left press carrying the
    // same epoch is the click that focused the field.
    focus_press_epoch: Option<u64>,
    // C# `selectAllOnMouseUpIfNoSelection`: set by the focusing click of a
    // `select_all_on_focus` field; on release, select all unless the press
    // dragged out a selection.
    select_all_on_mouse_up: bool,

    // Cursor blink: set to Some(crate::clock::now()) on FocusGained.
    focus_time: Option<Instant>,
    // Blink phase (floor(elapsed_ms / 500)) last drawn by `paint_overlay`.
    // `needs_draw` compares the current phase against this and reports
    // dirty when they diverge — i.e. the host-observed time has crossed a
    // flip boundary since the last paint.  `Cell` so the check can happen
    // from a `&self` method.  Initialised far out of range so the first
    // paint after focus always writes the real phase.
    blink_last_phase: std::cell::Cell<u64>,

    // Multi-click (single / double / triple) detection.
    multi_click: crate::widgets::multi_click::MultiClickTracker,
    // Granularity of the active selection drag (word/line drags extend by whole
    // words/lines) plus the pivot range the initiating click selected.
    select_granularity: crate::widgets::multi_click::SelectGranularity,
    select_pivot: (usize, usize),

    /// The input-method composition shown inline, if one is in progress.
    /// See `text_field/ime.rs`.
    preedit: Option<crate::ime::Preedit>,

    // Content
    pub placeholder: String,
    /// A shared hint read at every paint in place of `placeholder`; see
    /// [`with_placeholder_cell`](Self::with_placeholder_cell).
    placeholder_cell: Option<Rc<RefCell<String>>>,

    // Layout
    /// Inset of the text from the left and right edges; with
    /// [`LineBox::Em`](crate::font_settings::LineBox::Em) also above and
    /// below the one-em text line.
    pub padding: f64,
    /// Per-side text insets overriding `padding`; see
    /// [`with_text_insets`](Self::with_text_insets).
    pub(super) text_insets: Option<crate::layout_props::Insets>,
    /// Shared per-side text insets read at layout and paint; overrides
    /// `text_insets`.  See [`with_text_insets_cell`](Self::with_text_insets_cell).
    pub(super) text_insets_cell: Option<Rc<Cell<crate::layout_props::Insets>>>,

    // Callbacks
    on_change: Option<TextCallback>,
    on_enter: Option<TextCallback>,
    on_edit_complete: Option<TextCallback>,
    text_cell: Option<Rc<RefCell<String>>>,

    /// Pre-default key interceptor. See
    /// [`with_key_intercept`](Self::with_key_intercept).
    on_key_intercept: Option<Rc<RefCell<crate::widgets::text_area::KeyIntercept>>>,

    /// Per-character allow-list. See [`with_char_filter`].
    char_filter: Option<Rc<dyn Fn(char) -> bool>>,
    /// Whole-edit judge. See [`with_text_filter`](Self::with_text_filter).
    text_filter: Option<Rc<filter::TextFilter>>,

    /// Stable id for the programmatic focus channel
    /// ([`crate::focus::request_focus`]). `None` opts out. See
    /// [`with_focus_id`](Self::with_focus_id).
    focus_request_id: Option<crate::focus::FocusId>,

    /// Preferred on-screen-keyboard layer when this field is focused.
    /// `Rc<Cell<_>>` so external code (e.g. a settings radio in the
    /// demo) can swap the mode without rebuilding the widget tree —
    /// the next focus event picks up the new value.  See
    /// `text_field/keyboard_mode.rs` for the builders.
    keyboard_mode: Rc<Cell<crate::widgets::on_screen_keyboard::KeyboardInputMode>>,
    /// Enter action and capitalisation for the on-screen keyboard.
    keyboard_hints: crate::widgets::on_screen_keyboard::TextInputHints,

    /// Per-widget colour overrides — `None` colours fall back to
    /// the ambient `visuals()` palette. Set via [`with_theme`].
    /// After construction, change it through
    /// [`set_theme`](Self::set_theme), which clears the layout signature
    /// so the cached bitmap repaints; a direct assignment to this field is
    /// not seen by the cache.
    pub theme: TextFieldTheme,
    /// Paint the background and border (default); `false` leaves both to the
    /// host. See `with_frame` in `text_field/theme.rs`.
    pub(super) frame: bool,

    // ── Backbuffer cache ─────────────────────────────────────────────
    //
    // Cache holds bg + text + selection + border.  Cursor draws in
    // `paint_overlay` directly on the outer ctx AFTER the cache blit
    // so cursor-blink state flips (twice per second) don't invalidate
    // the cache.  Sig deliberately excludes `blink_visible`.
    cache: BackbufferCache,
    last_sig: Option<TextFieldSig>,

    /// Default-on right-click Cut/Copy/Paste/Select-All menu. Opt out with
    /// [`with_context_menu(false)`](Self::with_context_menu).
    context_menu: TextContextMenu,
    context_menu_enabled: bool,
    /// Handles and edit toolbar for a selection made by touch; see
    /// `text_field/touch_select.rs`.
    touch_selection: crate::widgets::touch_selection::TouchSelection,
    /// Per-instance line box; `None` follows
    /// [`font_settings::current_line_box`](crate::font_settings::current_line_box).
    pub(super) line_box: Option<crate::font_settings::LineBox>,
    /// Enabled state; see `text_field/enabled.rs`.
    enabled: bool,
    enabled_cell: Option<Rc<Cell<bool>>>,
    /// Caret suggestions; see `text_field/suggestions.rs`.
    suggestions: Option<suggestions::AttachedSuggestions>,
    /// The line a screen reader is told of; see `text_field/access.rs`.
    access_line: crate::widgets::access_line::AccessLine,
    /// The wrapper that speaks for the field to a screen reader.
    access_owner: Option<Rc<dyn AccessOwner>>,
}

impl TextField {
    pub fn new(font: Arc<Font>) -> Self {
        Self {
            bounds: Rect::default(),
            children: Vec::new(),
            base: WidgetBase::new(),
            edit: Rc::new(RefCell::new(TextEditState::default())),
            undo: UndoBuffer::new(),
            pending_insert: None,
            text_on_focus: String::new(),
            font,
            font_size: crate::font_settings::default_font_size_or(14.0),
            read_only: false,
            select_all_on_focus: false,
            password_mode: false,
            password_reveal: None,
            focused: false,
            hovered: false,
            mouse_down: false,
            scroll_x: 0.0,
            focus_press_epoch: None,
            select_all_on_mouse_up: false,
            focus_time: None,
            blink_last_phase: std::cell::Cell::new(u64::MAX),
            multi_click: crate::widgets::multi_click::MultiClickTracker::default(),
            select_granularity: crate::widgets::multi_click::SelectGranularity::default(),
            select_pivot: (0, 0),
            preedit: None,
            placeholder: String::new(),
            placeholder_cell: None,
            padding: 8.0,
            text_insets: None,
            text_insets_cell: None,
            on_change: None,
            on_enter: None,
            on_edit_complete: None,
            text_cell: None,
            on_key_intercept: None,
            char_filter: None,
            text_filter: None,
            focus_request_id: None,
            keyboard_mode: Rc::new(Cell::new(
                crate::widgets::on_screen_keyboard::KeyboardInputMode::default(),
            )),
            keyboard_hints: crate::widgets::on_screen_keyboard::TextInputHints::SINGLE_LINE,
            theme: TextFieldTheme::default(),
            frame: true,
            cache: BackbufferCache::default(),
            last_sig: None,
            context_menu: TextContextMenu::new(),
            context_menu_enabled: true,
            touch_selection: Default::default(),
            line_box: None,
            enabled: true,
            enabled_cell: None,
            suggestions: None,
            access_line: Default::default(),
            access_owner: None,
        }
    }

    /// Currently-active font — honours the thread-local system-font override
    /// (`font_settings::current_system_font`) so changes in the System window
    /// propagate live without a widget-tree rebuild.  Falls back to the font
    /// passed at construction when no override is set.
    fn active_font(&self) -> Arc<Font> {
        crate::font_settings::current_system_font().unwrap_or_else(|| Arc::clone(&self.font))
    }

    // ── Builder / setter methods ─────────────────────────────────────────────

    pub fn with_font_size(mut self, s: f64) -> Self {
        self.font_size = s;
        self
    }
    pub fn with_padding(mut self, p: f64) -> Self {
        self.padding = p;
        self
    }
    pub fn with_read_only(mut self, v: bool) -> Self {
        self.read_only = v;
        self
    }
    /// Enable or disable the default right-click Cut/Copy/Paste/Select-All
    /// context menu. On by default.
    pub fn with_context_menu(mut self, v: bool) -> Self {
        self.context_menu_enabled = v;
        self
    }
    /// Select all text when the field gains focus, so typing replaces it.
    /// Keyboard (Tab) focus selects at once; the click that focuses the field
    /// selects all on release unless it drags out a range (C# agg-sharp
    /// `SelectAllOnFocus`). Clicks while already focused place the caret.
    pub fn with_select_all_on_focus(mut self, v: bool) -> Self {
        self.set_select_all_on_focus(v);
        self
    }

    /// Setter form of [`with_select_all_on_focus`](Self::with_select_all_on_focus),
    /// for a field already in the tree (C# assigns `SelectAllOnFocus` at any
    /// time); takes effect at the next focus.
    pub fn set_select_all_on_focus(&mut self, v: bool) {
        self.select_all_on_focus = v;
    }

    // Password-mode builders + the `masking_active` helper live in
    // `text_field/password.rs` to keep this file under the 800-line cap.

    pub fn with_placeholder(mut self, s: impl Into<String>) -> Self {
        self.placeholder = s.into();
        self
    }
    pub fn with_text(self, s: impl Into<String>) -> Self {
        let t = s.into();
        let len = t.len();
        let mut st = self.edit.borrow_mut();
        st.text = t;
        st.cursor = len;
        st.anchor = len;
        drop(st);
        self
    }

    pub fn on_change(mut self, cb: impl FnMut(&str) + 'static) -> Self {
        self.on_change = Some(Box::new(cb));
        self
    }
    pub fn on_enter(mut self, cb: impl FnMut(&str) + 'static) -> Self {
        self.on_enter = Some(Box::new(cb));
        self
    }
    pub fn on_edit_complete(mut self, cb: impl FnMut(&str) + 'static) -> Self {
        self.on_edit_complete = Some(Box::new(cb));
        self
    }

    // Layout-trait builders (with_margin / with_h_anchor / with_v_anchor /
    // with_min_size / with_max_size) live in `text_field/layout_builders.rs`
    // so this file stays under the project's 800-line cap.

    // ── Getters ──────────────────────────────────────────────────────────────

    pub fn text(&self) -> String {
        self.edit.borrow().text.clone()
    }
    pub fn cursor_pos(&self) -> usize {
        self.edit.borrow().cursor
    }
    pub fn selection(&self) -> String {
        let st = self.edit.borrow();
        let lo = st.cursor.min(st.anchor);
        let hi = st.cursor.max(st.anchor);
        st.text[lo..hi].to_string()
    }

    /// Selects the whole text, caret at its end, as Ctrl+A does: what a caller that refills the
    /// field calls so the user's next keystroke replaces the new value ([`Self::set_text`] puts
    /// the caret at the start).
    pub fn select_all(&mut self) {
        self.select_all_text();
        crate::animation::request_draw();
    }

    /// Replace the text programmatically (C# agg-sharp's `Text` setter):
    /// new text puts the caret at its start and shows its beginning; setting
    /// the text the field already holds leaves caret and selection alone.
    ///
    /// Text the owner writes is text the owner holds, so new text is also the
    /// baseline `on_edit_complete` measures against (as
    /// [`mark_text_committed`](Self::mark_text_committed) makes it): Enter or
    /// focus loss fires only for what the user changes after the write, and
    /// typing back the text the field was focused on is a change. Writing
    /// the text the field already holds moves nothing, so an owner echoing
    /// the user's own uncommitted text back does not swallow the commit.
    pub fn set_text(&mut self, s: impl Into<String>) {
        let t = s.into();
        let mut st = self.edit.borrow_mut();
        if st.text != t {
            st.text = t.clone();
            st.cursor = 0;
            st.anchor = 0;
            self.scroll_x = 0.0;
            self.text_on_focus.clone_from(&t);
        }
        drop(st);
        if let Some(cell) = &self.text_cell {
            *cell.borrow_mut() = t;
        }
        self.undo.clear_history();
        self.pending_insert = None;
        self.suggest_after_edit();
    }

    // ── Private state helpers ────────────────────────────────────────────────

    fn snap(&self) -> TextEditState {
        self.edit.borrow().clone()
    }
    #[allow(dead_code)]
    fn apply(&self, s: TextEditState) {
        *self.edit.borrow_mut() = s;
    }

    #[allow(dead_code)]
    fn sel_min(&self) -> usize {
        let s = self.edit.borrow();
        s.cursor.min(s.anchor)
    }
    #[allow(dead_code)]
    fn sel_max(&self) -> usize {
        let s = self.edit.borrow();
        s.cursor.max(s.anchor)
    }
    fn has_selection(&self) -> bool {
        let s = self.edit.borrow();
        s.cursor != s.anchor
    }

    /// Commit any pending coalesced insert command to the undo buffer.
    fn flush_pending(&mut self) {
        if let Some(cmd) = self.pending_insert.take() {
            self.undo.add(Box::new(cmd));
        }
    }

    // ── Edit operations ──────────────────────────────────────────────────────

    /// Insert `s` at cursor, replacing any selection.
    /// Consecutive single-char inserts are coalesced into one undo command.
    /// `false` when a filter refused it, or left nothing of it.
    fn do_insert(&mut self, s: &str, is_single_char: bool) -> bool {
        // Strip disallowed chars; bail when nothing survives.
        let filtered = self.apply_char_filter(s);
        if filtered.is_empty() {
            return false;
        }
        let s = filtered.as_str();
        if !self.text_filter_accepts(s) {
            return false;
        }
        let before = self.snap();
        let had_selection = before.cursor != before.anchor;

        // Apply the change
        {
            let mut st = self.edit.borrow_mut();
            if st.cursor != st.anchor {
                let lo = st.cursor.min(st.anchor);
                let hi = st.cursor.max(st.anchor);
                st.text.drain(lo..hi);
                st.cursor = lo;
                st.anchor = lo;
            }
            let cursor = st.cursor;
            st.text.insert_str(cursor, s);
            st.cursor = cursor + s.len();
            st.anchor = st.cursor;
        }

        let after = self.snap();

        if is_single_char && !had_selection {
            // Extend the pending coalesced command if one exists, otherwise start one.
            if let Some(ref mut pending) = self.pending_insert {
                pending.after = after;
            } else {
                self.pending_insert = Some(TextEditCommand {
                    name: "insert text",
                    before,
                    after,
                    target: Rc::clone(&self.edit),
                });
            }
        } else {
            // Non-char insert (paste) or insert-over-selection: commit pending and push new.
            self.flush_pending();
            self.undo.add(Box::new(TextEditCommand {
                name: "insert text",
                before,
                after,
                target: Rc::clone(&self.edit),
            }));
        }

        self.ensure_cursor_visible();
        self.notify_change();
        true
    }

    /// Delete the selection (if any) or a single char/word, then push undo.
    fn do_delete(&mut self, forward: bool, word: bool) {
        self.flush_pending();
        let before = self.snap();
        {
            let mut st = self.edit.borrow_mut();
            if st.cursor != st.anchor {
                let lo = st.cursor.min(st.anchor);
                let hi = st.cursor.max(st.anchor);
                st.text.drain(lo..hi);
                st.cursor = lo;
                st.anchor = lo;
            } else if forward {
                let cursor = st.cursor;
                let end = if word {
                    next_word_boundary(&st.text, cursor)
                } else {
                    next_char_boundary(&st.text, cursor)
                };
                if end > cursor {
                    st.text.drain(cursor..end);
                }
                st.anchor = st.cursor;
            } else {
                let cursor = st.cursor;
                let start = if word {
                    prev_word_boundary(&st.text, cursor)
                } else {
                    prev_char_boundary(&st.text, cursor)
                };
                if start < cursor {
                    st.text.drain(start..cursor);
                    st.cursor = start;
                    st.anchor = start;
                }
            }
        }
        let after = self.snap();
        self.undo.add(Box::new(TextEditCommand {
            name: "delete text",
            before,
            after,
            target: Rc::clone(&self.edit),
        }));
        self.ensure_cursor_visible();
        self.notify_change();
    }

    // Callback dispatchers — see `text_field/filter.rs`.

    // Keyboard handler — see `text_field/keys.rs`.
}

// ---------------------------------------------------------------------------
// Widget impl
// ---------------------------------------------------------------------------
