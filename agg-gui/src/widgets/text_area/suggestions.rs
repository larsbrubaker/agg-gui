//! The area side of caret suggestions ([`TextArea::with_text_suggestions`]):
//! a [`TextSuggestionController`]'s list hanging below the word being typed,
//! as `TextField` has it (`text_field/suggestions.rs`), for an editor that
//! offers completions or snippets. The controller, the list's drawing and the
//! key map the editors share are [`crate::widgets::text_suggestion`]
//! (`keys.rs` there).
//!
//! When the provider is asked, as in the field: a typed character asks it at
//! the caret and opens the list when it answers, and so does text input (the
//! characters of a soft keyboard that sends text rather than keys, an
//! input-method commit); while the list is open every other edit (Backspace,
//! Delete, undo, a text set by a screen reader) asks again, so the list
//! refilters or closes. Ctrl+Space
//! asks on demand. The provider is handed the area's buffer in place,
//! borrowed for the call, never a copy: it reads that text, and must not
//! write the area's shared [`TextEditState`](crate::widgets::TextEditState)
//! meanwhile. Unlike the field, where the provider is asked after a caret
//! move too, a caret move here
//! (arrows, Home, End, PageUp, PageDown, a click in the text) closes the
//! list: in a document the caret leaves the word it was completing. Losing
//! focus, a scroll of the area or of a [`ScrollView`](crate::widgets::ScrollView)
//! above it, an input-method composition and turning read-only close it too.
//! It never opens while text is selected, during a composition, or in a
//! read-only area.
//!
//! The list's span describes the text and caret it was asked at, so the
//! list remembers them by the buffer's content epoch, caret and anchor
//! ([`QueryKey`]), not by a copy of the text. Text the app sets
//! ([`set_text`](TextArea::set_text),
//! [`set_text_as_undo_baseline`](TextArea::set_text_as_undo_baseline)) closes
//! it. A change made through the shared `TextEditState` (an edit, which
//! advances the epoch, or a caret placed from outside) is caught where the
//! span would be used: a key, a press on a row and the paint each find the
//! list stale and close it, so no stale span is ever applied and the key
//! does what it does with no list (Tab indents).
//!
//! The list takes its keys before the area's own key handling and before
//! [`with_key_intercept`](TextArea::with_key_intercept), so an app's chords
//! never see Tab or Escape meant for it. Accepting replaces the list's span
//! with the row's insert text through `insert_str`, as typing does: line ends
//! become `'\n'`, it is one undo step that undo takes back to the typed word,
//! and `on_change` fires. The caret goes after the insert, or where the row's
//! [`caret_offset`](crate::widgets::TextSuggestion::caret_offset) puts it
//! inside it (carried through the line-end normalisation), in the same undo
//! step. An insert the [text filter](TextArea::with_text_filter)
//! would refuse or cut short is not made at all (a cut-short row is not the
//! row the user chose). The list is not asked again after an accept (the
//! field does ask): the completed word would often offer itself again and
//! take the next Tab, which in an editor indents.
//!
//! The list is the area's app-level overlay (`paint_global_overlay` /
//! `hit_test_global_overlay` in `widget_impl.rs`): a press on a row comes to
//! the area, which accepts it and keeps focus. It is placed every frame from
//! the area's transform at the line the span starts on (`pos_for_cursor`,
//! which folds in the padding, alignment, word wrap and both scroll
//! offsets), below that line or above it where there is no room below.

use super::*;
use crate::widgets::text_suggestion::{
    caret_in_insert, AttachedSuggestions, QueryKey, SuggestKey, TextSuggestionController,
};
use crate::AccessAction;

impl TextArea {
    /// Offer `controller`'s suggestions below the caret while this area is
    /// edited. Keep a clone of the controller to read what it shows. The
    /// list closes when the area is dropped. See `text_area/suggestions.rs`
    /// for when the list opens and closes.
    pub fn with_text_suggestions(mut self, controller: TextSuggestionController) -> Self {
        self.suggestions = Some(AttachedSuggestions(controller));
        self
    }

    /// The attached suggestion controller, if any.
    pub fn text_suggestions(&self) -> Option<&TextSuggestionController> {
        self.suggestions.as_ref().map(|a| &a.0)
    }

    fn suggest_ctrl(&self) -> Option<TextSuggestionController> {
        self.text_suggestions().cloned()
    }

    /// Whether the list may show now: focused, editable, enabled, nothing
    /// selected and no composition in the buffer.
    fn suggestions_allowed(&self) -> bool {
        self.focused
            && !self.read_only
            && self.enabled_now()
            && self.composition.is_none()
            && self.selection().is_none()
    }

