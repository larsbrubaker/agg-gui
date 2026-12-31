//! Running the on-screen keyboard's caret operations on [`App`]: the steps,
//! snapshot, restore and delete a caret gesture (the space-bar slide, the
//! Backspace slide, the iPhone trackpad) queues in
//! `widgets/on_screen_keyboard/caret_ops.rs`, run against the focused widget
//! with the answers the gesture needs.
//!
//! A step is an arrow key through [`App::on_key_down`], like any key, so
//! every text widget follows; the App compares the focused widget's
//! [`Widget::text_selection`] before and after to answer whether it moved
//! the caret. A line step reaches only a multi-line widget
//! ([`Widget::is_multi_line_text`]). The snapshot remembers the widget it
//! was taken in (its focus path); once focus moves to another widget, the
//! gesture's steps, restore and delete go nowhere. A suggestion strip tap
//! applies only while the field still has the strip's word before a
//! collapsed caret, through the widget's own one-edit
//! [`Widget::replace_before_caret`] where it has one. After the queue runs,
//! the field's caret refills the suggestion strip
//! (`on_screen_keyboard/strip.rs`); keys from anywhere else blank it
//! (`keyboard.rs`), and as each frame starts a strip whose word the field no
//! longer has goes blank ([`App::validate_suggestions`]). Autocorrect's
//! correction and its Backspace undo run here too
//! (`on_screen_keyboard/autocorrect.rs`). Split out of `keyboard.rs`
//! beside the typed-key drain it runs with.

use std::cell::Cell;

use super::tree_paths::{widget_at_path, widget_at_path_ref};
use crate::event::{Event, Key, Modifiers};
use crate::widget::{App, CaretWord, TextSelection, Widget};
use crate::widgets::on_screen_keyboard as osk;
use crate::widgets::on_screen_keyboard::caret_ops::{self, CaretOp, StepKind};

impl App {
    /// Run the keyboard's queued caret operations, then its typed keys, in
    /// the focused widget. A dictation's committed text goes first: a
    /// gesture that ended the dictation snapshots the field after its words.
    pub(super) fn dispatch_keyboard_queue(&mut self) {
        self.deliver_voice_text();
        let ops = caret_ops::drain();
        let keys = crate::widgets::on_screen_keyboard::drain_synthetic_keys();
        if ops.is_empty() && keys.is_empty() {
            // A hold that put the suggestions off has ended: work them out
            // now, before the next key asks for an autocorrect.
            if SUGGESTIONS_DUE.with(|d| d.get()) && !osk::is_repeating() {
                self.refresh_strip();
            }
            return;
        }
        ON_SCREEN_DISPATCH.with(|d| d.set(true));
        for op in ops {
            self.run_caret_op(op);
        }
        for (key, mods) in keys {
            self.on_key_down(key, mods);
        }
        ON_SCREEN_DISPATCH.with(|d| d.set(false));
        // A gesture's restore puts a selection back without a key.
        self.remember_told_selection();
        self.refresh_strip();
    }

    /// Fill the suggestion strip for the field's caret; while a held
    /// Backspace repeats, blank it and leave the search until the hold ends.
    fn refresh_strip(&self) {
        let repeating = osk::is_repeating();
        SUGGESTIONS_DUE.with(|d| d.set(repeating));
        match self.focused_caret() {
            Some(caret) if !repeating => osk::refresh_suggestions(&caret),
            _ => osk::clear_suggestions(),
        }
    }

    /// As a frame starts: blank the suggestion strip when the focused field
    /// no longer has its word before the caret (a tap in the field, an undo,
    /// the app's own edit), and drop an autocorrect's undo when the caret
    /// moved since. Reads only the word before the caret
    /// ([`Widget::caret_word`]), and only while there is something to check.
    pub(super) fn validate_suggestions(&self) {
        if osk::autocorrect_undo_pending() {
            let selection = self.focused_widget().and_then(|w| w.text_selection());
            osk::autocorrect_still_valid(selection);
        }
        if osk::suggestions_showing() {
            osk::validate_suggestions(self.focused_caret().as_ref());
        }
    }

    /// The focused text widget's word before its caret, the character after
    /// it and whether nothing is selected; `None` without a focused text
    /// widget.
    fn focused_caret(&self) -> Option<CaretWord> {
        self.focused_widget()
            .filter(|w| w.accepts_text_input())?
            .caret_word()
    }

