//! From C# [`Keys`] strokes to the key events agg-gui's `App` takes.
//!
//! agg-gui has no separate KeyPress: a stroke that types a character is
//! `Key::Char(c)`, and named keys (`{Enter}`, `{Left}`) are their own `Key`
//! variants, spelled the way `agg_gui::winit_adapter` reports them so a
//! simulated stroke reaches widgets exactly as a real one does.  The C#
//! Control bit is the platform's *command* modifier — Cmd on macOS, Ctrl
//! elsewhere — so `"^a"` selects all on every OS (a deliberate change from
//! C#, which sent a literal Control on the Mac).
//!
//! Chords by name — `"ctrl+z"`, `"ctrl+shift+s"`, `"enter"` — are for a host
//! driven from outside (an agent naming the keys to press):
//! [`chord_from_name`] reads a name into the key and modifiers a real
//! keyboard press produces, and [`chord_events`] and [`char_events`] give the
//! [`ForwarderEvent`]s `agg-gui-shell` sends for that press, so an injected
//! chord is indistinguishable from a real one. Unlike the C#-style strokes
//! above, a name's `ctrl` is the physical Control key on every platform and
//! `meta` (`cmd`, `super`) the Cmd/Windows key: a name says which key is
//! pressed, not what it means on this platform.

use agg_gui::platform::{current_platform, Platform};
use agg_gui::shell_input::ForwarderEvent;
use agg_gui::{Key, Modifiers};

use crate::keys::Keys;
use crate::typed_key_parser::TypedKey;

impl Keys {
    /// The agg-gui key for this value's key code (modifier bits ignored).
    ///
    /// Letters become their lower-case `Key::Char` (a real keyboard reports
    /// the unshifted letter with a chord), digits and the OEM punctuation
    /// keys become the character on the key, and keys agg-gui has no variant
    /// for become `Key::Other` with the name winit/the browser use
    /// (`"F4"`, `"Shift"`), falling back to the C# member name.
    pub fn to_agg_key(self) -> Key {
        let code = self.key_code();
        let c = code.0;
        let named = match code {
            Keys::BACK => Some(Key::Backspace),
            Keys::DELETE => Some(Key::Delete),
            Keys::INSERT => Some(Key::Insert),
            Keys::LEFT => Some(Key::ArrowLeft),
            Keys::RIGHT => Some(Key::ArrowRight),
            Keys::UP => Some(Key::ArrowUp),
            Keys::DOWN => Some(Key::ArrowDown),
            Keys::HOME => Some(Key::Home),
            Keys::END => Some(Key::End),
            Keys::PAGE_UP => Some(Key::PageUp),
            Keys::PAGE_DOWN => Some(Key::PageDown),
            Keys::TAB => Some(Key::Tab),
            Keys::ENTER => Some(Key::Enter),
            Keys::ESCAPE => Some(Key::Escape),
            Keys::SPACE => Some(Key::Char(' ')),
            Keys::MULTIPLY => Some(Key::Char('*')),
            Keys::ADD => Some(Key::Char('+')),
            Keys::SUBTRACT => Some(Key::Char('-')),
            Keys::DECIMAL => Some(Key::Char('.')),
            Keys::DIVIDE => Some(Key::Char('/')),
            Keys::OEM_SEMICOLON => Some(Key::Char(';')),
            Keys::OEMPLUS => Some(Key::Char('=')),
            Keys::OEMCOMMA => Some(Key::Char(',')),
            Keys::OEM_MINUS => Some(Key::Char('-')),
            Keys::OEM_PERIOD => Some(Key::Char('.')),
            Keys::OEM_QUESTION => Some(Key::Char('/')),
            Keys::OEMTILDE => Some(Key::Char('`')),
            Keys::OEM_OPEN_BRACKETS => Some(Key::Char('[')),
            Keys::OEM_PIPE => Some(Key::Char('\\')),
            Keys::OEM_CLOSE_BRACKETS => Some(Key::Char(']')),
            Keys::OEM_QUOTES => Some(Key::Char('\'')),
            Keys::SHIFT_KEY | Keys::L_SHIFT_KEY | Keys::R_SHIFT_KEY => {
                Some(Key::Other("Shift".into()))
            }
            Keys::CONTROL_KEY | Keys::L_CONTROL_KEY | Keys::R_CONTROL_KEY => {
                Some(Key::Other("Control".into()))
            }
            Keys::MENU | Keys::L_MENU | Keys::R_MENU => Some(Key::Other("Alt".into())),
            Keys::L_WIN | Keys::R_WIN => Some(Key::Other("Super".into())),
            Keys::CAPS_LOCK => Some(Key::Other("CapsLock".into())),
            Keys::NUM_LOCK => Some(Key::Other("NumLock".into())),
            Keys::SCROLL => Some(Key::Other("ScrollLock".into())),
            Keys::APPS => Some(Key::Other("ContextMenu".into())),
            _ => None,
        };
        if let Some(key) = named {
            return key;
        }
        if (Keys::A.0..=Keys::Z.0).contains(&c) {
            return Key::Char(char::from(b'a' + (c - Keys::A.0) as u8));
        }
        if (Keys::D0.0..=Keys::D9.0).contains(&c) {
            return Key::Char(char::from(b'0' + (c - Keys::D0.0) as u8));
        }
        if (Keys::NUM_PAD0.0..=Keys::NUM_PAD9.0).contains(&c) {
            return Key::Char(char::from(b'0' + (c - Keys::NUM_PAD0.0) as u8));
        }
        if (Keys::F1.0..=Keys::F24.0).contains(&c) {
            return Key::F((c - Keys::F1.0 + 1) as u8);
        }
        Key::Other(code.to_string())
    }

