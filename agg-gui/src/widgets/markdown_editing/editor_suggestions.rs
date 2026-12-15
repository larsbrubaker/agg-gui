//! The rich editor widget's caret suggestions
//! ([`RichMarkdownEditWidget::with_text_suggestions`]): a
//! [`TextSuggestionController`]'s list hanging below the word being typed, as
//! [`TextArea`](crate::widgets::TextArea) has it
//! (`text_area/suggestions.rs`), for an editor that offers completions or
//! snippets.  The controller, the list's drawing and the key map are shared
//! with the plain editors ([`crate::widgets::text_suggestion`], `keys.rs`
//! there); what the provider is asked about and how an accepted row goes into
//! the document are `suggestion_text`.
//!
//! When the provider is asked, as in the `TextArea`: a typed character asks it
//! at the caret and opens the list when it answers, and so does text input
//! (the characters of a soft keyboard that sends text rather than keys, an
//! input-method commit); while the list is open every other edit (Backspace,
//! Delete, undo) asks again, so the list refilters or closes.  Ctrl+Space
//! asks on demand.  A
//! caret move (arrows, Home, End, a click in the text), a press elsewhere,
//! losing focus, a wheel scroll of the editor or of a
//! [`ScrollView`](crate::widgets::ScrollView) above it and an input-method
//! composition close it.  It never opens while text is
//! selected or during a composition.  The rich editor has no read-only mode,
//! so a host that shows a document it must not change does not attach one.
//!
//! The list's span describes the caret's text as it was asked, so the list
//! remembers the document's content version and the caret
//! ([`QueryKey`]).  Loading a document ([`RichMarkdownEditWidget::set_markdown`],
//! [`RichMarkdownEditWidget::set_document`]) closes it.  A change made
//! through the editor's state (an edit, a document shown, a caret placed by
//! the host) is caught where the span would be used: a key, a press on a
//! row and the paint each find the list stale and close it, so no stale span
//! is ever applied and the key does what it does with no list.
//!
//! The list takes its keys before the editor's own, so Tab accepts rather
//! than indenting a list item, moving to the next table cell or typing a code
//! block's indent; once the list is closed Tab does those again.  Enter
//! accepts or closes and splits the block, per
//! [`TextSuggestionController::with_accept_on_enter`].  Up and Down move the
//! highlight over two or more rows; with one row they close the list and
//! move the caret.
//!
//! The list is the widget's app-level overlay (`paint_global_overlay` /
//! `hit_test_global_overlay` in `edit_widget_events`): a press on a row comes
//! to the editor, which accepts it and keeps focus.  It is placed every frame
//! at the caret box of the span's start (the view's layout, scrolled), below
//! that line or above it where there is no room below.

use std::sync::Arc;

use crate::cursor::{set_cursor_icon, CursorIcon};
use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult, Key, Modifiers};
use crate::geometry::{Point, Rect};
use crate::widgets::text_suggestion::{
    AttachedSuggestions, QueryKey, SuggestKey, TextSuggestionController,
};

use super::caret_navigator as nav;
use super::edit_widget::RichMarkdownEditWidget;

/// The list's row font size when the editor has no style yet.
const FALLBACK_FONT_SIZE: f64 = 14.0;

impl RichMarkdownEditWidget {
    /// Offer `controller`'s suggestions below the caret while this editor is
    /// edited.  Keep a clone of the controller to read what it shows.  The
    /// list closes when the editor is dropped.  See `editor_suggestions.rs`
    /// for when the list opens and closes and `suggestion_text.rs` for what
    /// the provider is asked about.
    pub fn with_text_suggestions(mut self, controller: TextSuggestionController) -> Self {
        self.set_text_suggestions(Some(controller));
        self
    }

    /// Attach `controller` (closing any list of the one it replaces), or
    /// detach with `None`.
    pub fn set_text_suggestions(&mut self, controller: Option<TextSuggestionController>) {
        self.suggestions = controller.map(AttachedSuggestions);
    }

    /// The attached suggestion controller, if any.
    pub fn text_suggestions(&self) -> Option<&TextSuggestionController> {
        self.suggestions.as_ref().map(|a| &a.0)
    }

    fn suggest_ctrl(&self) -> Option<TextSuggestionController> {
        self.text_suggestions().cloned()
    }

    /// Whether the list may show now: focused, no composition, nothing
    /// selected.
    fn suggestions_allowed(&self) -> bool {
        let selection = self.state.selection();
        self.focused && !self.composing && selection.is_empty() && !selection.whole_block
    }

    /// Ask the provider at the caret, showing its answer or closing when
    /// there is none (or the list may not show).
    fn suggest_requery(&mut self) {
        let Some(ctrl) = self.suggest_ctrl() else {
            return;
        };
        let context = if self.suggestions_allowed() {
            self.state.suggestion_text()
        } else {
            None
        };
        let Some(context) = context else {
            ctrl.close();
            return;
        };
        let key = self.suggest_key();
        if ctrl.requery(&context.text, context.caret, key, self.suggestion_font()) {
            self.suggest_place();
        }
        crate::animation::request_draw();
    }

