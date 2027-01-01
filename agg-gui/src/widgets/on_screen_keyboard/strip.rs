//! The suggestion strip's content: which words its three slots show for
//! the word being typed, what a tap on one does, and the one suggestion
//! engine the app shares ([`super::suggest`]). Where the strip sits and how
//! it draws is [`super::strip_paint`].
//!
//! ## When it shows
//!
//! A field gets the strip's row when it takes text (not the numeric pad)
//! and isn't a password field, as on the phones;
//! `KeyboardState::strip_field` records that on focus. The row is then part
//! of the keyboard's height for as long as that field has focus, empty or
//! not, so the keyboard never changes height while the user types (both
//! phones keep their bar up and blank between words). Words fill it only
//! when the field wants suggestions
//! ([`TextInputHints::autocorrect`](super::TextInputHints::autocorrect)); a
//! field that turns them off (a name, a formula) keeps the row blank, so
//! moving between text fields never changes the keyboard's height either.
//!
//! ## What fills it
//!
//! Only typing on the on-screen keyboard. The App hands the field's word
//! before the caret ([`Widget::caret_word`](crate::widget::Widget::caret_word))
//! to [`refresh`] after it runs the keyboard's queued keys
//! and caret operations (`widget/app/keyboard_caret.rs`); a key from a
//! physical keyboard, platform text and dictation clear the strip instead
//! ([`clear`]), and nothing fills it while the keyboard is down or a
//! dictation runs. The engine is asked only when the word before the caret
//! changes, and not while a held Backspace repeats: a search costs up to a
//! few milliseconds on a phone, and nobody reads words that change 20 times
//! a second. The strip is blank then and fills when the hold ends. No word (just after a space) leaves the strip blank: there is
//! no next-word prediction.
//!
//! ## Slot order
//!
//! Both phones put their strongest guess in the middle slot:
//! - **iPhone**: while an autocorrect is pending (the word will be replaced
//!   when the user types a space), the left slot holds the typed word in
//!   quotes ("teh"), so the user can keep it, the middle the correction in
//!   bold and the right the next suggestion. Otherwise the best word is in
//!   the middle, the second on the left and the third on the right. The
//!   iPhone also quotes the typed text in other states; it is shown here
//!   only when there is a replacement to refuse, the one case where keeping
//!   the typed word differs from typing a space.
//! - **Gboard**: the best word in the middle (in bold when it is the
//!   autocorrect), the second on the left and the third on the right.
//!
//! ## A tap
//!
//! A word replaces the word before the caret and adds a space, as one edit
//! in the field ([`CaretOp::ApplySuggestion`](super::caret_ops::CaretOp)),
//! so one undo gives the typed word back with the caret after it. The
//! quoted word adds only the space and learns the word, so it is never
//! corrected again; the app is told the learned words changed
//! ([`on_learned_words_changed`]). The App applies either only while the
//! field still has that word right before a collapsed caret
//! (`widget/app/keyboard_caret.rs`); otherwise the tap does nothing.
//!
//! ## Staying true to the field
//!
//! The strip shows words only for the word right before a collapsed caret
//! with no word character after it (a caret inside "wor|ld" gets none). As
//! each frame starts the App checks the field still has that word there
//! ([`validate`]); a tap in the field, an undo or an edit by the app that
//! changes it blanks the strip. A field the app rebuilds in place keeps its
//! strip; a focus move blanks it.
//!
//! ## Autocorrect
//!
//! [`current_suggestions`] holds the engine's latest answer; its
//! `autocorrect` word is what a space, punctuation or Enter puts in place of
//! the typed word (`autocorrect.rs`).
//!
//! The engine, its vocabulary and the learned words belong to the UI
//! thread, like the keyboard: call the public functions there.

use std::cell::RefCell;

use super::caret_ops::{self, CaretOp};
use super::layouts::LayoutFamily;
use super::state::{with_state_mut, with_state_ref};
use super::suggest::{SuggestionEngine, Suggestions};
use crate::widget::CaretWord;

/// One slot of the strip.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) enum Slot {
    /// Nothing to show; the slot still takes touches and does nothing.
    #[default]
    Empty,
    /// The typed word, drawn in quotes: tapping keeps it.
    Keep(String),
    /// A suggested word; `bold` when it is the pending autocorrect.
    Word { word: String, bold: bool },
}

impl Slot {
    /// The text the slot draws.
    pub(super) fn label(&self) -> Option<String> {
        match self {
            Slot::Empty => None,
            Slot::Keep(word) => Some(format!("\u{201C}{word}\u{201D}")),
            Slot::Word { word, .. } => Some(word.clone()),
        }
    }

