//! The on-screen keyboard's Enter key in an open menu's search field (the
//! keyboard draws it as Search, `widget/app/ime.rs`): it hands Enter to the
//! menu and then puts the keyboard away, as the tick of a one-line field does
//! (`on_screen_keyboard/enter_action.rs`). With a row to pick it picks the
//! first one under the field and the menu closes; with nothing to pick (only
//! a submenu row under the field) the menu stays open on its field with no
//! submenu opened, and a finger's tap on the field raises the keyboard again.
//! A reopened menu raises it again too. Helpers come from
//! `tests_text_entry.rs`; these drive the `App`'s own touch entry points on a
//! painted keyboard, on the virtual clock so the slide down finishes.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::MutexGuard;
use std::time::Duration;

use crate::clock::ClockGuard;
use crate::geometry::{Point, Rect, Size};
use crate::touch_state::{TouchDeviceId, TouchId};
use crate::widgets::on_screen_keyboard::{self as osk, state::with_state_ref, test_hook};
use crate::widgets::on_screen_keyboard::{KeyAction, KeyboardLayer};
use crate::{App, Framebuffer, GfxCtx, Widget};

use super::super::geometry::BAR_H;
use super::super::model::{MenuEntry, MenuItem};
use super::tests_text_entry::{
    centre, enterless_field, keyboard_up, press, reset_env, rows, test_font, FieldLog,
};
use super::{MenuBar, TopMenu};

const VIEW: Size = Size {
    width: 300.0,
    height: 300.0,
};

/// A menu bar whose one menu holds a search field (it leaves Enter to the
/// menu), opened by a finger in an `App`, with the keyboard up and painted.
/// Everything shared is put back on drop.
struct TouchSearch {
    _guard: MutexGuard<'static, ()>,
    _clock: ClockGuard,
    app: App,
    picked: Rc<RefCell<Vec<String>>>,
    fields: Rc<RefCell<Vec<Rc<RefCell<FieldLog>>>>>,
}

impl TouchSearch {
    fn new(items: fn() -> Vec<MenuEntry>) -> Self {
        let guard = crate::input_profile::profile_test_lock();
        reset_env();
        test_hook::reset();
        osk::events::clear();
        osk::set_enabled(true);
        crate::font_settings::set_system_font(Some(test_font()));
        let clock = crate::clock::scoped_virtual(None);
        crate::widget::set_current_viewport(VIEW);
        let fields: Rc<RefCell<Vec<Rc<RefCell<FieldLog>>>>> = Rc::default();
        let made = Rc::clone(&fields);
        let picked: Rc<RefCell<Vec<String>>> = Rc::default();
        let p = Rc::clone(&picked);
        let mut bar = MenuBar::new(
            test_font(),
            vec![TopMenu::new("A", Vec::new())
                .with_items_provider(items)
                .with_row_widgets(move || {
                    let (widget, log) = enterless_field();
                    made.borrow_mut().push(log);
                    vec![(0, widget)]
                })],
            move |action| p.borrow_mut().push(action.to_string()),
        );
        bar.layout(Size::new(VIEW.width, BAR_H));
        // A finger opens the menu (the press goes to the bar without an
        // `App` to note it).
        crate::touch_emulation::long_press::set_last_press_was_touch_for_testing(true);
        let a = centre(bar.menus()[0].rect);
        press(&mut bar, a);
        let mut search = TouchSearch {
            _guard: guard,
            _clock: clock,
            app: App::new(Box::new(bar)),
            picked,
            fields,
        };
        search.app.layout(VIEW);
        assert!(keyboard_up(), "the finger's menu raises the keyboard");
        search.show_keyboard();
        search
    }

    fn frame(&mut self) {
        self.app.layout(VIEW);
        let mut fb = Framebuffer::new(VIEW.width as u32, VIEW.height as u32);
        let mut ctx = GfxCtx::new(&mut fb);
        self.app.paint(&mut ctx);
    }

    /// The keyboard fully up on its letters page and painted, so its keys
    /// are where a tap lands.
    fn show_keyboard(&mut self) {
        test_hook::force_visible();
        test_hook::force_layer(KeyboardLayer::Letters);
        self.frame();
    }

