//! The on-screen keyboard's suggestion strip (`on_screen_keyboard/strip.rs`):
//! typing a misspelling on the keyboard fills the strip, a tap on a word puts
//! it in place of the typed one with a space as one undoable edit and keeps
//! the field focused and the keyboard up, the iPhone's quoted word keeps
//! what was typed and learns it, the keyboard's height holds while words
//! come and go, numeric, password and suggestion-off fields get no words,
//! physical keys never fill the strip, and each platform paints its words.
//!
//! Drives the `App`'s own touch and key entry points, so the strip's slots,
//! the caret-op queue and the field's undo are the production ones.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::MutexGuard;

use super::touch_pan_fixtures::{reset, Board, Finger};
use crate::geometry::{Point, Rect, Size};
use crate::input_profile::{set_input_profile, InputProfile};
use crate::widgets::on_screen_keyboard::state::with_state_ref;
use crate::widgets::on_screen_keyboard::{
    self as osk, key::PaintedKey, test_hook, KeyAction, KeyCap, KeyboardInputMode,
};
use crate::widgets::TextField;
use crate::{App, Framebuffer, GfxCtx, Key, Modifiers, Widget};

pub(super) const PHONE: Size = Size {
    width: 412.0,
    height: 800.0,
};
pub(super) const FINGER: Finger = Finger {
    height: PHONE.height,
};
pub(super) const FIELD: Rect = Rect {
    x: 20.0,
    y: 600.0,
    width: 300.0,
    height: 60.0,
};
pub(super) const PHONES: [InputProfile; 2] = [InputProfile::MobileAndroid, InputProfile::MobileIOS];

/// The profile lock, the keyboard enabled on `profile`, everything put back
/// on drop.
pub(super) struct KeyboardOn {
    _lock: MutexGuard<'static, ()>,
}

impl KeyboardOn {
    pub(super) fn new(profile: InputProfile) -> Self {
        let lock = crate::input_profile::profile_test_lock();
        reset(1.0);
        osk::dismiss();
        test_hook::reset();
        osk::events::clear();
        crate::widget::keyboard_scroll::reset_lift_for_test();
        crate::font_settings::set_system_font(Some(super::on_screen_keyboard_touch::font()));
        set_input_profile(profile);
        osk::set_enabled(true);
        KeyboardOn { _lock: lock }
    }
}

impl Drop for KeyboardOn {
    fn drop(&mut self) {
        osk::set_enabled(false);
        test_hook::reset();
        osk::events::clear();
        crate::widget::keyboard_scroll::reset_lift_for_test();
        crate::touch_emulation::long_press::set_last_press_was_touch_for_testing(false);
        crate::font_settings::set_system_font(None);
        set_input_profile(InputProfile::Desktop);
    }
}

pub(super) fn frame_fb(app: &mut App) -> Framebuffer {
    app.layout(PHONE);
    paint(app)
}

/// Paint without laying out, as a shell does when nothing asked for a layout.
pub(super) fn paint(app: &mut App) -> Framebuffer {
    let mut fb = Framebuffer::new(PHONE.width as u32, PHONE.height as u32);
    let mut ctx = GfxCtx::new(&mut fb);
    app.paint(&mut ctx);
    drop(ctx);
    fb
}

pub(super) fn frame(app: &mut App) {
    frame_fb(app);
}

pub(super) fn center(r: Rect) -> Point {
    Point::new(r.x + r.width / 2.0, r.y + r.height / 2.0)
}

pub(super) fn tap(app: &mut App, p: Point) {
    FINGER.down(app, p.x, p.y);
    FINGER.up(app);
    frame(app);
}

pub(super) fn painted_keys() -> Vec<PaintedKey> {
    with_state_ref(|s| s.last_painted_keys.clone())
}

/// A field whose text lands in the returned cell on every change.
pub(super) fn field(text: &Rc<RefCell<String>>) -> TextField {
    let t = Rc::clone(text);
    TextField::new(super::on_screen_keyboard_touch::font())
        .on_change(move |s| *t.borrow_mut() = s.to_string())
}

/// An app whose only widget is `field`, tapped with a finger so the keyboard
/// rises, fully up and painted.
pub(super) fn tapped_open(field: Box<dyn Widget>) -> App {
    tapped_open_at(field, center(FIELD))
}

/// [`tapped_open`], the field tapped at `at`.
pub(super) fn tapped_open_at(field: Box<dyn Widget>, at: Point) -> App {
    let board = Board::new(PHONE.width, PHONE.height).place(FIELD, field);
    let mut app = App::new(Box::new(board));
    frame(&mut app);
    tap(&mut app, at);
    assert!(app.has_focus(), "the tap focused the field");
    assert!(osk::is_raised(), "the finger's tap raised the keyboard");
    test_hook::force_visible();
    frame(&mut app);
    app
}

