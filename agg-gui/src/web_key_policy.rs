//! Which browser keydowns the web keyboard bridge (`web_adapter`'s
//! `install_keyboard_listeners`) `preventDefault()`s after forwarding them
//! to the app, and which keyups it forwards ([`HeldKeys`]). Pure logic with no DOM types, so it compiles and is tested
//! on every target; only the wasm `web_adapter` calls it.
//!
//! An app claims more Ctrl/Cmd shortcuts from the browser with
//! [`claim_web_shortcut`] (Ctrl/Cmd+S for its own Save, so the browser's
//! "Save Page As" does not open), and Ctrl/Cmd chords of named keys with
//! [`claim_web_key_chord`] (Ctrl/Cmd+PageUp / PageDown for a tabbed app's
//! own tab switching), and keys pressed without Ctrl/Cmd with
//! [`claim_web_key`] (F3 / Shift+F3 for an app's own find next / previous,
//! which the browser would otherwise take for its page search). Claims are per thread, the browser's UI thread being
//! the only one that sees key events. A claim cancels the browser's default
//! action with `preventDefault()`, which is all a page can do: a browser
//! that reserves a chord for itself (several keep Ctrl+PageUp / PageDown and
//! Ctrl+Tab to switch their own tabs) still acts on it.

use std::cell::RefCell;

use crate::event::{Key, Modifiers};
use crate::platform::Platform;

std::thread_local! {
    /// Lowercased keys an app claimed through [`claim_web_shortcut`].
    static CLAIMED: RefCell<Vec<char>> = const { RefCell::new(Vec::new()) };
    /// Named keys (not characters) an app claimed through [`claim_web_key_chord`].
    static CLAIMED_CHORDS: RefCell<Vec<Key>> = const { RefCell::new(Vec::new()) };
    /// Keys pressed without Ctrl/Cmd an app claimed through [`claim_web_key`].
    static CLAIMED_KEYS: RefCell<Vec<Key>> = const { RefCell::new(Vec::new()) };
}

/// The keys every app gets: the clipboard and undo/redo set. Bare
/// Ctrl/Cmd+C and Ctrl/Cmd+X are the exception
/// ([`runs_browser_clipboard_command`]): only their Shift variants are
/// cancelled.
const BUILT_IN_CLAIMS: [char; 5] = ['c', 'x', 'a', 'z', 'y'];

/// Claim Ctrl/Cmd+`key` (with or without Shift) from the browser: the web
/// keyboard bridge then `preventDefault()`s it after forwarding it to the
/// app, so the browser's own action for it (Ctrl/Cmd+S "Save Page As",
/// Ctrl/Cmd+Shift+S, Ctrl/Cmd+P print, ...) does not run. Claim only
/// shortcuts the app handles. Alt combinations are never claimed (Alt+Left is
/// history back), and neither are bare
/// Ctrl/Cmd+C and Ctrl/Cmd+X, whose browser copy and cut commands carry the
/// app's copy to the system clipboard. Matching ignores case.
/// Native builds have no browser, so a claim changes nothing there.
pub fn claim_web_shortcut(key: char) {
    let key = key.to_ascii_lowercase();
    CLAIMED.with(|c| {
        let mut c = c.borrow_mut();
        if !c.contains(&key) {
            c.push(key);
        }
    });
}

/// Give Ctrl/Cmd+`key` back to the browser after [`claim_web_shortcut`].
/// The built-in clipboard and undo set (A, Z, Y and Shift+C, Shift+X) stays
/// claimed.
pub fn release_web_shortcut(key: char) {
    let key = key.to_ascii_lowercase();
    CLAIMED.with(|c| c.borrow_mut().retain(|k| *k != key));
}

/// Whether Ctrl/Cmd+`key` is claimed for the app: the built-in set or a
/// [`claim_web_shortcut`] claim.
pub fn is_web_shortcut_claimed(key: char) -> bool {
    let key = key.to_ascii_lowercase();
    BUILT_IN_CLAIMS.contains(&key) || CLAIMED.with(|c| c.borrow().contains(&key))
}

