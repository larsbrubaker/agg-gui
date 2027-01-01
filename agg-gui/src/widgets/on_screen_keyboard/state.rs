//! Module-level state for the on-screen keyboard.
//!
//! Lives in a thread-local because the keyboard is a singleton — a
//! browser tab has exactly one on-screen keyboard at any time, and the
//! WASM target is single-threaded anyway. Native targets that want a
//! distinct keyboard per window would have to wrap this state in a
//! struct owned by the App; we don't ship that yet.

use std::cell::RefCell;
use std::time::Duration;
use web_time::Instant;

use crate::animation::Tween;

use super::alternates::AlternatesPopup;
use super::cursor_slide::CursorGesture;
use super::enter_action::TextInputHints;
use super::key::PaintedKey;
use super::layouts::Layer;

/// Slide animation duration (seconds). Tuned to feel like an OS keyboard
/// raise — fast enough to not feel laggy, slow enough to register as a
/// transition rather than a snap.
pub const SLIDE_DURATION_SECS: f64 = 0.22;

/// All mutable state owned by the keyboard module.
///
/// Kept private to the module so callers can't accidentally diverge from
/// the controlled-mutation rules (e.g. retargeting the tween *also*
/// requires `request_draw` to wake the event loop).
pub struct KeyboardState {
    /// Host opted in via [`super::set_enabled`]. Defaults to `false` so
    /// desktop apps that never call it see no keyboard.
    pub enabled: bool,
    /// Set by [`super::set_text_input_focused`] when the focused widget
    /// reports `accepts_text_input`.
    pub text_input_focused: bool,
    /// Slide animation. Value in `[0.0, 1.0]` interprets as
    /// "fraction of the keyboard panel visible from the bottom".
    pub slide: Tween,
    /// Active layer (lowercase letters / shifted letters / numbers /
    /// symbols).
    pub current_layer: Layer,
    /// Painted keys from the most recent paint pass. Used for tap
    /// hit-testing. Coordinates are in the same Y-up viewport space the
    /// paint pass uses.
    pub last_painted_keys: Vec<PaintedKey>,
    /// Height of the most recently painted panel in logical pixels.
    /// `None` until first paint. Used by [`super::occluded_height`] to
    /// report how much screen real estate the keyboard is consuming.
    pub last_panel_height: Option<f64>,
    /// Index into `last_painted_keys` of the key currently held down,
    /// if any. Cleared when the pointer is released or moves off the
    /// panel.
    pub pressed_key_index: Option<usize>,
    /// `true` between MouseDown and MouseUp on the panel — used by
    /// the move/up handlers to know they should keep consuming events.
    pub captured_pointer: bool,
    /// `true` if the user has toggled caps lock on (via double-tap
    /// shift). Holds the keyboard in the `Shifted` layer until shift
    /// is tapped again.
    pub caps_lock: bool,
    /// Most recent shift-key tap, used to detect double-tap → caps lock.
    /// Cleared after a non-shift key press or after the double-tap
    /// window expires.
    pub last_shift_tap: Option<Instant>,
    /// State machine for the held key (currently only Backspace). When
    /// set we keep firing the key every [`KeyRepeatState::PERIOD`] after an
    /// initial delay, until the pointer releases / leaves.
    pub key_repeat: Option<KeyRepeatState>,
    /// Set by [`super::dismiss`] when the user taps the keyboard's
    /// close key.  Drained once per event-loop iteration by the App
    /// (see `App::drain_keyboard_events`), which calls
    /// `set_focus(None)` so the previously-focused text field gets a
    /// `FocusLost` and the keyboard-aware lift retargets back to 0 —
    /// otherwise the keyboard panel slides down but the tree stays
    /// lifted, leaving an empty band where the keyboard used to be.
    pub dismiss_requested: bool,
    /// Host opted in via [`super::set_resizes_layout`]: while the keyboard
    /// is up the App lays the tree out in the room above it.
    pub resizes_layout: bool,
    /// Set by [`super::set_rises_for_mouse`]: a focus raises the keyboard
    /// whatever pressed last, not only a finger or a pen.
    pub rises_for_mouse: bool,
    /// The focused field's hints (its Enter action and whether it starts
    /// sentences with a capital), set on focus.
    pub hints: TextInputHints,
    /// The held key that has long-press alternates, until they open or
    /// the finger moves to another key or lifts.
    pub hold: Option<HoldState>,
    /// The open long-press alternates popup (see `alternates.rs`).
    pub alternates: Option<AlternatesPopup>,
    /// The key last released and until when it stays drawn pressed (with
    /// its preview), so a quick tap still flashes it.
    pub linger: Option<(usize, Instant)>,
    /// A press that can move the caret (the space bar, Gboard's Backspace),
    /// and the slide or trackpad it became (see `cursor_slide.rs`).
    pub cursor: Option<CursorGesture>,
    /// The focused field has the suggestion strip's row (`strip.rs`): it
    /// takes text and isn't secure. Words fill it only when the field also
    /// wants suggestions (`hints.autocorrect`). Set on focus and kept while
    /// the keyboard slides down, so its height holds.
    pub strip_field: bool,
    /// The press began on a suggestion strip slot: only such a press picks
    /// a word when it lifts (`pointer.rs`).
    pub press_on_strip: bool,
}