    /// Whether the slot draws in bold.
    pub(super) fn bold(&self) -> bool {
        matches!(self, Slot::Word { bold: true, .. })
    }
}

/// The strip's content: the word it was computed for, the engine's answer
/// and the three slots, left to right.
#[derive(Debug, Default)]
struct StripContent {
    word: String,
    suggestions: Suggestions,
    slots: [Slot; 3],
}

type LearnedListener = Box<dyn Fn(&str)>;

thread_local! {
    static CONTENT: RefCell<StripContent> = RefCell::new(StripContent::default());
    static ENGINE: RefCell<Option<SuggestionEngine>> = const { RefCell::new(None) };
    static LEARNED_LISTENERS: RefCell<Vec<LearnedListener>> = RefCell::new(Vec::new());
}

/// Run `f` on the app's engine, parsing the word list on first use.
fn with_engine<R>(f: impl FnOnce(&mut SuggestionEngine) -> R) -> R {
    ENGINE.with(|e| f(e.borrow_mut().get_or_insert_with(SuggestionEngine::english)))
}

/// Parse the word list now (a few milliseconds the first time), as the
/// keyboard opens for a field with suggestions, so the first letter typed
/// doesn't wait for it.
pub(super) fn warm_engine() {
    with_engine(|_| ());
}

/// Add words the app's users type ("chamfer", "infill"): suggested and
/// never autocorrected, but not saved with the learned words. Supply them
/// again each run. Returns how many were new. UI thread only.
pub fn add_suggestion_vocabulary<'a>(words: impl IntoIterator<Item = &'a str>) -> usize {
    with_engine(|e| e.add_vocabulary(words))
}

/// Restore the user's learned words, as [`export_learned_words`] wrote them
/// (one per line). Returns how many were new. Does not call the
/// [`on_learned_words_changed`] listeners: the app already has this text.
/// UI thread only.
pub fn import_learned_words(text: &str) -> usize {
    with_engine(|e| e.import_learned(text))
}

/// The user's learned words, one per line: the text to store and hand back
/// to [`import_learned_words`] next run. UI thread only.
pub fn export_learned_words() -> String {
    with_engine(|e| e.export_learned())
}

/// Call `listener` with [`export_learned_words`]'s text each time the user
/// teaches the keyboard a word (keeping the typed word from the strip), so
/// the app saves it then instead of polling. UI thread only.
pub fn on_learned_words_changed(listener: impl Fn(&str) + 'static) {
    LEARNED_LISTENERS.with(|l| l.borrow_mut().push(Box::new(listener)));
}

fn notify_learned() {
    let text = export_learned_words();
    // Taken out while they run, so a listener may register another.
    let listeners = LEARNED_LISTENERS.with(|l| std::mem::take(&mut *l.borrow_mut()));
    for listener in &listeners {
        listener(&text);
    }
    LEARNED_LISTENERS.with(|l| {
        let mut current = l.borrow_mut();
        let added = std::mem::take(&mut *current);
        *current = listeners;
        current.extend(added);
    });
}

/// The engine's answer for the word the strip shows now (empty when the
/// strip is blank): its words and the pending autocorrect the space key
/// applies.
pub fn current_suggestions() -> Suggestions {
    CONTENT.with(|c| c.borrow().suggestions.clone())
}

/// The word the strip's suggestions are for (empty when it is blank).
pub(super) fn current_word() -> String {
    CONTENT.with(|c| c.borrow().word.clone())
}

/// The three slots, left to right.
pub(super) fn slots() -> [Slot; 3] {
    CONTENT.with(|c| c.borrow().slots.clone())
}

/// Blank the strip: focus moved, or text arrived some other way than the
/// on-screen keyboard (a physical key, platform text, dictation).
pub(crate) fn clear() {
    super::autocorrect::forget();
    let had = CONTENT.with(|c| {
        let mut c = c.borrow_mut();
        let had = !c.word.is_empty();
        *c = StripContent::default();
        had
    });
    if had {
        crate::animation::request_draw();
    }
}

/// The focused field has a strip and the keyboard is up to show it.
fn strip_live() -> bool {
    with_state_ref(|s| {
        s.enabled
            && s.strip_field
            && s.hints.autocorrect
            && s.text_input_focused
            && s.slide.target() > 0.5
    })
}

