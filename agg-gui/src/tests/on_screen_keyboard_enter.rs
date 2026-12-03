//! What the on-screen keyboard's Enter key does beyond sending Enter: in a
//! one-line field (its key drawn as a tick) it applies the value exactly as a
//! physical Enter does and then puts the keyboard away, the field losing its
//! focus as with the hide chevron; in a many-line field (the return arrow) it
//! starts a new line and the keyboard stays. Covered on every page of both
//! keyboard families (Gboard, and the iPhone's, which has no hide key, so the
//! tick is its only way out), with a finger's tap and with a mouse click.
//! The Enter actions that move on (Next, Previous) or keep a conversation
//! going (Send) keep the keyboard; Search and Go, which show a result, put
//! it away (`enter_action.rs`, `EnterAction::puts_keyboard_away`).
//!
//! Drives the `App`'s own touch and mouse entry points, so the key's commit,
//! the synthetic-key drain and the dismiss's focus change are the production
//! ones.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::MutexGuard;

use super::touch_pan_fixtures::{reset, screen, Board, Finger};
use crate::geometry::{Point, Rect, Size};
use crate::input_profile::{set_input_profile, InputProfile};
use crate::widgets::on_screen_keyboard::state::with_state_ref;
use crate::widgets::on_screen_keyboard::{
    self as osk, key::PaintedKey, test_hook, EnterAction, KeyAction, KeyboardLayer,
};
use crate::widgets::{TextArea, TextField};
use crate::{App, Framebuffer, GfxCtx, Modifiers, MouseButton, Widget};

const PHONE: Size = Size {
    width: 412.0,
    height: 800.0,
};
const FINGER: Finger = Finger {
    height: PHONE.height,
};
/// The field, high on the screen, clear of the keyboard.
const FIELD: Rect = Rect {
    x: 20.0,
    y: 600.0,
    width: 300.0,
    height: 80.0,
};
const PROFILES: [InputProfile; 3] = [
    InputProfile::MobileAndroid,
    InputProfile::MobileOther,
    InputProfile::MobileIOS,
];
const LAYERS: [KeyboardLayer; 5] = [
    KeyboardLayer::Letters,
    KeyboardLayer::Shifted,
    KeyboardLayer::Symbols,
    KeyboardLayer::SymbolsShift,
    KeyboardLayer::NumPad,
];

/// How a key on the keyboard is pressed.
#[derive(Debug, Clone, Copy)]
enum Press {
    Finger,
    Mouse,
}

/// The profile lock, the keyboard enabled on `profile`, and everything put
/// back on drop.
struct KeyboardOn {
    _lock: MutexGuard<'static, ()>,
}

