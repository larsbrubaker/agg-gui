//! The speed of a held Backspace on the on-screen keyboard
//! (`KeyRepeatState` in `widgets/on_screen_keyboard/state.rs`), driven
//! through the real `App` on the virtual UI clock: Android's own rate, the
//! same number of deletions whatever the frame rate, twice as many a repeat
//! once the hold is long, a bounded catch-up after a stalled frame, and no
//! word suggestions worked out until the hold ends.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use super::on_screen_keyboard_strip::{
    center, field, frame, paint, painted_keys, tapped_open, type_word, KeyboardOn, FINGER, PHONE,
};
use crate::frame_policy::LayoutTracker;
use crate::input_profile::InputProfile;
use crate::widgets::on_screen_keyboard::{test_hook, KeyAction};
use crate::App;

/// Hold Backspace after `typed`, a frame every `frame_ms`, for `held_ms`
/// (still down): the app and its text.
fn hold(typed: &str, frame_ms: u64, held_ms: u64) -> (App, Rc<RefCell<String>>) {
    let text = Rc::new(RefCell::new(String::new()));
    let mut app = tapped_open(Box::new(field(&text)));
    type_word(&mut app, typed);
    let key = painted_keys()
        .into_iter()
        .find(|k| matches!(k.action, KeyAction::Backspace))
        .expect("the keyboard has Backspace");
    let at = center(key.rect);
    FINGER.down(&mut app, at.x, at.y);
    let mut t = 0;
    while t < held_ms {
        let step = frame_ms.min(held_ms - t);
        crate::clock::advance(Duration::from_millis(step));
        t += step;
        frame(&mut app);
    }
    (app, text)
}

/// How many of 80 letters a hold of `held_ms` deletes.
fn deleted(frame_ms: u64, held_ms: u64) -> usize {
    let _clock = crate::clock::scoped_virtual(None);
    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    let (_app, text) = hold(&"x".repeat(80), frame_ms, held_ms);
    let left = text.borrow().len();
    80 - left
}

#[test]
fn a_held_backspace_starts_at_400_ms_and_repeats_every_50() {
    assert_eq!(deleted(10, 390), 0, "nothing before the delay");
    assert_eq!(deleted(10, 400), 1);
    assert_eq!(deleted(10, 900), 11, "20 a second");
}

#[test]
fn the_frame_rate_does_not_slow_a_held_backspace() {
    for frame_ms in [8, 16, 33, 90] {
        assert_eq!(deleted(frame_ms, 1000), 13, "a frame every {frame_ms} ms");
    }
}

/// The shells skip layout on a frame nothing in the tree asked for, and a
/// form at rest asks for none: its held Backspace must still keep its rate.
#[test]
fn a_held_backspace_keeps_its_rate_when_the_shell_skips_layouts() {
    let _clock = crate::clock::scoped_virtual(None);
    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    let (mut app, text) = hold(&"x".repeat(80), 16, 0);
    let mut shell = LayoutTracker::new();
    let mut layouts = 0;
    let (mut t, step) = (0, 10);
    while t < 1850 {
        crate::clock::advance(Duration::from_millis(step));
        t += step;
        if shell.layout_if_needed(&mut app, PHONE) {
            layouts += 1;
        }
        paint(&mut app);
    }
    assert_eq!(80 - text.borrow().len(), 40);
    // The rate must not cost a layout on every one of the 185 frames.
    assert!(layouts < 100, "{layouts} layouts");
}

#[test]
fn a_long_hold_deletes_two_characters_a_repeat() {
    // 20 repeats by 1350 ms, then 10 more of two characters each.
    assert_eq!(deleted(16, 1350), 20);
    assert_eq!(deleted(16, 1850), 40);
}

#[test]
fn a_stalled_frame_does_not_delete_a_burst() {
    let n = deleted(3000, 3000);
    assert!((1..=5).contains(&n), "{n} deleted after a 3 s stall");
}

#[test]
fn suggestions_wait_until_the_hold_ends() {
    let _clock = crate::clock::scoped_virtual(None);
    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    // Deletes "ing" and leaves "keyboard".
    let (mut app, text) = hold("keyboarding", 16, 500);
    assert_eq!(*text.borrow(), "keyboard");
    assert_eq!(test_hook::strip_word(), "", "blank while deleting");
    FINGER.up(&mut app);
    assert_eq!(*text.borrow(), "keyboard", "the lift deletes nothing");
    assert_eq!(test_hook::strip_word(), "keyboard", "filled on the lift");
}
