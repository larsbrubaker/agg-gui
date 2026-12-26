//! Input-method (IME) support for [`TextArea`]: committed text from
//! [`Event::TextInput`] and inline composition (preedit) text from
//! [`Event::ImePreedit`].
//!
//! The wrap, scroll, selection and caret code all read the edit buffer, so the
//! composition is shown by placing it **in the buffer** (replacing the
//! selection) without an undo step or change callback, and taking it out again
//! before anything real happens: a commit first restores the replaced
//! selection and then inserts through the ordinary `insert_str`, so the undo
//! step and `on_change` are exactly those of typing the committed text, and a
//! cancelled composition leaves the original text and selection. While a
//! composition is showing, `text()` and a bound edit state include it.
//! A read-only area (`read_only.rs`) takes no commit and no composition.
//! Split out of `text_area.rs` (800-line cap).

use super::*;
use crate::ime::Preedit;

/// A composition placed in the buffer: where it starts, its length in bytes,
/// the selection text it displaced, and the preedit it shows.
#[derive(Clone, Debug)]
pub(super) struct Composition {
    /// The buffer's content epoch once the preedit was placed; a different
    /// epoch means someone wrote the buffer since and the range is stale.
    pub(super) epoch: u64,
    start: usize,
    len: usize,
    replaced: String,
    preedit: Preedit,
}

impl TextArea {
    /// The composition currently shown inline, if an input method is
    /// composing into this area.
    pub fn preedit(&self) -> Option<&Preedit> {
        self.composition.as_ref().map(|c| &c.preedit)
    }

    /// Take the composition out of the buffer. With `restore`, put back the
    /// selection it displaced, selected as it was (a cancelled composition);
    /// without, leave the caret where the composition began (a commit is about
    /// to insert there).
    pub(super) fn end_composition(&mut self, restore: bool) {
        self.drop_stale_composition();
        let Some(c) = self.composition.take() else {
            return;
        };
        let journal = {
            let mut st = self.edit.borrow_mut();
            let from = st.epoch;
            let end = (c.start + c.len).min(st.text.len());
            let start = c.start.min(end);
            let shown = st.text.get(start..end).unwrap_or("").to_string();
            st.text.replace_range(start..end, "");
            st.cursor = start;
            st.anchor = start;
            if restore {
                st.text.insert_str(start, &c.replaced);
                st.anchor = start;
                st.cursor = start + c.replaced.len();
            }
            st.note_text_change();
            let inserted = if restore { c.replaced.len() } else { 0 };
            (from, st.epoch, (start, shown.len(), inserted), shown)
        };
        self.journal_ime_edit(journal);
        self.mark_dirty();
    }

    /// Tell the edit journal (`edit_journal.rs`) of a change a composition
    /// made, `(from, to, span, removed)`: the history does not record it,
    /// but the line index and word wrap follow it from there.
    fn journal_ime_edit(
        &self,
        (from, to, span, removed): (u64, u64, (usize, usize, usize), String),
    ) {
        if let Some(mut inner) = self.history.try_inner_mut() {
            if Rc::ptr_eq(&inner.edit, &self.edit) {
                inner
                    .undo
                    .journal_edit(from, to, vec![span], Some(&removed));
            }
        }
    }

    /// Forget a composition whose range no longer describes the buffer
    /// (someone wrote it since the preedit was placed), without touching the
    /// text: the write stands, and nothing of the stale range is deleted.
    pub(super) fn drop_stale_composition(&mut self) {
        let epoch = self.edit.borrow().epoch;
        if self.composition.as_ref().is_some_and(|c| c.epoch != epoch) {
            self.composition = None;
            self.mark_dirty();
        }
    }

    /// The committed text: the buffer with any composition taken out (and
    /// the selection it displaced put back). What the widget reports as its
    /// text ([`Widget::text_input_value`]); [`TextArea::text`] includes the
    /// composition.
    pub(super) fn committed_text(&self) -> String {
        let st = self.edit.borrow();
        match &self.composition {
            Some(c) => {
                let end = (c.start + c.len).min(st.text.len());
                let start = c.start.min(end);
                let mut text = st.text.clone();
                text.replace_range(start..end, &c.replaced);
                text
            }
            None => st.text.clone(),
        }
    }

