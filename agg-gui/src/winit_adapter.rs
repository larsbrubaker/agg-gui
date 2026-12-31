//! Bridge between `winit` types and this crate's input/cursor types.
//!
//! Enabled with the `winit-adapter` feature.  Host crates that use
//! winit for window/event handling forward raw `winit` events through
//! these helpers instead of re-implementing the mapping themselves.

use winit::event::{KeyEvent as WinitKeyEvent, MouseButton as WinitMouseButton};
use winit::keyboard::{Key as WinitKey, ModifiersState, NamedKey};
use winit::window::{CursorIcon as WinitCursor, Window as WinitWindow};

#[cfg(any(
    target_os = "windows",
    target_os = "macos",
    target_os = "linux",
    target_os = "redox"
))]
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;

use crate::cursor::CursorIcon;
use crate::event::{Key, Modifiers, MouseButton};

/// Map a winit [`MouseButton`](WinitMouseButton) to this crate's
/// [`MouseButton`].  Back and Forward map to `Other(3)` and `Other(4)`,
/// the DOM `MouseEvent.button` numbers the web shell forwards for the same
/// buttons, so apps see one value on every platform.  Other platform button
/// numbers pass through as `Other(n)`.
pub fn mouse_button(b: WinitMouseButton) -> MouseButton {
    match b {
        WinitMouseButton::Left => MouseButton::Left,
        WinitMouseButton::Right => MouseButton::Right,
        WinitMouseButton::Middle => MouseButton::Middle,
        WinitMouseButton::Back => MouseButton::Other(3),
        WinitMouseButton::Forward => MouseButton::Other(4),
        WinitMouseButton::Other(n) => MouseButton::Other(n as u8),
    }
}

/// A trackpad gesture's winit phase as the virtual fingers' phase (C#
/// `MacTrackpadGestures.ToPhase`): a cancelled gesture ends like a finished
/// one.
pub fn trackpad_phase(
    phase: winit::event::TouchPhase,
) -> crate::trackpad_pinch_fingers::TrackpadGesturePhase {
    use crate::trackpad_pinch_fingers::TrackpadGesturePhase;
    match phase {
        winit::event::TouchPhase::Started => TrackpadGesturePhase::Began,
        winit::event::TouchPhase::Moved => TrackpadGesturePhase::Changed,
        winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled => {
            TrackpadGesturePhase::Ended
        }
    }
}

/// Map a winit [`ModifiersState`] to this crate's [`Modifiers`].
pub fn modifiers(s: ModifiersState) -> Modifiers {
    Modifiers {
        shift: s.shift_key(),
        ctrl: s.control_key(),
        alt: s.alt_key(),
        // winit's "super" is the platform "command" key: Cmd (macOS),
        // Windows key (Windows), Super (X11).
        meta: s.super_key(),
    }
}

/// Map a winit logical key to this crate's [`Key`].  Returns `None` for
/// keys that don't have a direct equivalent (e.g. F-keys, media keys —
/// hosts can still inspect the raw winit event if they need them).
pub fn key(k: &WinitKey) -> Option<Key> {
    Some(match k {
        WinitKey::Named(NamedKey::ArrowUp) => Key::ArrowUp,
        WinitKey::Named(NamedKey::ArrowDown) => Key::ArrowDown,
        WinitKey::Named(NamedKey::ArrowLeft) => Key::ArrowLeft,
        WinitKey::Named(NamedKey::ArrowRight) => Key::ArrowRight,
        WinitKey::Named(NamedKey::Enter) => Key::Enter,
        WinitKey::Named(NamedKey::Space) => Key::Char(' '),
        WinitKey::Named(NamedKey::Tab) => Key::Tab,
        WinitKey::Named(NamedKey::Escape) => Key::Escape,
        WinitKey::Named(NamedKey::Backspace) => Key::Backspace,
        WinitKey::Named(NamedKey::Home) => Key::Home,
        WinitKey::Named(NamedKey::End) => Key::End,
        WinitKey::Named(NamedKey::Delete) => Key::Delete,
        WinitKey::Named(NamedKey::Insert) => Key::Insert,
        WinitKey::Named(NamedKey::PageUp) => Key::PageUp,
        WinitKey::Named(NamedKey::PageDown) => Key::PageDown,
        WinitKey::Character(s) => Key::Char(s.chars().next()?),
        // F1..F24 become `Key::F(n)`; winit's Debug name for them is "F5".
        WinitKey::Named(named) if function_key(*named).is_some() => function_key(*named)?,
        // Parity with `web_adapter::key`: any other named key round-trips
        // as `Key::Other(name)` (the Debug name matches the browser's
        // `KeyboardEvent.key` for these — "Shift", "Control", "F5", …) so
        // hosts can bind them (e.g. Shift as a game fire button).
        WinitKey::Named(other) => Key::Other(format!("{other:?}")),
        _ => return None,
    })
}