/// Tap the keyboard's keys for `word`'s letters.
pub(super) fn type_word(app: &mut App, word: &str) {
    for c in word.chars() {
        let key = painted_keys()
            .into_iter()
            .find(|k| match k.action {
                KeyAction::Char(k) => k == c,
                KeyAction::Space => c == ' ',
                _ => false,
            })
            .unwrap_or_else(|| panic!("a key types {c:?}"));
        tap(app, center(key.rect));
    }
}

/// The strip slot showing `label`.
pub(super) fn slot(label: &str) -> PaintedKey {
    painted_keys()
        .into_iter()
        .find(|k| {
            matches!(k.action, KeyAction::Suggestion(_))
                && matches!(&k.cap, KeyCap::Text(t) if t == label)
        })
        .unwrap_or_else(|| panic!("the strip shows {label:?}: {:?}", test_hook::strip_slots()))
}

pub(super) fn labels() -> Vec<String> {
    test_hook::strip_slots()
        .into_iter()
        .map(|(l, _)| l)
        .collect()
}

pub(super) fn undo(app: &mut App) {
    let mods = if crate::platform::use_mac_key_bindings() {
        Modifiers {
            meta: true,
            ..Modifiers::default()
        }
    } else {
        Modifiers {
            ctrl: true,
            ..Modifiers::default()
        }
    };
    app.on_key_down(Key::Char('z'), mods);
}

#[test]
fn typing_a_misspelling_offers_the_word_and_a_tap_puts_it_in_with_a_space() {
    for profile in PHONES {
        let _on = KeyboardOn::new(profile);
        let text = Rc::new(RefCell::new(String::new()));
        let mut app = tapped_open(Box::new(field(&text)));
        assert!(
            labels().iter().all(String::is_empty),
            "{profile:?}: blank before typing"
        );
        type_word(&mut app, "teh");
        assert_eq!(*text.borrow(), "teh");
        let slots = test_hook::strip_slots();
        assert_eq!(
            slots[1],
            ("the".to_string(), true),
            "{profile:?}: the autocorrect, bold, in the middle: {slots:?}"
        );
        if profile == InputProfile::MobileIOS {
            assert_eq!(
                slots[0].0, "\u{201C}teh\u{201D}",
                "the iPhone quotes the typed word on the left"
            );
        }
        tap(&mut app, center(slot("the").rect));
        assert_eq!(
            *text.borrow(),
            "the ",
            "{profile:?}: the word replaced, a space added"
        );
        assert!(app.has_focus(), "{profile:?}: the field keeps its focus");
        assert!(osk::is_raised(), "{profile:?}: the keyboard stays up");
        assert!(
            labels().iter().all(String::is_empty),
            "{profile:?}: blank after the space"
        );
        undo(&mut app);
        assert_eq!(
            *text.borrow(),
            "teh",
            "{profile:?}: one undo gives the typed word back"
        );
    }
}

#[test]
fn keeping_the_quoted_word_adds_a_space_and_learns_it() {
    let _on = KeyboardOn::new(InputProfile::MobileIOS);
    let saved = Rc::new(RefCell::new(Vec::<String>::new()));
    let s = Rc::clone(&saved);
    osk::on_learned_words_changed(move |text| s.borrow_mut().push(text.to_string()));
    let text = Rc::new(RefCell::new(String::new()));
    let mut app = tapped_open(Box::new(field(&text)));
    type_word(&mut app, "teh");
    tap(&mut app, center(slot("\u{201C}teh\u{201D}").rect));
    assert_eq!(*text.borrow(), "teh ", "the typed word kept, a space added");
    assert_eq!(
        *saved.borrow(),
        ["teh\n"],
        "the app is told once, with the words to save"
    );
    assert_eq!(osk::export_learned_words(), "teh\n");
    // Learned, it is never corrected again.
    type_word(&mut app, "teh");
    assert_eq!(osk::current_suggestions().autocorrect, None);
}