/// The word the strip may offer suggestions for: the one before the
/// caret, when nothing is selected and the caret isn't inside a word.
pub(crate) fn strip_word(caret: &CaretWord) -> Option<&str> {
    let inside_word = caret.next.is_some_and(is_word_char);
    (caret.collapsed && !inside_word).then_some(caret.word.as_str())
}

/// A letter, digit or apostrophe: a caret before one is inside a word.
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '\'' || c == '\u{2019}'
}

/// Whether the strip shows anything.
pub(crate) fn is_showing() -> bool {
    CONTENT.with(|c| !c.borrow().word.is_empty())
}

/// The strip's word is no longer what the field has before its caret (a
/// tap in the field, an undo, the app's own edit): blank it. Called by the
/// App as each frame starts, while the strip shows something; `None` when
/// no text widget has focus.
pub(crate) fn validate(caret: Option<&CaretWord>) {
    let word = caret.and_then(strip_word);
    if word != Some(current_word().as_str()) {
        clear();
    }
}

/// Whether slot `index` shows nothing: a tap there is like one on the inert
/// toolbar.
pub(super) fn slot_is_empty(index: usize) -> bool {
    CONTENT.with(|c| {
        c.borrow()
            .slots
            .get(index)
            .is_none_or(|s| *s == Slot::Empty)
    })
}

/// The user took back an autocorrect of `word` (`autocorrect.rs`): learn
/// it and tell the app.
pub(crate) fn undo_learned(word: &str) {
    if with_engine(|e| e.undo_autocorrect(word)) {
        notify_learned();
    }
}

/// The user kept the typed `word` (the iPhone's quoted slot), and the field
/// took it: learn it and tell the app.
pub(crate) fn learn_kept(word: &str) {
    if with_engine(|e| e.learn(word)) {
        notify_learned();
    }
}

/// Fill the strip for the focused field's caret, after the on-screen
/// keyboard typed into it or moved its caret. Asks the engine only when the
/// word before the caret changed.
pub(crate) fn refresh(caret: &CaretWord) {
    let word = match strip_word(caret) {
        Some(word) if strip_live() && !super::voice_session::is_dictating() => word,
        _ => {
            clear();
            return;
        }
    };
    if CONTENT.with(|c| c.borrow().word == word) {
        return;
    }
    let suggestions = if word.is_empty() {
        Suggestions::default()
    } else {
        with_engine(|e| e.suggest(word))
    };
    let family = LayoutFamily::for_profile(crate::input_profile::current_input_profile());
    let slots = arrange(family, word, &suggestions);
    CONTENT.with(|c| {
        *c.borrow_mut() = StripContent {
            word: word.to_string(),
            suggestions,
            slots,
        }
    });
    crate::animation::request_draw();
}

/// The three slots, left to right, for `typed` and the engine's answer on
/// `family`'s keyboard (see the module header).
pub(super) fn arrange(family: LayoutFamily, typed: &str, s: &Suggestions) -> [Slot; 3] {
    let word = |i: usize| {
        s.items.get(i).map_or(Slot::Empty, |item| Slot::Word {
            word: item.word.clone(),
            bold: i == 0 && s.autocorrect.as_deref() == Some(item.word.as_str()),
        })
    };
    if family == LayoutFamily::Ios && s.autocorrect.is_some() && !typed.is_empty() {
        return [Slot::Keep(typed.to_string()), word(0), word(1)];
    }
    [word(1), word(0), word(2)]
}

/// The user tapped slot `index`: queue the edit for the focused field.
pub(super) fn tap(index: usize) {
    let (typed, slot) = CONTENT.with(|c| {
        let c = c.borrow();
        (
            c.word.clone(),
            c.slots.get(index).cloned().unwrap_or_default(),
        )
    });
    match slot {
        Slot::Empty => return,
        Slot::Word { word, .. } => caret_ops::push(CaretOp::ApplySuggestion {
            typed,
            replacement: Some(word),
        }),
        Slot::Keep(word) => caret_ops::push(CaretOp::ApplySuggestion {
            typed: word,
            replacement: None,
        }),
    }
    // A one-shot Shift is spent on the word, as a typed letter spends it.
    with_state_mut(|s| {
        if s.current_layer == super::layouts::Layer::Shifted && !s.caps_lock {
            s.current_layer = super::layouts::Layer::Letters;
        }
    });
}

#[cfg(test)]
pub(super) fn reset() {
    CONTENT.with(|c| *c.borrow_mut() = StripContent::default());
    ENGINE.with(|e| *e.borrow_mut() = None);
    LEARNED_LISTENERS.with(|l| l.borrow_mut().clear());
}