/// A press on a key with long-press alternates, timed from when the finger
/// arrived on it.
#[derive(Debug, Clone, Copy)]
pub struct HoldState {
    /// Index into `last_painted_keys`.
    pub key_index: usize,
    /// When the finger arrived on the key.
    pub pressed_at: Instant,
}

/// Hold-to-repeat state captured the moment the user presses a
/// repeat-eligible key (currently Backspace only). Polled at the start of
/// every layout ([`super::tick_held_keys`], from `App::layout`) so the
/// firing cadence happens in lockstep with the animation loop — no separate
/// timer thread, fully WASM-friendly.
#[derive(Debug, Clone, Copy)]
pub struct KeyRepeatState {
    /// Index into `last_painted_keys`. We re-check the key still exists
    /// and is still under the pointer each tick.
    pub key_index: usize,
    /// When the next repeat is due: [`Self::INITIAL_DELAY`] after the
    /// press, then every [`Self::PERIOD`]. It advances by whole periods, not
    /// from the frame that fired, so the rate doesn't depend on the frame rate.
    pub next_at: Instant,
    /// Repeats fired so far in this hold.
    pub fired: u32,
}

/// The timing is the Android Open Source Project keyboard's (LatinIME's
/// `config_key_repeat_start_timeout`, `config_key_repeat_interval` and
/// `DELETE_ACCELERATE_AT`), so a held Backspace feels like the phone's own.
impl KeyRepeatState {
    /// How long the user must hold before the first repeat fires.
    pub const INITIAL_DELAY: Duration = Duration::from_millis(400);
    /// Time between repeats.
    pub const PERIOD: Duration = Duration::from_millis(50);
    /// Repeats after which each one deletes two characters.
    pub const ACCELERATE_AFTER: u32 = 20;
    /// The most lateness a frame makes up for: a slow frame fires every
    /// repeat it covered, but a stall doesn't delete a burst the user
    /// couldn't see coming.
    pub const MAX_CATCH_UP: Duration = Duration::from_millis(200);

    /// A hold of the key at `key_index` that starts now.
    pub fn new(key_index: usize) -> Self {
        Self {
            key_index,
            next_at: crate::clock::now() + Self::INITIAL_DELAY,
            fired: 0,
        }
    }

    /// Fire every repeat due by `now`: how many key presses they make.
    pub fn take_due(&mut self, now: Instant) -> usize {
        if now.saturating_duration_since(self.next_at) > Self::MAX_CATCH_UP {
            self.next_at = now - Self::MAX_CATCH_UP;
        }
        let mut presses = 0;
        while self.next_at <= now {
            presses += if self.fired >= Self::ACCELERATE_AFTER {
                2
            } else {
                1
            };
            self.fired += 1;
            self.next_at += Self::PERIOD;
        }
        presses
    }
}

/// Maximum gap between two Shift taps to count as a double-tap →
/// caps lock toggle.
pub const SHIFT_DOUBLE_TAP_WINDOW: Duration = Duration::from_millis(350);

impl Default for KeyboardState {
    fn default() -> Self {
        Self {
            enabled: false,
            text_input_focused: false,
            slide: Tween::new(0.0, SLIDE_DURATION_SECS),
            current_layer: Layer::Letters,
            last_painted_keys: Vec::new(),
            last_panel_height: None,
            resizes_layout: false,
            rises_for_mouse: false,
            pressed_key_index: None,
            captured_pointer: false,
            caps_lock: false,
            last_shift_tap: None,
            key_repeat: None,
            dismiss_requested: false,
            hints: TextInputHints::default(),
            hold: None,
            alternates: None,
            linger: None,
            cursor: None,
            strip_field: false,
            press_on_strip: false,
        }
    }
}

impl KeyboardState {
    /// Current eased visible fraction. Wraps [`Tween::value`] so callers
    /// outside the module don't need a mutable borrow just to peek.
    pub fn visible_fraction(&self) -> f64 {
        self.slide.value()
    }
}

thread_local! {
    static STATE: RefCell<KeyboardState> = RefCell::new(KeyboardState::default());
}

pub fn with_state_ref<R>(f: impl FnOnce(&KeyboardState) -> R) -> R {
    STATE.with(|cell| f(&cell.borrow()))
}

pub fn with_state_mut<R>(f: impl FnOnce(&mut KeyboardState) -> R) -> R {
    STATE.with(|cell| f(&mut cell.borrow_mut()))
}