/// Claim Ctrl/Cmd+`key` (with or without Shift, never with Alt) from the
/// browser for a named key such as [`Key::PageUp`] / [`Key::PageDown`]: the
/// web keyboard bridge then `preventDefault()`s it after forwarding it to the
/// app, so the browser does not also act on it (switching its own tabs on
/// Ctrl+PageUp / PageDown). A browser that reserves the chord ignores the
/// cancel and acts anyway. A [`Key::Char`] is the same claim as
/// [`claim_web_shortcut`]. Native builds have no browser, so a claim changes
/// nothing there.
pub fn claim_web_key_chord(key: Key) {
    if let Key::Char(c) = key {
        claim_web_shortcut(c);
        return;
    }
    CLAIMED_CHORDS.with(|c| {
        let mut c = c.borrow_mut();
        if !c.contains(&key) {
            c.push(key);
        }
    });
}

/// Give Ctrl/Cmd+`key` back to the browser after [`claim_web_key_chord`]
/// (for a [`Key::Char`], as [`release_web_shortcut`]).
pub fn release_web_key_chord(key: &Key) {
    if let Key::Char(c) = key {
        release_web_shortcut(*c);
        return;
    }
    CLAIMED_CHORDS.with(|c| c.borrow_mut().retain(|k| k != key));
}

/// Whether Ctrl/Cmd+`key` is claimed for the app ([`claim_web_key_chord`];
/// for a [`Key::Char`], [`is_web_shortcut_claimed`]).
pub fn is_web_key_chord_claimed(key: &Key) -> bool {
    match key {
        Key::Char(c) => is_web_shortcut_claimed(*c),
        _ => CLAIMED_CHORDS.with(|c| c.borrow().contains(key)),
    }
}

/// Claim `key` pressed without Ctrl/Cmd and without Alt (with or without
/// Shift) from the browser: the web keyboard bridge then `preventDefault()`s
/// it after forwarding it to the app. For the F-keys a page may take, such as
/// F3 / Shift+F3 (the browser's find next / previous, which opens or focuses
/// its own page search) for an app's own find. Characters, arrows and the
/// other typing keys are cancelled for every app already
/// ([`should_prevent_default`]); F1 is claimed for every app. Claim only keys
/// the app handles, and leave the ones the user needs to reach the browser
/// (F5 reload, F6 address bar, F11 full screen, F12 developer tools, Tab).
/// Native builds have no browser, so a claim changes nothing there.
pub fn claim_web_key(key: Key) {
    CLAIMED_KEYS.with(|c| {
        let mut c = c.borrow_mut();
        if !c.contains(&key) {
            c.push(key);
        }
    });
}

/// Give `key` back to the browser after [`claim_web_key`]. F1 stays claimed.
pub fn release_web_key(key: &Key) {
    CLAIMED_KEYS.with(|c| c.borrow_mut().retain(|k| k != key));
}

/// Whether `key` without Ctrl/Cmd is claimed for the app: F1, or a
/// [`claim_web_key`] claim.
pub fn is_web_key_claimed(key: &Key) -> bool {
    *key == Key::F(1) || CLAIMED_KEYS.with(|c| c.borrow().contains(key))
}