    /// A finger's tap at `p` (Y-up), then a frame.
    fn tap(&mut self, p: Point) {
        let (screen, finger) = (TouchDeviceId(0), TouchId(1));
        self.app
            .on_touch_start(screen, finger, p.x, VIEW.height - p.y, None);
        self.app.on_touch_end(screen, finger);
        self.frame();
    }

    fn tap_key(&mut self, action: KeyAction) {
        let rect = with_state_ref(|s| {
            s.last_painted_keys
                .iter()
                .find(|k| format!("{:?}", k.action) == format!("{action:?}"))
                .map(|k| k.rect)
        })
        .unwrap_or_else(|| panic!("the keyboard shows {action:?}"));
        self.tap(centre(rect));
    }

    /// Let the keyboard's slide down finish.
    fn settle(&mut self) {
        crate::clock::advance(Duration::from_secs(1));
        self.frame();
    }

    fn bar(&mut self) -> &mut MenuBar {
        self.app
            .root_mut()
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<MenuBar>())
            .expect("the menu bar")
    }

    /// The open menu's search row (Y-up).
    fn field_row(&mut self) -> Rect {
        let bar = self.bar();
        bar.popup.state.layouts(&bar.popup.items, VIEW)[0].rows[0].rect
    }

    fn field(&self) -> Rc<RefCell<FieldLog>> {
        Rc::clone(
            self.fields
                .borrow()
                .last()
                .expect("the menu made its field"),
        )
    }
}

impl Drop for TouchSearch {
    fn drop(&mut self) {
        osk::set_enabled(false);
        test_hook::reset();
        osk::events::clear();
        crate::touch_emulation::long_press::set_last_press_was_touch_for_testing(false);
        crate::font_settings::set_system_font(None);
    }
}

#[test]
fn the_search_key_picks_the_first_row_closes_the_menu_and_puts_the_keyboard_away() {
    let mut search = TouchSearch::new(|| rows(&["Cylinder"]));
    search.tap_key(KeyAction::Char('c'));
    assert_eq!(
        search.field().borrow().text,
        "c",
        "the keys type the search"
    );
    search.tap_key(KeyAction::Enter);
    assert_eq!(
        *search.picked.borrow(),
        ["Cylinder"],
        "Enter picked the row"
    );
    assert!(!search.bar().popup.is_open(), "the menu closed");
    assert!(!search.app.wants_ime());
    assert!(!keyboard_up(), "the keyboard goes away");
    search.settle();
    assert!(!osk::is_visible(), "the keyboard slid down");
    // The menu opened again by a finger raises the keyboard again.
    let a = centre(search.bar().menus()[0].rect);
    search.tap(a);
    assert!(search.bar().popup.is_open(), "the tap reopened the menu");
    assert!(keyboard_up(), "the reopened search raises the keyboard");
}

#[test]
fn the_search_key_with_nothing_to_pick_keeps_the_menu_and_a_tap_on_the_field_raises_it_again() {
    let mut search = TouchSearch::new(|| {
        let mut items = rows(&[]);
        let shapes = vec![MenuItem::action("Cube", "Cube").into()];
        items.push(MenuItem::submenu("Shapes", shapes).into());
        items.push(MenuItem::action("Off", "Off").disabled().into());
        items
    });
    search.tap_key(KeyAction::Enter);
    assert!(search.picked.borrow().is_empty(), "nothing was picked");
    let bar = search.bar();
    assert!(bar.popup.is_open(), "the menu stays open");
    assert!(bar.popup.state.open_path.is_empty(), "no submenu opened");
    assert!(
        bar.popup.text_row_highlighted(),
        "the highlight stays on the field"
    );
    assert!(
        search.field().borrow().focused,
        "the field keeps the menu's focus"
    );
    assert!(search.app.wants_ime(), "the field still takes typing");
    assert!(!keyboard_up(), "the keyboard goes away");
    search.settle();
    assert!(!osk::is_visible(), "the keyboard slid down");
    // A finger's tap on the search raises the keyboard again, and its keys
    // type into the same field.
    let row = search.field_row();
    search.tap(centre(row));
    assert!(search.bar().popup.is_open(), "the tap keeps the menu open");
    assert!(keyboard_up(), "the tap on the search raises the keyboard");
    search.show_keyboard();
    search.tap_key(KeyAction::Char('q'));
    assert_eq!(
        search.field().borrow().text,
        "q",
        "the keys type the search"
    );
    assert_eq!(search.fields.borrow().len(), 1, "the same field throughout");
}