impl KeyboardOn {
    fn new(profile: InputProfile) -> Self {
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

fn frame(app: &mut App) {
    app.layout(PHONE);
    let mut fb = Framebuffer::new(PHONE.width as u32, PHONE.height as u32);
    let mut ctx = GfxCtx::new(&mut fb);
    app.paint(&mut ctx);
}

fn center(r: Rect) -> Point {
    Point::new(r.x + r.width / 2.0, r.y + r.height / 2.0)
}

/// Press at `p` (Y-up) with a finger or the mouse, then paint a frame.
fn press(app: &mut App, how: Press, p: Point) {
    match how {
        Press::Finger => {
            FINGER.down(app, p.x, p.y);
            FINGER.up(app);
        }
        Press::Mouse => {
            let (x, y) = screen(PHONE.height, p.x, p.y);
            app.on_mouse_down(x, y, MouseButton::Left, Modifiers::default());
            app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
        }
    }
    frame(app);
}

fn painted_keys() -> Vec<PaintedKey> {
    with_state_ref(|s| s.last_painted_keys.clone())
}

/// An app whose only widget is `field`, tapped with a finger so the keyboard
/// rises, the keyboard fully up and painted.
fn tapped_open(field: Box<dyn Widget>) -> App {
    let board = Board::new(PHONE.width, PHONE.height).place(FIELD, field);
    let mut app = App::new(Box::new(board));
    frame(&mut app);
    press(&mut app, Press::Finger, center(FIELD));
    assert!(app.has_focus(), "the tap focused the field");
    assert!(osk::is_raised(), "the finger's tap raised the keyboard");
    test_hook::force_visible();
    frame(&mut app);
    app
}

/// Show page `layer` and paint it, so its keys are where a press lands.
fn show(app: &mut App, layer: KeyboardLayer) {
    test_hook::force_layer(layer);
    frame(app);
}

/// Type one character key of the page on show (a digit where it has one).
fn type_a_key(app: &mut App, how: Press) -> char {
    let keys = painted_keys();
    let chars = || {
        keys.iter().filter_map(|k| match k.action {
            KeyAction::Char(c) => Some((c, k.rect)),
            _ => None,
        })
    };
    let (c, rect) = chars()
        .find(|(c, _)| c.is_ascii_digit())
        .or_else(|| chars().next())
        .expect("the page has a character key");
    press(app, how, center(rect));
    c
}

fn press_enter(app: &mut App, how: Press) {
    let enter = painted_keys()
        .into_iter()
        .find(|k| matches!(k.action, KeyAction::Enter))
        .expect("the page has an Enter key");
    press(app, how, center(enter.rect));
}

type Log = Rc<RefCell<Vec<String>>>;

fn log() -> Log {
    Rc::new(RefCell::new(Vec::new()))
}

/// A one-line field recording what Enter and the edit's end report.
fn one_line(enters: &Log, completes: &Log) -> Box<dyn Widget> {
    let (e, c) = (Rc::clone(enters), Rc::clone(completes));
    Box::new(
        TextField::new(super::on_screen_keyboard_touch::font())
            .on_enter(move |t| e.borrow_mut().push(t.to_string()))
            .on_edit_complete(move |t| c.borrow_mut().push(t.to_string())),
    )
}

#[test]
fn the_tick_in_a_one_line_field_applies_the_value_and_puts_the_keyboard_away() {
    for profile in PROFILES {
        for layer in LAYERS {
            for how in [Press::Finger, Press::Mouse] {
                let _on = KeyboardOn::new(profile);
                let (enters, completes) = (log(), log());
                let mut app = tapped_open(one_line(&enters, &completes));
                show(&mut app, layer);
                let c = type_a_key(&mut app, how);
                // A shifted page drops to lower case after one key: show the
                // page under test again for the tick.
                show(&mut app, layer);
                let case = format!("{profile:?} {layer:?} {how:?}");
                assert!(enters.borrow().is_empty(), "{case}: nothing applied yet");
                press_enter(&mut app, how);
                let typed = [c.to_string()];
                assert_eq!(*enters.borrow(), typed, "{case}: Enter ran");
                assert_eq!(
                    *completes.borrow(),
                    typed,
                    "{case}: the value applied once, not again as the field lost focus"
                );
                assert!(!osk::is_raised(), "{case}: the keyboard goes away");
                assert!(!app.has_focus(), "{case}: the field gives up its focus");
                for _ in 0..30 {
                    frame(&mut app);
                }
                assert!(!osk::is_visible(), "{case}: the keyboard slid down");
                assert_eq!(
                    crate::widget::keyboard_scroll::lift_target_for_test(),
                    0.0,
                    "{case}: nothing stays lifted over where the keyboard was"
                );
            }
        }
    }
}

#[test]
fn the_return_arrow_in_a_many_line_field_starts_a_line_and_keeps_the_keyboard() {
    for profile in PROFILES {
        for layer in LAYERS {
            for how in [Press::Finger, Press::Mouse] {
                let _on = KeyboardOn::new(profile);
                let text = Rc::new(RefCell::new(String::new()));
                let t = Rc::clone(&text);
                let area = TextArea::new(super::on_screen_keyboard_touch::font())
                    .on_change(move |s| *t.borrow_mut() = s.to_string());
                let mut app = tapped_open(Box::new(area));
                show(&mut app, layer);
                let c = type_a_key(&mut app, how);
                show(&mut app, layer);
                press_enter(&mut app, how);
                let case = format!("{profile:?} {layer:?} {how:?}");
                assert_eq!(*text.borrow(), format!("{c}\n"), "{case}: a new line");
                assert!(osk::is_raised(), "{case}: the keyboard stays");
                assert!(app.has_focus(), "{case}: the field keeps its focus");
                assert_eq!(
                    test_hook::current_layer(),
                    layer,
                    "{case}: the page stays as it was"
                );
            }
        }
    }
}

/// Search and Go show a result the keyboard would cover, so they put it away
/// as the tick does; Next and Previous move on to another field and Send
/// keeps a conversation going, so the keyboard stays for them.
#[test]
fn the_enter_actions_that_finish_put_the_keyboard_away_and_the_others_keep_it() {
    for (action, away) in [
        (EnterAction::Done, true),
        (EnterAction::Search, true),
        (EnterAction::Go, true),
        (EnterAction::Next, false),
        (EnterAction::Previous, false),
        (EnterAction::Send, false),
    ] {
        for profile in PROFILES {
            let _on = KeyboardOn::new(profile);
            let enters = log();
            let e = Rc::clone(&enters);
            let field = TextField::new(super::on_screen_keyboard_touch::font())
                .with_enter_action(action)
                .on_enter(move |t| e.borrow_mut().push(t.to_string()));
            let mut app = tapped_open(Box::new(field));
            press_enter(&mut app, Press::Finger);
            let case = format!("{action:?} {profile:?}");
            assert_eq!(enters.borrow().len(), 1, "{case}: the field got Enter");
            assert_eq!(osk::is_raised(), !away, "{case}: keyboard raised");
            assert_eq!(app.has_focus(), !away, "{case}: field focused");
        }
    }
}