/// The function key a winit [`NamedKey`] is (`F1` ... `F24`), as `Key::F(n)`.
/// Winit names F1..F35; F25 and above stay `Key::Other`.
fn function_key(named: NamedKey) -> Option<Key> {
    Key::function_key_from_name(&format!("{named:?}"))
}

/// Map a full winit key event to this crate's [`Key`].
///
/// Clipboard shortcuts on Windows can carry control-character text such as
/// `\x03` for Ctrl+C.  Winit's modifier-supplement key keeps the user's base
/// key, so shortcut handlers still see `Key::Char('c')`.
pub fn key_event(event: &WinitKeyEvent, mods: Modifiers) -> Option<Key> {
    key(&shortcut_logical_key(event, mods))
}

/// The physical key's W3C `KeyboardEvent.code` name, for
/// [`crate::event::with_physical_key`]. winit names its codes as the W3C does,
/// but for the Command / Windows keys (`"SuperLeft"`).
pub fn physical_key(key: &winit::keyboard::PhysicalKey) -> Option<String> {
    match key {
        winit::keyboard::PhysicalKey::Code(code) => Some(format!("{code:?}")),
        winit::keyboard::PhysicalKey::Unidentified(_) => None,
    }
}

#[cfg(any(
    target_os = "windows",
    target_os = "macos",
    target_os = "linux",
    target_os = "redox"
))]
fn shortcut_logical_key(event: &WinitKeyEvent, mods: Modifiers) -> WinitKey {
    shortcut_logical_key_from_keys(
        event.logical_key.clone(),
        event.key_without_modifiers(),
        mods,
    )
}

#[cfg(not(any(
    target_os = "windows",
    target_os = "macos",
    target_os = "linux",
    target_os = "redox"
)))]
fn shortcut_logical_key(event: &WinitKeyEvent, _: Modifiers) -> WinitKey {
    event.logical_key.clone()
}

fn shortcut_logical_key_from_keys(
    logical_key: WinitKey,
    modifierless_key: WinitKey,
    mods: Modifiers,
) -> WinitKey {
    if mods.ctrl || mods.meta {
        modifierless_key
    } else {
        logical_key
    }
}

/// Translate a [`CursorIcon`] to winit's [`CursorIcon`](WinitCursor).
/// `CursorIcon::None` falls back to `Default` — callers who want the
/// cursor actually hidden should use [`apply_cursor`] which handles the
/// `set_cursor_visible(false)` case.
pub fn cursor_icon(icon: CursorIcon) -> WinitCursor {
    match icon {
        CursorIcon::Default => WinitCursor::Default,
        CursorIcon::None => WinitCursor::Default,
        CursorIcon::ContextMenu => WinitCursor::ContextMenu,
        CursorIcon::Help => WinitCursor::Help,
        CursorIcon::PointingHand => WinitCursor::Pointer,
        CursorIcon::Progress => WinitCursor::Progress,
        CursorIcon::Wait => WinitCursor::Wait,
        CursorIcon::Cell => WinitCursor::Cell,
        CursorIcon::Crosshair => WinitCursor::Crosshair,
        CursorIcon::Text => WinitCursor::Text,
        CursorIcon::VerticalText => WinitCursor::VerticalText,
        CursorIcon::Alias => WinitCursor::Alias,
        CursorIcon::Copy => WinitCursor::Copy,
        CursorIcon::Move => WinitCursor::Move,
        CursorIcon::NoDrop => WinitCursor::NoDrop,
        CursorIcon::NotAllowed => WinitCursor::NotAllowed,
        CursorIcon::Grab => WinitCursor::Grab,
        CursorIcon::Grabbing => WinitCursor::Grabbing,
        CursorIcon::AllScroll => WinitCursor::AllScroll,
        CursorIcon::ResizeHorizontal => WinitCursor::EwResize,
        CursorIcon::ResizeNeSw => WinitCursor::NeswResize,
        CursorIcon::ResizeNwSe => WinitCursor::NwseResize,
        CursorIcon::ResizeVertical => WinitCursor::NsResize,
        CursorIcon::ResizeEast => WinitCursor::EResize,
        CursorIcon::ResizeSouthEast => WinitCursor::SeResize,
        CursorIcon::ResizeSouth => WinitCursor::SResize,
        CursorIcon::ResizeSouthWest => WinitCursor::SwResize,
        CursorIcon::ResizeWest => WinitCursor::WResize,
        CursorIcon::ResizeNorthWest => WinitCursor::NwResize,
        CursorIcon::ResizeNorth => WinitCursor::NResize,
        CursorIcon::ResizeNorthEast => WinitCursor::NeResize,
        CursorIcon::ResizeColumn => WinitCursor::ColResize,
        CursorIcon::ResizeRow => WinitCursor::RowResize,
        CursorIcon::ZoomIn => WinitCursor::ZoomIn,
        CursorIcon::ZoomOut => WinitCursor::ZoomOut,
    }
}