    /// Ask the provider at the caret, showing its answer or closing when
    /// there is none (or the list may not show, `suggestions_allowed`).
    fn suggest_requery(&mut self) {
        let Some(ctrl) = self.suggest_ctrl() else {
            return;
        };
        if !self.suggestions_allowed() {
            ctrl.close();
            return;
        }
        let font = (Arc::clone(&self.font), self.font_size);
        let key = self.suggest_key();
        // The provider reads the buffer in place: a copy of a document of
        // many megabytes per keystroke is what typing would cost.
        let shown = {
            let st = self.edit.borrow();
            let (_, caret) = super::caret_api::settled_ends(&st);
            ctrl.requery(&st.text, caret, key, font)
        };
        if shown {
            self.suggest_place();
        }
        crate::animation::request_draw();
    }

    /// What the list is asked at and checked against: the buffer's content
    /// epoch, the caret and the selection's anchor.
    fn suggest_key(&self) -> QueryKey {
        let st = self.edit.borrow();
        QueryKey::Version(st.epoch, [st.cursor, st.anchor, 0, 0])
    }

    /// Close an open list whose text or caret moved since it was asked (see
    /// the module docs). `true` when it closed one.
    fn suggest_close_if_stale(&self) -> bool {
        self.text_suggestions()
            .is_some_and(|c| c.close_if_stale(&self.suggest_key()))
    }

    /// The list, while it is open and of the text and caret as they are, for a
    /// screen reader (`text_suggestion/access.rs`).
    pub(super) fn suggest_told(&self) -> Option<&TextSuggestionController> {
        self.text_suggestions()
            .filter(|c| c.is_current(&self.suggest_key()))
    }

    /// Do `action` on the list or on its row `part`, as far as it is the
    /// list's to do; what it leaves is the area's.
    pub(super) fn suggest_access(&mut self, action: &AccessAction, part: Option<u64>) -> bool {
        let Some(ctrl) = self.suggest_told().cloned() else {
            return false;
        };
        match ctrl.access_action(action, part) {
            SuggestKey::Accept(index) if !self.read_only => self.suggest_accept(index),
            SuggestKey::Moved => self.suggest_place(),
            SuggestKey::Closed => {}
            _ => return false,
        }
        true
    }

    /// Ask again after an edit, while the list is open (C#
    /// `Field_EditedOrCaretMoved`).
    pub(super) fn suggest_after_edit(&mut self) {
        if self.text_suggestions().is_some_and(|c| c.is_open()) {
            self.suggest_requery();
        }
    }

    /// Close the list, if one is attached (a scroll above the area, turning
    /// read-only, a caret move).
    pub(super) fn suggest_close(&self) {
        if let Some(ctrl) = self.text_suggestions() {
            ctrl.close();
        }
    }

    /// Place the list at the line where its span starts: a one-pixel-wide
    /// rect from that line's bottom to its top, in the area's local space.
    fn suggest_place(&self) {
        let Some(ctrl) = self.text_suggestions() else {
            return;
        };
        let start = ctrl.state.borrow().suggestions.replace_start;
        let len = self.edit.borrow().text.len();
        let p = self.pos_for_cursor(start.min(len));
        ctrl.place(Rect::new(p.x, p.y, 1.0, self.cached_line_h.max(1.0)));
    }

    /// Replace the list's span with row `index`'s insert text (see the
    /// module docs) and close the list.
    fn suggest_accept(&mut self, index: usize) {
        let Some(ctrl) = self.suggest_ctrl() else {
            return;
        };
        if self.suggest_close_if_stale() {
            return;
        }
        let row = {
            let st = ctrl.state.borrow();
            st.suggestions.suggestions.get(index).and_then(|s| {
                st.is_open.then(|| {
                    (
                        st.suggestions.replace_start,
                        st.suggestions.replace_length,
                        s.insert_text.clone(),
                        s.caret_offset,
                    )
                })
            })
        };
        ctrl.close();
        let Some((start, len, raw, caret_offset)) = row else {
            return;
        };
        if self.read_only || self.composition.is_some() {
            return;
        }
        let normalize = |s: &str| normalize_line_endings(s, 0).0;
        let insert = normalize(&raw);
        let caret = caret_in_insert(&raw, caret_offset, normalize, insert.len());
        // The span, clamped to the text and outward to character boundaries,
        // as `TextField::replace_range` takes it.
        let (lo, hi, kept, same) = {
            let st = self.edit.borrow();
            let text = st.text.as_str();
            let lo = crate::widgets::text_field_core::floor_char_boundary(text, start);
            let mut hi = start.saturating_add(len).clamp(lo, text.len());
            while !text.is_char_boundary(hi) {
                hi += 1;
            }
            (lo, hi, (st.cursor, st.anchor), text[lo..hi] == *insert)
        };
        if same {
            self.move_cursor_to(lo + caret, false);
        } else {
            {
                let mut st = self.edit.borrow_mut();
                st.anchor = lo;
                st.cursor = hi;
            }
            if self.text_filter_cut(&insert) != Some(insert.as_str()) {
                let mut st = self.edit.borrow_mut();
                st.cursor = kept.0;
                st.anchor = kept.1;
                return;
            }
            self.insert_str_with_caret(&insert, caret);
        }
        self.ensure_cursor_visible();
        self.focus_time = Some(crate::clock::now());
        crate::animation::request_draw();
    }

