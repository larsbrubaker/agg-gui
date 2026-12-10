//! [`TextArea`]'s general builders and plain accessors: the initial text,
//! hint, content alignment, the shared edit state, focus id, key intercept,
//! line highlighter, font size, padding and layout properties, plus the text,
//! caret and visual-line-count readbacks. Builders for one feature live beside
//! that feature (`enabled.rs`, `frame.rs`, `no_wrap.rs`, ...). Split out of
//! `text_area.rs` (800-line cap).

use super::*;

impl TextArea {
    /// Start with `text` (line ends normalised to `'\n'`), the caret at its
    /// end. The initial text is where undo stops.
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        let (t, _) = normalize_line_endings(&text.into(), 0);
        let cursor = t.len();
        let epoch = self.edit.borrow().epoch.wrapping_add(1);
        *self.edit.borrow_mut() = TextEditState {
            text: t,
            cursor,
            anchor: cursor,
            epoch,
        };
        self.clear_undo_history();
        self.text_from_builder = true;
        self
    }

    /// Placeholder text shown, dimmed, while the buffer is empty.
    pub fn with_hint_text(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }

    /// Static horizontal alignment of the wrapped content.
    pub fn with_content_h_align(mut self, a: TextHAlign) -> Self {
        self.content_h_align = a;
        self
    }
    /// Static vertical alignment of the wrapped content block.
    pub fn with_content_v_align(mut self, a: TextVAlign) -> Self {
        self.content_v_align = a;
        self
    }
    /// Bind horizontal alignment to a live cell (wins over the static value).
    pub fn with_h_align_cell(mut self, cell: Rc<Cell<TextHAlign>>) -> Self {
        self.h_align_cell = Some(cell);
        self
    }
    /// Bind vertical alignment to a live cell (wins over the static value).
    pub fn with_v_align_cell(mut self, cell: Rc<Cell<TextVAlign>>) -> Self {
        self.v_align_cell = Some(cell);
        self
    }

    /// Adopt an externally-owned edit state so a caller can read the text /
    /// selection and mutate it (clear, replace, move cursor) from outside the
    /// widget tree. External text mutations must call
    /// [`TextEditState::note_text_change`] so the wrap cache invalidates.
    ///
    /// The area starts a fresh undo history whose first step undoes to the
    /// text now in `state`, unless it was built [`with_history`](Self::with_history)
    /// on a handle for this same `state`, whose steps it keeps.
    pub fn with_edit_state(mut self, state: Rc<RefCell<TextEditState>>) -> Self {
        if !self.history.is_for(&state) {
            self.history = TextAreaHistory::new(Rc::clone(&state));
            self.restore_scroll = false;
        }
        // Text from an earlier `with_text` went into the state just replaced.
        self.text_from_builder = false;
        self.edit = state;
        self.cached_wrap_width = -1.0;
        self
    }

    /// Stable id for the programmatic focus channel
    /// ([`crate::focus::request_focus`]).
    pub fn with_focus_id(mut self, id: FocusId) -> Self {
        self.focus_request_id = Some(id);
        self
    }

    /// Install a pre-default key-chord interceptor. It runs before the widget's
    /// built-in key handling on every `KeyDown`; returning `true` consumes the
    /// event and suppresses the default action for that key.
    pub fn with_key_intercept(
        mut self,
        cb: impl FnMut(&Key, &Modifiers) -> bool + 'static,
    ) -> Self {
        self.on_key_chord = Some(Rc::new(RefCell::new(cb)));
        self
    }

    /// Install a per-visual-line syntax highlighter (see [`LineHighlighter`]).
    pub fn with_highlighter(
        mut self,
        cb: impl Fn(&str) -> Vec<(usize, usize, crate::color::Color)> + 'static,
    ) -> Self {
        self.highlighter = Some(Rc::new(cb));
        self
    }

    /// Clone of the shared edit-state handle, for selection/text readback and
    /// external mutation.
    pub fn edit_state(&self) -> Rc<RefCell<TextEditState>> {
        Rc::clone(&self.edit)
    }

    pub fn with_font_size(mut self, size: f64) -> Self {
        self.font_size = size;
        self
    }
    pub fn with_padding(mut self, p: f64) -> Self {
        self.padding = p;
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

    /// Current text.  Cheap — clones the underlying `String`.
    pub fn text(&self) -> String {
        self.edit.borrow().text.clone()
    }

    /// Current byte-offset cursor position (for tests and inspectors).
    pub fn cursor(&self) -> usize {
        self.edit.borrow().cursor
    }

    /// Count of visual lines at the last layout pass (cache).
    pub fn visual_line_count(&self) -> usize {
        self.cached_lines.len()
    }
}