    /// [`committed_text`](Self::committed_text) and the caret in it: where the
    /// composition starts while one is showing (a stale one counts as none,
    /// as [`drop_stale_composition`](Self::drop_stale_composition) would
    /// treat it). What the line clipboard's Copy reads, so it never copies
    /// uncommitted preedit text (`line_clipboard.rs`).
    pub(super) fn committed_text_and_caret(&self) -> (String, usize) {
        let st = self.edit.borrow();
        match self.composition.as_ref().filter(|c| c.epoch == st.epoch) {
            Some(c) => {
                drop(st);
                (self.committed_text(), c.start)
            }
            None => (st.text.clone(), st.cursor),
        }
    }

    /// The committed text before the caret, or before the selection or the
    /// composition (which input replaces): what the on-screen keyboard's
    /// dictation reads ([`Widget::text_before_caret`]).
    pub(super) fn text_up_to_caret(&self) -> Option<String> {
        let st = self.edit.borrow();
        let caret = match &self.composition {
            Some(c) => c.start,
            None => super::caret_api::settled_range(&st).0,
        };
        st.text.get(..caret.min(st.text.len())).map(str::to_string)
    }

    /// How long the [`committed_text`](Self::committed_text) is, in bytes.
    pub(super) fn committed_len(&self) -> usize {
        let len = self.edit.borrow().text.len();
        self.composition
            .as_ref()
            .map_or(len, |c| (len + c.replaced.len()).saturating_sub(c.len))
    }

    /// Take over a dictation from the area this one replaced
    /// ([`Widget::resume_text_input`]): caret at byte `caret`, `composition`
    /// shown there. With `in_text` the shared buffer already holds it there
    /// (the old area's composition): it is adopted as this area's, with no
    /// change to the text.
    pub(super) fn resume_composition(
        &mut self,
        caret: usize,
        composition: &str,
        in_text: bool,
    ) -> bool {
        if self.composition.is_some() || self.read_only {
            return false;
        }
        let fits = {
            let st = self.edit.borrow();
            st.text.is_char_boundary(caret)
                && (!in_text || st.text.get(caret..caret + composition.len()) == Some(composition))
        };
        if !fits {
            return false;
        }
        let end = composition.len();
        let Some(preedit) = Preedit::from_event(composition, Some((end, end))) else {
            let mut st = self.edit.borrow_mut();
            st.cursor = caret;
            st.anchor = caret;
            drop(st);
            self.after_ime_edit();
            return true;
        };
        if in_text {
            {
                let mut st = self.edit.borrow_mut();
                st.cursor = caret + end;
                st.anchor = caret + end;
            }
            let epoch = self.edit.borrow().epoch;
            self.composition = Some(Composition {
                epoch,
                start: caret,
                len: end,
                replaced: String::new(),
                preedit,
            });
            self.mark_dirty();
            self.after_ime_edit();
            return true;
        }
        {
            let mut st = self.edit.borrow_mut();
            st.cursor = caret;
            st.anchor = caret;
        }
        let event = Event::ImePreedit {
            text: composition.to_string(),
            cursor: Some((end, end)),
        };
        self.handle_ime_event(&event);
        true
    }