/// Whether a forwarded keydown should suppress the browser's default
/// action.  The listeners sit at window level, so this must block only
/// page side effects of in-app typing (space scrolls, arrows scroll,
/// `'` / `/` open Firefox quick-find, Backspace navigates back) while
/// leaving browser chrome usable: `Tab` focus-navigation, modified
/// shortcuts like Ctrl+R / Cmd+L, and the F-keys stay with the browser.
/// Ctrl/Cmd A, Z, Y and the Shift variants of C and X are the app's
/// clipboard/undo set and are claimed, as is any key an app claimed with
/// [`claim_web_shortcut`] or [`claim_web_key_chord`]. Bare Ctrl/Cmd+C and Ctrl/Cmd+X are still
/// forwarded to the app but never suppressed
/// ([`runs_browser_clipboard_command`]). Alt combos (Alt+Left = history
/// back) are never suppressed; an AltGr symbol is no Alt combo by the time it
/// gets here ([`without_alt_graph`]) and is suppressed as any typed character.
///
/// F1 is the one F-key claimed: desktop apps bind it to their own help,
/// and the browser's F1 (opening the browser's help page in a new tab)
/// is never what a user pressing F1 inside the app wants.  The other
/// F-keys keep their browser meaning (F3 find, F5 reload, F6 address
/// bar, F7 caret browsing, F11 full screen, F12 developer tools); keys
/// with no browser action (F2, F4, ...) are forwarded either way, so
/// suppressing them would change nothing. An app takes more of them with
/// [`claim_web_key`] (F3 for its own find next).
// Only the wasm `web_adapter` calls this outside the tests.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn should_prevent_default(k: &Key, mods: Modifiers) -> bool {
    if runs_browser_clipboard_command(k, mods) {
        return false;
    }
    if mods.ctrl || mods.meta {
        return is_web_key_chord_claimed(k) && !mods.alt;
    }
    if mods.alt {
        return false;
    }
    if is_web_key_claimed(k) {
        return true;
    }
    match k {
        Key::F(_) => false,
        _ => matches!(
            k,
            Key::Char(_)
                | Key::ArrowLeft
                | Key::ArrowRight
                | Key::ArrowUp
                | Key::ArrowDown
                | Key::Backspace
                | Key::Delete
                | Key::Home
                | Key::End
                | Key::PageUp
                | Key::PageDown
                | Key::Enter
        ),
    }
}

/// `mods` as the app is to see them while AltGr is down (`alt_graph`, the
/// event's `getModifierState("AltGraph")`) in a browser on `platform`. Windows sends AltGr, the key that
/// types `@`, `{` or `€` on many keyboards, as Ctrl and Alt together, and
/// browsers pass both on; a text field would take the symbol for a shortcut
/// and drop it. winit leaves both out for the native shells, and so does this.
/// Ctrl or Alt by itself is the user's own. So are both on a Mac, which has no
/// AltGr: Firefox there calls Option AltGraph, and Ctrl+Option is a shortcut.
/// The demo's own bridge has the same rule (`modifiersOf` in `demo/src/app.ts`).
// Only the wasm `web_adapter` calls this outside the tests.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn without_alt_graph(mods: Modifiers, alt_graph: bool, platform: Platform) -> Modifiers {
    let both = alt_graph && mods.ctrl && mods.alt && platform != Platform::MacOS;
    Modifiers {
        ctrl: mods.ctrl && !both,
        alt: mods.alt && !both,
        ..mods
    }
}

/// Whether the keydown is a bare Ctrl/Cmd+C or Ctrl/Cmd+X (no Shift, no Alt),
/// the chords that run the browser's copy and cut commands. The app's handler
/// copies into the in-process clipboard on the keydown, and the command's
/// `copy` / `cut` event that follows hands that copy to the system clipboard
/// (`web_adapter`'s copy / cut listener). Cancelling the keydown would cancel
/// the command too, so the event would never fire.
// Only the wasm `web_adapter` calls this outside the tests.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn runs_browser_clipboard_command(k: &Key, mods: Modifiers) -> bool {
    (mods.ctrl || mods.meta)
        && !mods.shift
        && !mods.alt
        && matches!(k, Key::Char(c) if matches!(c.to_ascii_lowercase(), 'c' | 'x'))
}

/// The physical keys whose keydown went to the app and whose keyup has not
/// yet arrived. A keyup for one of them goes to the app even when focus has
/// moved meanwhile (Tab moving focus off a canvas, a click into a page field
/// while a key is held), so no key the app saw pressed stays down in it.
#[derive(Default, Debug)]
// Only the wasm `web_adapter` uses this outside the tests.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) struct HeldKeys {
    codes: Vec<String>,
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
impl HeldKeys {
    /// A keydown for physical key `code` (`KeyboardEvent.code`) went to the app.
    pub(crate) fn pressed(&mut self, code: &str) {
        if !self.codes.iter().any(|c| c == code) {
            self.codes.push(code.to_string());
        }
    }