    /// A key reached the focused field: unless the on-screen keyboard sent
    /// it, it came from a physical keyboard, and the suggestion strip, which
    /// only follows on-screen typing, goes blank.
    pub(super) fn note_key_for_suggestions(&self) {
        if !ON_SCREEN_DISPATCH.with(|d| d.get()) {
            osk::clear_suggestions();
        }
    }

    /// Whether the focused field has `typed` right before a collapsed caret
    /// with no word character after it.
    fn caret_after_word(&self, typed: &str) -> bool {
        !typed.is_empty()
            && self
                .focused_caret()
                .is_some_and(|c| osk::strip_word(&c) == Some(typed))
    }

    /// A suggestion strip tap: put `replacement` and a space in place of
    /// `typed`, or keep `typed` with a space after it and learn it. Only
    /// while the field still has `typed` right before a collapsed caret
    /// with no word character after it; otherwise nothing.
    fn apply_suggestion(&mut self, typed: &str, replacement: Option<&str>) {
        if !self.caret_after_word(typed) {
            return; // the field changed since the strip was filled
        }
        match replacement {
            Some(word) => {
                self.replace_before_caret(typed, &format!("{word} "));
            }
            None => {
                self.dispatch_text_event(Event::TextInput { text: " ".into() });
                osk::learn_kept_word(typed);
            }
        }
    }

    /// Autocorrect: `fix` and `separator` in place of `typed` as one edit,
    /// remembered for a Backspace to take back; just the separator when the
    /// field no longer has `typed` before its caret.
    fn autocorrect(&mut self, typed: &str, fix: &str, separator: Option<String>) {
        if !self.caret_after_word(typed) {
            if let Some(sep) = separator {
                for c in sep.chars() {
                    self.on_key_down(Key::Char(c), Modifiers::default());
                }
            }
            return;
        }
        let sep = separator.clone().unwrap_or_default();
        if !self.replace_before_caret(typed, &format!("{fix}{sep}")) {
            // The field refused the correction: type the separator alone.
            for c in sep.chars() {
                self.on_key_down(Key::Char(c), Modifiers::default());
            }
            return;
        }
        if separator.is_some() {
            osk::note_autocorrect(osk::Correction {
                typed: typed.to_string(),
                fix: fix.to_string(),
                separator: sep,
                selection: self.focused_widget().and_then(|w| w.text_selection()),
            });
        }
    }

    /// Backspace right after an autocorrect: `typed` back in place of `fix`,
    /// the separator kept, and the word learned; a plain Backspace when the
    /// field no longer ends with the correction before its caret.
    fn undo_autocorrect(&mut self, typed: &str, fix: &str, separator: &str) {
        let tail = format!("{fix}{separator}");
        let ends = self.focused_widget().is_some_and(|w| {
            w.text_selection().is_none_or(|s| s.anchor == s.caret)
                && w.text_before_caret().is_some_and(|b| b.ends_with(&tail))
        });
        if !ends {
            self.on_key_down(Key::Backspace, Modifiers::default());
            return;
        }
        if self.replace_before_caret(&tail, &format!("{typed}{separator}")) {
            osk::learn_undone_autocorrect(typed);
        } else {
            self.on_key_down(Key::Backspace, Modifiers::default());
        }
    }

    /// Put `text` in place of `old`, the text right before a collapsed
    /// caret: through the widget's own one-edit replacement; else select
    /// `old` (by byte offsets, where the widget's caret is the byte length
    /// of the text before it) and type over it; else Backspace it away
    /// first. Returns whether the text changed: a field whose filter
    /// refuses `text` keeps its text, with the caret put back after `old`.
    fn replace_before_caret(&mut self, old: &str, text: &str) -> bool {
        let n = old.len();
        let Some(w) = self.focused_widget_mut() else {
            return false;
        };
        if w.replace_before_caret(n, text) {
            return true;
        }
        let value = w.text_input_value();
        let before_len = w.text_before_caret().map(|b| b.len());
        let selected = match (w.text_selection(), before_len) {
            (Some(s), Some(len)) if s.caret == len && n <= len => {
                w.set_text_selection(TextSelection::new(len - n, len))
            }
            _ => false,
        };
        if !selected {
            for _ in old.chars() {
                self.on_key_down(Key::Backspace, Modifiers::default());
            }
        }
        self.dispatch_text_event(Event::TextInput {
            text: text.to_string(),
        });
        let Some(w) = self.focused_widget_mut() else {
            return false;
        };
        let changed = w.text_input_value() != value;
        if !changed && selected {
            if let Some(len) = before_len {
                w.set_text_selection(TextSelection::new(len, len));
            }
        }
        changed
    }