    /// What the list is asked at and checked against: the document's content
    /// version and the caret's block, row, column and offset.
    fn suggest_key(&self) -> QueryKey {
        let caret = self.state.selection().caret;
        QueryKey::Version(
            self.state.content_version(),
            [caret.block_index, caret.row, caret.column, caret.offset],
        )
    }

    /// Close an open list whose document or caret moved since it was asked
    /// (see the module header).  `true` when it closed one.
    fn suggest_close_if_stale(&self) -> bool {
        self.text_suggestions()
            .is_some_and(|c| c.close_if_stale(&self.suggest_key()))
    }

    /// The rows' font: the editor's regular face at the caret block's size.
    fn suggestion_font(&self) -> (Arc<crate::text::Font>, f64) {
        let caret = self.state.selection().caret;
        let size = match (
            self.state.style(),
            self.state.document().blocks.get(caret.block_index),
        ) {
            (Some(style), Some(block)) => style.block_face(block).em_px(),
            _ => FALLBACK_FONT_SIZE,
        };
        (Arc::clone(&self.shared.fonts.regular), size)
    }

    /// Ask again after an edit, while the list is open.
    fn suggest_after_edit(&mut self) {
        if self.text_suggestions().is_some_and(|c| c.is_open()) {
            self.suggest_requery();
        }
    }

    /// Close the list, if one is attached.
    pub(super) fn suggest_close(&self) {
        if let Some(ctrl) = self.text_suggestions() {
            ctrl.close();
        }
    }

    /// Place the list at the line where its span starts: a one-pixel-wide
    /// rect over that caret box, in the widget's local space.
    fn suggest_place(&self) {
        let Some(ctrl) = self.text_suggestions() else {
            return;
        };
        let Some(context) = self.state.suggestion_text() else {
            return;
        };
        let start = ctrl.state.borrow().suggestions.replace_start;
        let position = context.position(start);
        let Ok(Some(caret)) =
            nav::caret_bounds(&self.state.view, self.state.document(), position, false)
        else {
            return;
        };
        let at = self.state.from_view(Point::new(caret.x, caret.y));
        ctrl.place(Rect::new(at.x, at.y, 1.0, caret.height.max(1.0)));
    }

    /// Replace the list's span with row `index`'s insert text and close the
    /// list (`suggestion_text`).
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
        let Some((start, len, insert, caret_offset)) = row else {
            return;
        };
        if self.composing || !self.state.selection().is_empty() {
            return;
        }
        let Some(context) = self.state.suggestion_text() else {
            return;
        };
        // A block that will not lay out keeps its last good layout, as for
        // every other edit (`edit_widget_events`).
        if self
            .state
            .accept_suggestion(&context, start, len, &insert, caret_offset)
            .is_ok()
        {
            let _ = self.state.scroll_caret_into_view();
        }
        self.after_input();
        crate::animation::request_draw();
    }

    /// The list's look at a key before the editor's: `Some` when the list
    /// took it (`text_suggestion/keys.rs`), `None` to let the editor have it.
    pub(super) fn suggest_preview_key(
        &mut self,
        key: &Key,
        mods: Modifiers,
    ) -> Option<EventResult> {
        let ctrl = self.suggest_ctrl()?;
        // A list over a document that moved is closed first, so the key does
        // what it does with no list (Tab indents, moves a cell).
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
        crate::animation::request_draw();
        Some(EventResult::Consumed)
    }

    /// After the editor handled `event` with `result`: ask the provider, ask
    /// again, or close (see the module header).  `changes_before` is the
    /// state's document-change count before the event, which tells an edit
    /// from a caret move.
    pub(super) fn suggest_after_event(
        &mut self,
        event: &Event,
        result: EventResult,
        changes_before: u64,
    ) {
        match event {
            Event::KeyDown {
                key: Key::Char(c),
                modifiers,
            } if result.is_consumed() && *c >= ' ' && !(modifiers.ctrl || modifiers.meta) => {
                self.suggest_requery()
            }
            Event::KeyDown { .. } if result.is_consumed() => {
                if self.state.document_changes() != changes_before {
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
    /// wheel scrolls the rows.  `Some` when the event was the list's.
    pub(super) fn suggest_pointer(&mut self, event: &Event) -> Option<EventResult> {
        let ctrl = self.suggest_ctrl()?;
        match event {
            Event::MouseDown { pos, .. } if ctrl.contains(*pos) => {
                if let Some(index) = ctrl.row_at(*pos) {
                    self.suggest_accept(index);
                }
                Some(EventResult::Consumed)
            }
            // The arrow, not the I-beam, over the list: it is not text.
            Event::MouseMove { pos } if ctrl.contains(*pos) => {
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
    /// editor sits in root space so the list clamps into the window.  A list
    /// the editor can no longer show (focus gone) closes instead.
    pub(super) fn suggest_paint(&mut self, ctx: &mut dyn DrawCtx) {
        let Some(ctrl) = self.suggest_ctrl() else {
            return;
        };
        if !ctrl.is_open() {
            return;
        }
        if !self.focused {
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
        // Placed every frame, so the list follows the editor when the window
        // resizes or the view scrolls under it.
        self.suggest_place();
        ctrl.paint(ctx);
    }
}