    /// Handle [`Event::TextInput`] / [`Event::ImePreedit`]; `None` for any
    /// other event.
    pub(super) fn handle_ime_event(&mut self, event: &Event) -> Option<EventResult> {
        if self.read_only {
            return matches!(event, Event::TextInput { .. } | Event::ImePreedit { .. })
                .then_some(EventResult::Ignored);
        }
        if matches!(event, Event::TextInput { .. } | Event::ImePreedit { .. }) {
            self.drop_stale_composition();
        }
        match event {
            Event::TextInput { text } => {
                // Restore the displaced selection, then insert over it: one
                // undo step that brings the selection back.
                self.end_composition(true);
                self.insert_str(text);
                self.after_ime_edit();
                Some(EventResult::Consumed)
            }
            Event::ImePreedit { text, cursor } => {
                let Some(preedit) = Preedit::from_event(text, *cursor) else {
                    self.end_composition(true);
                    self.after_ime_edit();
                    return Some(EventResult::Consumed);
                };
                // Continue the composition's anchor, or start one at the
                // selection. Taking the selection out moves no epoch: the
                // insert below does, for both.
                let (start, replaced, taken) = match self.composition.clone() {
                    Some(c) => {
                        self.end_composition(false);
                        (c.start, c.replaced, String::new())
                    }
                    None => {
                        let mut st = self.edit.borrow_mut();
                        let (lo, hi) = super::caret_api::settled_range(&st);
                        let replaced = st.text[lo..hi].to_string();
                        st.text.replace_range(lo..hi, "");
                        (lo, replaced.clone(), replaced)
                    }
                };
                let journal = {
                    let mut st = self.edit.borrow_mut();
                    let from = st.epoch;
                    st.text.insert_str(start, &preedit.text);
                    let caret = start + preedit.cursor.map_or(preedit.text.len(), |(a, _)| a);
                    st.cursor = caret;
                    st.anchor = caret;
                    st.note_text_change();
                    (
                        from,
                        st.epoch,
                        (start, taken.len(), preedit.text.len()),
                        taken,
                    )
                };
                self.journal_ime_edit(journal);
                let epoch = self.edit.borrow().epoch;
                self.composition = Some(Composition {
                    epoch,
                    start,
                    len: preedit.text.len(),
                    replaced,
                    preedit,
                });
                self.mark_dirty();
                self.after_ime_edit();
                Some(EventResult::Consumed)
            }
            _ => None,
        }
    }

    /// Keep the caret on screen and visible, as after any keypress.
    fn after_ime_edit(&mut self) {
        self.ensure_cursor_visible();
        self.focus_time = Some(crate::clock::now());
        crate::animation::request_draw();
    }

    /// Underline the composition on every visual line it spans (a heavier line
    /// under the input method's active range). Drawn in `paint_overlay`, after
    /// the cached bitmap, clamped to the padded inner rect like the caret.
    pub(super) fn paint_preedit_underline(&self, ctx: &mut dyn DrawCtx) {
        let Some(c) = &self.composition else { return };
        let (start, end) = (c.start, c.start + c.len);
        let inner_lo = self.padding;
        let inner_hi = (self.bounds.height - self.padding).max(inner_lo);
        let v = ctx.visuals();
        ctx.set_stroke_color(self.theme.cursor_color.unwrap_or(v.text_color));
        let heavy = c.preedit.cursor.filter(|(a, b)| a != b);
        // The rows the composition meets, looked up rather than walked.
        let spans: Vec<(usize, usize)> = {
            let rows = self.rows();
            let (first, past) = (
                rows.first_ending_at_or_after(start),
                rows.first_starting_at_or_after(end),
            );
            rows.range(first..past.max(first))
                .map(|r| (r.start, r.end))
                .collect()
        };
        for (row_start, row_end) in spans {
            let (a, b) = (start.max(row_start), end.min(row_end));
            if a >= b {
                continue;
            }
            let p0 = self.pos_for_cursor(a);
            let p1 = self.pos_for_cursor(b);
            let y = p0.y + 2.0;
            if y < inner_lo || y > inner_hi {
                continue;
            }
            ctx.set_line_width(1.0);
            ctx.begin_path();
            ctx.move_to(p0.x, y);
            ctx.line_to(p1.x, y);
            ctx.stroke();
            if let Some((ha, hb)) = heavy {
                let (ha, hb) = ((start + ha).max(a), (start + hb).min(b));
                if ha < hb {
                    ctx.set_line_width(2.5);
                    ctx.begin_path();
                    ctx.move_to(self.pos_for_cursor(ha).x, y);
                    ctx.line_to(self.pos_for_cursor(hb).x, y);
                    ctx.stroke();
                }
            }
        }
    }
}