    /// Whether the keyup for `code` goes to the app: always when its keydown
    /// did, else when the keyboard belongs to the app now (`belongs_now`).
    /// Either way `code` is no longer held.
    pub(crate) fn released(&mut self, code: &str, belongs_now: bool) -> bool {
        let held = match self.codes.iter().position(|c| c == code) {
            Some(i) => {
                self.codes.remove(i);
                true
            }
            None => false,
        };
        held || belongs_now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_keyup_reaches_the_app_after_focus_left_when_its_keydown_did() {
        let mut held = HeldKeys::default();
        held.pressed("Tab");
        // Tab moved focus off the canvas before its keyup.
        assert!(held.released("Tab", false));
        // Released once: a second keyup elsewhere is the page's.
        assert!(!held.released("Tab", false));
    }

    #[test]
    fn a_keyup_the_app_never_saw_pressed_follows_focus() {
        let mut held = HeldKeys::default();
        assert!(!held.released("KeyA", false));
        assert!(held.released("KeyA", true));
        held.pressed("KeyA");
        held.pressed("KeyA"); // auto-repeat
        assert!(held.released("KeyA", false));
        assert!(!held.released("KeyA", false));
    }

    fn plain() -> Modifiers {
        Modifiers::default()
    }

    fn f(n: u8) -> Key {
        Key::F(n)
    }

    #[test]
    fn alt_graph_types_a_symbol_and_is_not_ctrl_and_alt() {
        let of = |ctrl, alt| Modifiers {
            shift: true,
            ctrl,
            alt,
            meta: false,
        };
        let on_windows = |mods, alt_graph| without_alt_graph(mods, alt_graph, Platform::Windows);
        // AltGr on Windows: only Shift is left.
        assert_eq!(on_windows(of(true, true), true), of(false, false));
        // Ctrl+Alt held by themselves, and either one with AltGr.
        assert_eq!(on_windows(of(true, true), false), of(true, true));
        assert_eq!(on_windows(of(false, true), true), of(false, true));
        assert_eq!(on_windows(of(true, false), true), of(true, false));
        // The page does not get the symbol as well.
        let mods = on_windows(of(true, true), true);
        assert!(should_prevent_default(&Key::Char('@'), mods));
    }

    /// Firefox on macOS reports Option as AltGraph: Ctrl+Option, with Shift or
    /// Cmd too, still reaches the app whole.
    #[test]
    fn ctrl_option_on_a_mac_is_a_shortcut() {
        for (shift, meta) in [(false, false), (true, false), (false, true)] {
            for ctrl in [false, true] {
                let mods = Modifiers {
                    shift,
                    ctrl,
                    alt: true,
                    meta,
                };
                assert_eq!(without_alt_graph(mods, true, Platform::MacOS), mods);
            }
        }
    }

    #[test]
    fn f1_is_claimed_for_the_app() {
        assert!(should_prevent_default(&f(1), plain()));
        let shift = Modifiers {
            shift: true,
            ..plain()
        };
        assert!(should_prevent_default(&f(1), shift));
    }

    #[test]
    fn other_f_keys_stay_with_the_browser() {
        for n in [3, 5, 6, 7, 11, 12] {
            assert!(!should_prevent_default(&f(n), plain()), "F{n}");
        }
    }

    #[test]
    fn modified_f1_stays_with_the_browser() {
        let ctrl = Modifiers {
            ctrl: true,
            ..plain()
        };
        let alt = Modifiers {
            alt: true,
            ..plain()
        };
        assert!(!should_prevent_default(&f(1), ctrl));
        assert!(!should_prevent_default(&f(1), alt));
    }

    #[test]
    fn typing_keys_claimed_tab_and_chrome_shortcuts_not() {
        assert!(should_prevent_default(&Key::Char(' '), plain()));
        assert!(should_prevent_default(&Key::ArrowDown, plain()));
        assert!(!should_prevent_default(&Key::Tab, plain()));
        let cmd = Modifiers {
            meta: true,
            ..plain()
        };
        assert!(should_prevent_default(&Key::Char('z'), cmd));
        assert!(!should_prevent_default(&Key::Char('r'), cmd));
    }

    fn ctrl() -> Modifiers {
        Modifiers {
            ctrl: true,
            ..plain()
        }
    }

    fn cmd_shift() -> Modifiers {
        Modifiers {
            meta: true,
            shift: true,
            ..plain()
        }
    }

    #[test]
    fn save_stays_with_the_browser_until_the_app_claims_it() {
        release_web_shortcut('s');
        assert!(!should_prevent_default(&Key::Char('s'), ctrl()));
        claim_web_shortcut('S');
        // Ctrl+S, Cmd+S and Shift+Cmd+S (the browser reports 'S') all claimed.
        assert!(should_prevent_default(&Key::Char('s'), ctrl()));
        let cmd = Modifiers {
            meta: true,
            ..plain()
        };
        assert!(should_prevent_default(&Key::Char('s'), cmd));
        assert!(should_prevent_default(&Key::Char('S'), cmd_shift()));
        // Never with Alt, and an unmodified 's' is plain typing either way.
        let ctrl_alt = Modifiers {
            alt: true,
            ..ctrl()
        };
        assert!(!should_prevent_default(&Key::Char('s'), ctrl_alt));
        // Other chrome shortcuts are untouched by the claim.
        assert!(!should_prevent_default(&Key::Char('p'), ctrl()));
        assert!(!should_prevent_default(&Key::Char('r'), ctrl()));
        release_web_shortcut('s');
        assert!(!should_prevent_default(&Key::Char('s'), ctrl()));
        assert!(!should_prevent_default(&Key::Char('S'), cmd_shift()));
    }

    fn cmd() -> Modifiers {
        Modifiers {
            meta: true,
            ..plain()
        }
    }

    /// Cancelling a bare copy or cut keydown cancels the browser's copy or
    /// cut command, so its `copy` / `cut` event never fires and the app's
    /// copy never reaches the system clipboard.
    #[test]
    fn bare_copy_and_cut_run_the_browser_command() {
        for key in ['c', 'x', 'C', 'X'] {
            assert!(
                !should_prevent_default(&Key::Char(key), ctrl()),
                "Ctrl+{key}"
            );
            assert!(!should_prevent_default(&Key::Char(key), cmd()), "Cmd+{key}");
        }
        // Claiming them does not bring the cancel back.
        claim_web_shortcut('c');
        claim_web_shortcut('X');
        assert!(!should_prevent_default(&Key::Char('c'), cmd()));
        assert!(!should_prevent_default(&Key::Char('x'), ctrl()));
        release_web_shortcut('c');
        release_web_shortcut('x');
    }

    #[test]
    fn shifted_copy_and_cut_stay_claimed() {
        // Ctrl+Shift+C is the browser's element inspector.
        let ctrl_shift = Modifiers {
            shift: true,
            ..ctrl()
        };
        assert!(should_prevent_default(&Key::Char('C'), ctrl_shift));
        assert!(should_prevent_default(&Key::Char('X'), cmd_shift()));
        // Alt combinations stay with the browser, as for every key.
        let cmd_alt = Modifiers { alt: true, ..cmd() };
        assert!(!should_prevent_default(&Key::Char('c'), cmd_alt));
    }

    #[test]
    fn releasing_a_built_in_key_keeps_the_clipboard_set() {
        claim_web_shortcut('z');
        release_web_shortcut('z');
        assert!(should_prevent_default(&Key::Char('z'), ctrl()));
        claim_web_shortcut('c');
        release_web_shortcut('c');
        assert!(is_web_shortcut_claimed('C'));
        assert!(is_web_shortcut_claimed('Z'));
    }

    /// Ctrl/Cmd+PageUp / PageDown switch the browser's own tabs until an app
    /// claims them (a tabbed app that switches its documents with them).
    #[test]
    fn a_named_key_chord_stays_with_the_browser_until_the_app_claims_it() {
        release_web_key_chord(&Key::PageDown);
        release_web_key_chord(&Key::PageUp);
        for key in [Key::PageDown, Key::PageUp] {
            assert!(!should_prevent_default(&key, ctrl()), "{key:?}");
            assert!(!should_prevent_default(&key, cmd()), "{key:?}");
        }
        claim_web_key_chord(Key::PageDown);
        claim_web_key_chord(Key::PageUp);
        let ctrl_shift = Modifiers {
            shift: true,
            ..ctrl()
        };
        for key in [Key::PageDown, Key::PageUp] {
            assert!(is_web_key_chord_claimed(&key));
            assert!(should_prevent_default(&key, ctrl()), "Ctrl+{key:?}");
            assert!(should_prevent_default(&key, cmd()), "Cmd+{key:?}");
            assert!(
                should_prevent_default(&key, ctrl_shift),
                "Ctrl+Shift+{key:?}"
            );
            let ctrl_alt = Modifiers {
                alt: true,
                ..ctrl()
            };
            assert!(!should_prevent_default(&key, ctrl_alt), "never with Alt");
        }
        // Other named chords are untouched, and plain PageDown is page
        // scrolling, cancelled for in-app typing either way.
        assert!(!should_prevent_default(&Key::Home, ctrl()));
        assert!(should_prevent_default(&Key::PageDown, plain()));
        release_web_key_chord(&Key::PageDown);
        release_web_key_chord(&Key::PageUp);
        assert!(!should_prevent_default(&Key::PageDown, ctrl()));
        assert!(!is_web_key_chord_claimed(&Key::PageUp));
    }

    /// A character passed as a key chord is the same claim as
    /// [`claim_web_shortcut`].
    #[test]
    fn a_character_key_chord_is_a_shortcut_claim() {
        claim_web_key_chord(Key::Char('K'));
        assert!(is_web_shortcut_claimed('k'));
        assert!(is_web_key_chord_claimed(&Key::Char('k')));
        assert!(should_prevent_default(&Key::Char('k'), ctrl()));
        release_web_key_chord(&Key::Char('k'));
        assert!(!is_web_shortcut_claimed('k'));
    }

    /// F3 / Shift+F3 open or step the browser's own page search until an app
    /// claims F3 for its find next / previous; Ctrl+F3 and Alt+F3 stay the
    /// browser's either way.
    #[test]
    fn a_bare_key_stays_with_the_browser_until_the_app_claims_it() {
        release_web_key(&f(3));
        let shift = Modifiers {
            shift: true,
            ..plain()
        };
        assert!(!should_prevent_default(&f(3), plain()));
        assert!(!should_prevent_default(&f(3), shift));
        claim_web_key(f(3));
        claim_web_key(f(3));
        assert!(is_web_key_claimed(&f(3)));
        assert!(should_prevent_default(&f(3), plain()), "F3");
        assert!(should_prevent_default(&f(3), shift), "Shift+F3");
        let alt = Modifiers {
            alt: true,
            ..plain()
        };
        assert!(!should_prevent_default(&f(3), alt), "never with Alt");
        assert!(!should_prevent_default(&f(3), ctrl()), "Ctrl+F3 is a chord");
        // Other F-keys keep their browser meaning; F1 stays claimed.
        assert!(!should_prevent_default(&f(5), plain()));
        assert!(is_web_key_claimed(&f(1)));
        release_web_key(&f(3));
        assert!(!is_web_key_claimed(&f(3)));
        assert!(!should_prevent_default(&f(3), plain()));
        // Releasing the built-in F1 keeps it claimed.
        release_web_key(&f(1));
        assert!(should_prevent_default(&f(1), plain()));
    }
}