    /// The list's look at a key before the area's: `Some` when the list took
    /// it (`text_suggestion/keys.rs`), `None` to let the area handle it.
    pub(super) fn suggest_preview_key(
        &mut self,
        key: &Key,
        mods: Modifiers,
    ) -> Option<EventResult> {
        let ctrl = self.suggest_ctrl()?;
        // A list over text that moved is closed first, so the key does what
        // it does with no list (Tab indents).
        self.suggest_close_if_stale();
        let action = ctrl.preview_key(key, mods, true);
        match action {
            SuggestKey::Query => {
                // Forget the last query so an open list is asked again too.
                ctrl.forget_last_query();
                self.suggest_requery();
            }
            SuggestKey::Accept(index) => self.suggest_accept(index),
            // The footer comes and goes with the highlighted row's description.
            SuggestKey::Moved => self.suggest_place(),
            SuggestKey::Closed | SuggestKey::Pass | SuggestKey::ClosedPass => {}
        }
        if !action.is_taken() {
            return None;
        }
        self.focus_time = Some(crate::clock::now());
        crate::animation::request_draw();
        Some(EventResult::Consumed)
    }

    /// After the area handled `event` with `result`: ask the provider, ask
    /// again, or close (see the module docs). `epoch_before` is the content
    /// epoch before the event, which tells an edit from a caret move.
    pub(super) fn suggest_after_event(
        &mut self,
        event: &Event,
        result: EventResult,
        epoch_before: u64,
    ) {
        match event {
            Event::KeyDown {
                key: Key::Char(c),
                modifiers,
            } if result.is_consumed() && *c >= ' ' && !(modifiers.ctrl || modifiers.meta) => {
                self.suggest_requery()
            }
            Event::KeyDown { .. } if result.is_consumed() => {
                if self.edit.borrow().epoch != epoch_before {
                    self.suggest_after_edit();
                } else {
                    self.suggest_close();
                }
            }
            // Text input (a soft keyboard's characters, an input method's
            // commit) types like keys do; the commit ends any composition.
            Event::TextInput { text } if result.is_consumed() && !text.is_empty() => {
                self.suggest_requery()
            }
            Event::ImePreedit { .. } | Event::MouseDown { .. } | Event::FocusLost => {
                self.suggest_close()
            }
            Event::MouseWheel { .. } if result.is_consumed() => self.suggest_close(),
            _ => {}
        }
    }

    /// Pointer events on the open list: a press on a row accepts it, the
    /// wheel scrolls the rows. `Some` when the event was the list's.
    pub(super) fn suggest_pointer(&mut self, event: &Event) -> Option<EventResult> {
        let ctrl = self.suggest_ctrl()?;
        match event {
            Event::MouseDown { pos, .. } if ctrl.contains(*pos) => {
                // A press on a list over text that moved closes it and
                // accepts nothing.
                if let Some(index) = ctrl.row_at(*pos) {
                    self.suggest_accept(index);
                }
                Some(EventResult::Consumed)
            }
            // The arrow, not the I-beam, over the list: it is not text.
            Event::MouseMove { pos } if !self.selecting_drag && ctrl.contains(*pos) => {
                set_cursor_icon(CursorIcon::Default);
                Some(EventResult::Ignored)
            }
            Event::MouseWheel { pos, delta_y, .. } if ctrl.contains(*pos) => {
                ctrl.wheel(*delta_y);
                self.suggest_place();
                crate::animation::request_draw();
                Some(EventResult::Consumed)
            }
            _ => None,
        }
    }

    /// Paint the open list (from `paint_global_overlay`), recording where the
    /// area sits in root space so the list clamps into the window. A list
    /// the area can no longer show (focus gone, read-only, disabled by an
    /// owner's cell) closes instead.
    pub(super) fn suggest_paint(&mut self, ctx: &mut dyn DrawCtx) {
        let Some(ctrl) = self.suggest_ctrl() else {
            return;
        };
        if !ctrl.is_open() {
            return;
        }
        if !self.focused || self.read_only || !self.enabled_now() {
            ctrl.close();
            return;
        }
        if self.suggest_close_if_stale() {
            return;
        }
        let (mut x, mut y) = (0.0, 0.0);
        crate::widget::logical_root_transform(ctx).transform(&mut x, &mut y);
        ctrl.set_root_frame(
            Point::new(x, y),
            crate::widgets::combo_box::current_combo_viewport(),
        );
        // Placed every frame, so the list follows the area when the window
        // resizes.
        self.suggest_place();
        ctrl.paint(ctx);
    }
}