    /// The agg-gui modifiers for this value's modifier bits: Control is the
    /// platform command modifier (meta on macOS, ctrl elsewhere); the
    /// Rust-only [`Keys::PHYSICAL_CONTROL`] is ctrl and [`Keys::META`] meta on
    /// every platform.
    pub fn to_agg_modifiers(self) -> Modifiers {
        let command = self.contains(Keys::CONTROL);
        let on_mac = current_platform() == Platform::MacOS;
        Modifiers {
            shift: self.contains(Keys::SHIFT),
            ctrl: (command && !on_mac) || self.contains(Keys::PHYSICAL_CONTROL),
            alt: self.contains(Keys::ALT),
            meta: (command && on_mac) || self.contains(Keys::META),
        }
    }
}

impl TypedKey {
    /// The agg-gui key this stroke presses: the typed character when it has
    /// one, otherwise the key code's key.
    pub fn agg_key(&self) -> Key {
        if self.has_character() {
            Key::Char(self.character())
        } else {
            self.key().to_agg_key()
        }
    }

    /// The agg-gui modifiers held for this stroke.
    pub fn agg_modifiers(&self) -> Modifiers {
        self.key().to_agg_modifiers()
    }
}

/// The key and modifiers a real press of the chord `name` produces, as
/// agg-gui-shell's winit adapter reports them (`agg_gui::winit_adapter`).
///
/// `name` is `+`-separated, case-insensitive: modifiers (`ctrl`/`control`,
/// `shift`, `alt`/`option`, `meta`/`cmd`/`command`/`super`/`win`) then one
/// key: any one printable ASCII character (`a`, `7`, `=`, `-`, `/`), `plus`
/// and `minus` (since `+` separates the parts), `enter`/`return`, `tab`,
/// `esc`/`escape`, `delete`/`del`, `backspace`, `insert`/`ins`, `up`,
/// `down`, `left`, `right`, `home`, `end`, `pageup`/`pgup`,
/// `pagedown`/`pgdn`, `space`, `f1`-`f24`.
///
/// A letter comes back lower-case, the unmodified key, as the adapter reports
/// it for a chord with Ctrl or Meta; with Shift alone it comes back
/// upper-case, the character a real Shift press types. Any other character
/// stays as named whatever is held (what Shift makes of a digit or `=`
/// depends on the layout).
/// Anything else — an unknown key or modifier, a modifier with no key, an
/// empty part — is refused with a message naming it.
pub fn chord_from_name(name: &str) -> Result<(Key, Modifiers), String> {
    let parts: Vec<String> = name
        .split('+')
        .map(|part| part.trim().to_ascii_lowercase())
        .collect();
    let Some((key_name, modifier_names)) = parts.split_last() else {
        return Err(format!("empty key chord {name:?}"));
    };
    let mut mods = Modifiers::default();
    for modifier in modifier_names {
        match modifier.as_str() {
            "ctrl" | "control" => mods.ctrl = true,
            "shift" => mods.shift = true,
            "alt" | "option" => mods.alt = true,
            "meta" | "cmd" | "command" | "super" | "win" => mods.meta = true,
            "" => return Err(format!("key chord {name:?} has an empty part")),
            other => return Err(format!("unknown modifier {other:?} in key chord {name:?}")),
        }
    }
    let key = named_key(key_name).ok_or_else(|| {
        if key_name.is_empty() {
            format!("key chord {name:?} names no key")
        } else {
            format!("unknown key {key_name:?} in key chord {name:?}")
        }
    })?;
    let key = match key {
        Key::Char(c) if c.is_ascii_lowercase() && mods.shift && !(mods.ctrl || mods.meta) => {
            Key::Char(c.to_ascii_uppercase())
        }
        key => key,
    };
    Ok((key, mods))
}