#[test]
fn the_keyboard_keeps_its_height_while_words_come_and_go() {
    for profile in PHONES {
        let _on = KeyboardOn::new(profile);
        let text = Rc::new(RefCell::new(String::new()));
        let mut app = tapped_open(Box::new(field(&text)));
        let height = || {
            (
                osk::target_panel_height(PHONE.width),
                with_state_ref(|s| s.last_panel_height),
            )
        };
        let before = height();
        type_word(&mut app, "teh");
        assert!(
            !labels().iter().all(String::is_empty),
            "{profile:?}: words shown"
        );
        assert_eq!(
            height(),
            before,
            "{profile:?}: same height while suggesting"
        );
        tap(&mut app, center(slot("the").rect));
        assert_eq!(height(), before, "{profile:?}: same height after");
        drop(app);
        drop(_on);

        // A field that turns suggestions off keeps the same height, blank.
        let _on = KeyboardOn::new(profile);
        let off = Rc::new(RefCell::new(String::new()));
        let mut app = tapped_open(Box::new(field(&off).with_autocorrect(false)));
        assert_eq!(
            height(),
            before,
            "{profile:?}: suggestions off, same height"
        );
        type_word(&mut app, "teh");
        assert_eq!(*off.borrow(), "teh");
        assert!(
            labels().iter().all(String::is_empty),
            "{profile:?}: no words"
        );
        assert!(
            test_hook::strip_field(),
            "{profile:?}: the row stays, blank"
        );
    }
}

#[test]
fn numeric_and_password_fields_get_no_strip() {
    for profile in PHONES {
        let _on = KeyboardOn::new(profile);
        let text = Rc::new(RefCell::new(String::new()));
        let mut app = tapped_open(Box::new(
            field(&text).with_keyboard_mode(KeyboardInputMode::Numeric),
        ));
        assert!(
            !test_hook::strip_field(),
            "{profile:?}: no strip on the number pad"
        );
        type_word(&mut app, "12");
        assert!(labels().iter().all(String::is_empty));
        assert!(painted_keys()
            .iter()
            .all(|k| !matches!(k.action, KeyAction::Suggestion(_))));
        drop(app);
        drop(_on);

        let _on = KeyboardOn::new(profile);
        let mut app = tapped_open(Box::new(field(&text).with_password_mode(true)));
        assert!(
            !test_hook::strip_field(),
            "{profile:?}: no strip for a password"
        );
        type_word(&mut app, "teh");
        assert!(
            labels().iter().all(String::is_empty),
            "{profile:?}: no words for a password"
        );
        assert!(painted_keys()
            .iter()
            .all(|k| !matches!(k.action, KeyAction::Suggestion(_))));
    }
}

#[test]
fn physical_keys_never_fill_the_strip() {
    let _on = KeyboardOn::new(InputProfile::MobileAndroid);
    let text = Rc::new(RefCell::new(String::new()));
    let mut app = tapped_open(Box::new(field(&text)));
    for c in "teh".chars() {
        app.on_key_down(Key::Char(c), Modifiers::default());
        frame(&mut app);
    }
    assert_eq!(*text.borrow(), "teh");
    assert!(
        labels().iter().all(String::is_empty),
        "physical typing leaves the strip blank"
    );
    // On-screen typing fills it; a physical key then blanks it again.
    type_word(&mut app, "e");
    assert_eq!(test_hook::strip_word(), "tehe");
    app.on_key_down(Key::Backspace, Modifiers::default());
    assert!(
        labels().iter().all(String::is_empty),
        "a physical key blanks the strip"
    );
}

/// Pixels in `r` (Y-up) that differ from the colour at its left edge.
pub(super) fn inked(fb: &Framebuffer, r: Rect) -> usize {
    let w = fb.width() as usize;
    let px = fb.pixels();
    let at = |x: usize, y: usize| &px[(y * w + x) * 4..(y * w + x) * 4 + 4];
    let (y0, y1) = (r.y.ceil() as usize + 2, (r.y + r.height) as usize - 2);
    let (x0, x1) = (r.x.ceil() as usize + 2, (r.x + r.width) as usize - 2);
    let bg = at(x0, (y0 + y1) / 2).to_vec();
    (y0..y1)
        .flat_map(|y| (x0..x1).map(move |x| (x, y)))
        .filter(|&(x, y)| at(x, y) != bg.as_slice())
        .count()
}

#[test]
fn each_platform_paints_its_words_in_the_strip() {
    for profile in PHONES {
        for dark in [false, true] {
            let _on = KeyboardOn::new(profile);
            let visuals = if dark {
                crate::theme::Visuals::dark()
            } else {
                crate::theme::Visuals::light()
            };
            crate::theme::set_visuals(visuals);
            let text = Rc::new(RefCell::new(String::new()));
            let mut app = tapped_open(Box::new(field(&text)));
            type_word(&mut app, "teh");
            let fb = frame_fb(&mut app);
            let middle = slot("the").rect;
            assert!(
                inked(&fb, middle) > 20,
                "{profile:?} dark={dark}: the word is drawn"
            );
            tap(&mut app, center(middle));
            let fb = frame_fb(&mut app);
            assert_eq!(
                inked(&fb, middle),
                0,
                "{profile:?} dark={dark}: blank after the tap"
            );
            crate::theme::set_visuals(crate::theme::Visuals::light());
        }
    }
}