/// Apply a [`CursorIcon`] to a winit window, handling cursor hiding.
/// Call after forwarding a mouse event to [`App`](crate::App) (which
/// updates the thread-local via `cursor::reset_cursor_icon` + widget
/// dispatch) so the hover target's preferred cursor is reflected.
pub fn apply_cursor(window: &WinitWindow, icon: CursorIcon) {
    if icon == CursorIcon::None {
        window.set_cursor_visible(false);
    } else {
        window.set_cursor_visible(true);
        window.set_cursor(cursor_icon(icon));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_and_forward_buttons_match_dom_button_numbers() {
        assert_eq!(mouse_button(WinitMouseButton::Back), MouseButton::Other(3));
        assert_eq!(
            mouse_button(WinitMouseButton::Forward),
            MouseButton::Other(4)
        );
        assert_eq!(mouse_button(WinitMouseButton::Middle), MouseButton::Middle);
    }

    fn shortcut_key(logical_key: WinitKey, modifierless_key: WinitKey, mods: Modifiers) -> Key {
        key(&shortcut_logical_key_from_keys(
            logical_key,
            modifierless_key,
            mods,
        ))
        .unwrap()
    }

    #[test]
    fn ctrl_clipboard_shortcuts_use_modifierless_character() {
        let mods = Modifiers {
            ctrl: true,
            ..Modifiers::default()
        };

        assert_eq!(
            shortcut_key(
                WinitKey::Character("\u{3}".into()),
                WinitKey::Character("c".into()),
                mods,
            ),
            Key::Char('c')
        );
        assert_eq!(
            shortcut_key(
                WinitKey::Character("\u{16}".into()),
                WinitKey::Character("v".into()),
                mods,
            ),
            Key::Char('v')
        );
    }

    #[test]
    fn physical_keys_have_the_browsers_names() {
        use winit::keyboard::{KeyCode, PhysicalKey};
        for (code, name) in [
            (KeyCode::KeyZ, "KeyZ"),
            (KeyCode::Slash, "Slash"),
            (KeyCode::ShiftLeft, "ShiftLeft"),
            (KeyCode::ArrowLeft, "ArrowLeft"),
            (KeyCode::Digit1, "Digit1"),
        ] {
            assert_eq!(
                physical_key(&PhysicalKey::Code(code)).as_deref(),
                Some(name)
            );
        }
    }

    #[test]
    fn function_keys_map_to_named_variants() {
        for (named, n) in [
            (NamedKey::F1, 1),
            (NamedKey::F5, 5),
            (NamedKey::F10, 10),
            (NamedKey::F12, 12),
            (NamedKey::F24, 24),
        ] {
            assert_eq!(key(&WinitKey::Named(named)), Some(Key::F(n)));
        }
        // Beyond F24 and non-F keys keep their `Other` name.
        assert_eq!(
            key(&WinitKey::Named(NamedKey::F25)),
            Some(Key::Other("F25".into()))
        );
        assert_eq!(
            key(&WinitKey::Named(NamedKey::Shift)),
            Some(Key::Other("Shift".into()))
        );
    }

    #[test]
    fn page_keys_map_to_dedicated_variants() {
        // Multiline editors rely on these delivering as real navigation keys
        // (not `Key::Other`) so their PageUp/PageDown handlers fire.
        assert_eq!(key(&WinitKey::Named(NamedKey::PageUp)), Some(Key::PageUp));
        assert_eq!(
            key(&WinitKey::Named(NamedKey::PageDown)),
            Some(Key::PageDown)
        );
    }

    #[test]
    fn plain_text_input_keeps_logical_character() {
        assert_eq!(
            shortcut_key(
                WinitKey::Character("C".into()),
                WinitKey::Character("c".into()),
                Modifiers::default(),
            ),
            Key::Char('C')
        );
    }
}