/// The key one lower-case key name stands for; see [`chord_from_name`].
fn named_key(name: &str) -> Option<Key> {
    Some(match name {
        "enter" | "return" => Key::Enter,
        "tab" => Key::Tab,
        "esc" | "escape" => Key::Escape,
        "delete" | "del" => Key::Delete,
        "backspace" => Key::Backspace,
        "insert" | "ins" => Key::Insert,
        "up" => Key::ArrowUp,
        "down" => Key::ArrowDown,
        "left" => Key::ArrowLeft,
        "right" => Key::ArrowRight,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" | "pgup" => Key::PageUp,
        "pagedown" | "pgdn" => Key::PageDown,
        "space" => Key::Char(' '),
        "plus" => Key::Char('+'),
        "minus" => Key::Char('-'),
        _ => {
            let mut chars = name.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if c.is_ascii_graphic() => Key::Char(c),
                _ => {
                    // `Key::function_key_from_name` reads winit's "F5".
                    let f = name.strip_prefix('f')?;
                    Key::function_key_from_name(&format!("F{f}"))?
                }
            }
        }
    })
}

/// The modifier keys `mods` holds, in the order a chord presses them (Ctrl,
/// Shift, Alt, Meta), each with the modifiers held once it is down. The keys
/// are the ones [`SimulatedInput`](crate::SimulatedInput) presses for the
/// same modifiers (`Keys::to_agg_key`: `"Control"`, `"Shift"`, `"Alt"`,
/// `"Super"`).
fn modifier_presses(mods: Modifiers) -> Vec<(Key, Modifiers)> {
    let mut held = Modifiers::default();
    let mut presses = Vec::new();
    for (on, key, set) in [
        (
            mods.ctrl,
            Keys::CONTROL_KEY,
            (|m: &mut Modifiers| m.ctrl = true) as fn(&mut Modifiers),
        ),
        (mods.shift, Keys::SHIFT_KEY, |m| m.shift = true),
        (mods.alt, Keys::MENU, |m| m.alt = true),
        (mods.meta, Keys::L_WIN, |m| m.meta = true),
    ] {
        if on {
            set(&mut held);
            presses.push((key.to_agg_key(), held));
        }
    }
    presses
}

/// The events agg-gui-shell sends for a real press of `key` with `mods`
/// held (a key and modifiers from [`chord_from_name`]): each modifier goes
/// down (`ModifiersChanged` with it held, then its `KeyDown`), the key goes
/// down and up, then the modifiers come up in reverse (`ModifiersChanged`
/// without it, then its `KeyUp`). Key events carry `modifiers: None`, as the
/// shell's do: the input forwarder fills in the modifiers it tracks from the
/// `ModifiersChanged` events.
pub fn chord_events(key: &Key, mods: Modifiers) -> Vec<ForwarderEvent> {
    let presses = modifier_presses(mods);
    let mut events = Vec::with_capacity(presses.len() * 4 + 2);
    for (modifier, held) in &presses {
        events.push(ForwarderEvent::ModifiersChanged(*held));
        events.push(ForwarderEvent::KeyDown {
            key: modifier.clone(),
            modifiers: None,
        });
    }
    events.push(ForwarderEvent::KeyDown {
        key: key.clone(),
        modifiers: None,
    });
    events.push(ForwarderEvent::KeyUp {
        key: key.clone(),
        modifiers: None,
    });
    for (i, (modifier, _)) in presses.iter().enumerate().rev() {
        let still_held = if i == 0 {
            Modifiers::default()
        } else {
            presses[i - 1].1
        };
        events.push(ForwarderEvent::ModifiersChanged(still_held));
        events.push(ForwarderEvent::KeyUp {
            key: modifier.clone(),
            modifiers: None,
        });
    }
    events
}

/// The events agg-gui-shell sends for a key that types `c`: its `KeyDown`
/// and `KeyUp` as `Key::Char(c)` (`'\n'` and `'\r'` each as `Key::Enter`,
/// `'\t'` as `Key::Tab`), which is how winit reports typing outside an input
/// method. A caller typing text with CRLF line ends normalises them to `'\n'`
/// first, or each line end presses Enter twice.
/// No modifier events: whether the sender's layout needs Shift for `c` is
/// not something the widgets read.
pub fn char_events(c: char) -> Vec<ForwarderEvent> {
    let key = match c {
        '\n' | '\r' => Key::Enter,
        '\t' => Key::Tab,
        c => Key::Char(c),
    };
    chord_events(&key, Modifiers::default())
}
