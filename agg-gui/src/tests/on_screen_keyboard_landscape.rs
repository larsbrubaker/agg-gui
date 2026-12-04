//! The on-screen keyboard on a phone held sideways
//! (`on_screen_keyboard/style.rs`, `Style::landscape`): the platform's short
//! landscape keyboard leaves the app a usable share of an 844 x 390 screen,
//! its height holds while words come and go in the strip, and portrait
//! heights are unchanged.

use std::cell::RefCell;
use std::rc::Rc;

use super::on_screen_keyboard_strip::{field, painted_keys, KeyboardOn};
use super::touch_pan_fixtures::{Board, Finger};
use crate::geometry::{Point, Rect, Size};
use crate::input_profile::InputProfile;
use crate::widgets::on_screen_keyboard::state::with_state_ref;
use crate::widgets::on_screen_keyboard::{self as osk, test_hook, KeyAction};
use crate::{App, Framebuffer, GfxCtx};

const SIDEWAYS: Size = Size {
    width: 844.0,
    height: 390.0,
};

fn frame(app: &mut App, size: Size) {
    app.layout(size);
    let mut fb = Framebuffer::new(size.width as u32, size.height as u32);
    let mut ctx = GfxCtx::new(&mut fb);
    app.paint(&mut ctx);
}

fn tap(app: &mut App, size: Size, p: Point) {
    let finger = Finger {
        height: size.height,
    };
    finger.down(app, p.x, p.y);
    finger.up(app);
    frame(app, size);
}

/// A field near the top of a `size` screen, tapped so the keyboard is up.
fn open(size: Size, text: &Rc<RefCell<String>>) -> App {
    let rect = Rect::new(20.0, size.height - 50.0, 300.0, 40.0);
    let board = Board::new(size.width, size.height).place(rect, Box::new(field(text)));
    let mut app = App::new(Box::new(board));
    frame(&mut app, size);
    tap(&mut app, size, Point::new(rect.x + 150.0, rect.y + 20.0));
    assert!(osk::is_raised());
    test_hook::force_visible();
    frame(&mut app, size);
    app
}

fn type_word(app: &mut App, size: Size, word: &str) {
    for c in word.chars() {
        let key = painted_keys()
            .into_iter()
            .find(|k| matches!(k.action, KeyAction::Char(k) if k == c))
            .unwrap_or_else(|| panic!("a key types {c:?}"));
        let p = Point::new(
            key.rect.x + key.rect.width / 2.0,
            key.rect.y + key.rect.height / 2.0,
        );
        tap(app, size, p);
    }
}

/// The keyboard's full height and the painted one.
fn heights() -> (f64, Option<f64>) {
    (
        osk::target_panel_height(SIDEWAYS.width),
        with_state_ref(|s| s.last_panel_height),
    )
}

#[test]
fn a_sideways_phone_gets_the_short_landscape_keyboard() {
    // The room each platform's landscape keyboard leaves on an 844 x 390
    // phone: the iPhone's is about 207 pt with its bar, Gboard's 223 dp.
    for (profile, keyboard, room) in [
        (InputProfile::MobileIOS, 207.0, 183.0),
        (InputProfile::MobileAndroid, 223.0, 167.0),
    ] {
        let _on = KeyboardOn::new(profile);
        let text = Rc::new(RefCell::new(String::new()));
        let mut app = open(SIDEWAYS, &text);
        let (h, painted) = heights();
        assert_eq!(h, keyboard, "{profile:?}");
        assert_eq!(painted, Some(h), "{profile:?}: painted as reported");
        assert_eq!(
            SIDEWAYS.height - h,
            room,
            "{profile:?}: room left for the app"
        );
        type_word(&mut app, SIDEWAYS, "teh");
        assert_eq!(*text.borrow(), "teh");
        assert_eq!(
            heights(),
            (h, painted),
            "{profile:?}: the same height while suggesting"
        );
    }
}

#[test]
fn portrait_heights_are_unchanged() {
    for (profile, size, keyboard) in [
        // The 44 pt bar + 8 + 4 rows of 42 on 12 pt gaps + 4 + the 44 pt
        // emoji row.
        (InputProfile::MobileIOS, Size::new(390.0, 844.0), 304.0),
        // The 43 dp toolbar + 10 + 5 rows of 45 on 9.5 dp gaps + 6 + the
        // 32 dp chevron strip.
        (InputProfile::MobileAndroid, Size::new(412.0, 800.0), 354.0),
    ] {
        let _on = KeyboardOn::new(profile);
        let text = Rc::new(RefCell::new(String::new()));
        let _app = open(size, &text);
        assert_eq!(
            osk::target_panel_height(size.width),
            keyboard,
            "{profile:?}"
        );
    }
}