    fn run_caret_op(&mut self, op: CaretOp) {
        // The focus path may name a widget the app has since replaced.
        self.resolve_tracked_paths();
        // A gesture's caret work belongs to the widget its snapshot was
        // taken in: if focus has moved to another since, it goes nowhere
        // (the lift deletes nothing there, a cancel restores nothing there).
        let moved_away = caret_ops::owner().is_some_and(|o| self.focus.as_ref() != Some(&o));
        match op {
            CaretOp::Snapshot => {
                // Only a selection the widget can also put back is kept
                // (putting back the selection it has, which must change
                // nothing, is the proof); otherwise the gesture falls back to
                // the inverse keys.
                let restorable = self.focused_widget_mut().and_then(|w| {
                    let selection = w.text_selection()?;
                    w.set_text_selection(selection).then_some(selection)
                });
                caret_ops::record_snapshot(restorable);
                caret_ops::record_owner(self.focus.clone());
            }
            CaretOp::EndGesture => {
                caret_ops::record_snapshot(None);
                caret_ops::record_owner(None);
            }
            CaretOp::Step { kind, .. } if moved_away => caret_ops::report_step(kind, false),
            CaretOp::Restore { .. } | CaretOp::DeleteSelection if moved_away => {}
            CaretOp::ApplySuggestion { typed, replacement } => {
                self.apply_suggestion(&typed, replacement.as_deref())
            }
            CaretOp::Autocorrect {
                typed,
                fix,
                separator,
            } => self.autocorrect(&typed, &fix, separator),
            CaretOp::UndoAutocorrect {
                typed,
                fix,
                separator,
            } => self.undo_autocorrect(&typed, &fix, &separator),
            CaretOp::Restore { give_back } => match caret_ops::snapshot() {
                Some(selection) => {
                    if let Some(w) = self.focused_widget_mut() {
                        w.set_text_selection(selection);
                    }
                }
                None => {
                    let (key, mods) = caret_ops::give_back_key();
                    for _ in 0..give_back {
                        self.on_key_down(key.clone(), mods);
                    }
                }
            },
            CaretOp::DeleteSelection => self.on_key_down(Key::Backspace, Modifiers::default()),
            CaretOp::Step { key, mods, kind } => {
                let moved = self.run_step(key, mods, kind);
                caret_ops::report_step(kind, moved);
            }
        }
    }

    /// Send one step's key; whether it moved the caret. A widget that can't
    /// report its selection is taken at its word.
    fn run_step(&mut self, key: Key, mods: Modifiers, kind: StepKind) -> bool {
        let multi_line = self
            .focused_widget()
            .is_some_and(|w| w.is_multi_line_text());
        if kind == StepKind::Line && !multi_line {
            // A one-line field may take Up / Down for something else.
            return false;
        }
        let before = self.focused_widget().and_then(|w| w.text_selection());
        self.on_key_down(key, mods);
        let after = self.focused_widget().and_then(|w| w.text_selection());
        before.is_none() || before != after
    }

    fn focused_widget(&self) -> Option<&dyn Widget> {
        widget_at_path_ref(self.root.as_ref(), self.focus.as_deref()?)
    }

    fn focused_widget_mut(&mut self) -> Option<&mut dyn Widget> {
        let path = self.focus.clone()?;
        widget_at_path(&mut self.root, &path)
    }
}

thread_local! {
    /// Set while [`App::dispatch_keyboard_queue`] runs the on-screen
    /// keyboard's keys, so they don't blank the suggestion strip.
    static ON_SCREEN_DISPATCH: Cell<bool> = const { Cell::new(false) };
    /// A held Backspace changed the field and the strip hasn't followed yet
    /// ([`App::refresh_strip`]).
    static SUGGESTIONS_DUE: Cell<bool> = const { Cell::new(false) };
}
