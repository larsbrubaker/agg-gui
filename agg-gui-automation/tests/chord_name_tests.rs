//! Rust-only tests of chords by name (`src/key_mapping.rs`):
//! `chord_from_name`'s table and refusals, and the event sequences
//! `chord_events` and `char_events` give for a real key press, compared
//! with what agg-gui-shell sends (`shell_loop.rs`'s `ModifiersChanged` and
//! `KeyboardInput` arms through `agg_gui::winit_adapter`).

use agg_gui::shell_input::ForwarderEvent;
use agg_gui::{Key, Modifiers};
use agg_gui_automation::key_mapping::{char_events, chord_events, chord_from_name};

fn mods(ctrl: bool, shift: bool, alt: bool, meta: bool) -> Modifiers {
    Modifiers {
        shift,
        ctrl,
        alt,
        meta,
    }
}

const NONE: Modifiers = Modifiers {
    shift: false,
    ctrl: false,
    alt: false,
    meta: false,
};

#[test]
fn rust_only_named_keys_read_as_the_keys_the_winit_adapter_reports() {
    let table = [
        ("enter", Key::Enter),
        ("Return", Key::Enter),
        ("tab", Key::Tab),
        ("esc", Key::Escape),
        ("ESCAPE", Key::Escape),
        ("delete", Key::Delete),
        ("backspace", Key::Backspace),
        ("insert", Key::Insert),
        ("up", Key::ArrowUp),
        ("down", Key::ArrowDown),
        ("left", Key::ArrowLeft),
        ("right", Key::ArrowRight),
        ("home", Key::Home),
        ("end", Key::End),
        ("pageup", Key::PageUp),
        ("pagedown", Key::PageDown),
        ("space", Key::Char(' ')),
        ("f1", Key::F(1)),
        ("F12", Key::F(12)),
        ("a", Key::Char('a')),
        ("Z", Key::Char('z')),
        ("0", Key::Char('0')),
        ("9", Key::Char('9')),
    ];
    for (name, key) in table {
        assert_eq!(chord_from_name(name), Ok((key, NONE)), "{name}");
    }
}

#[test]
fn rust_only_modifiers_combine_and_a_chord_keeps_the_unmodified_letter() {
    assert_eq!(
        chord_from_name("ctrl+z"),
        Ok((Key::Char('z'), mods(true, false, false, false)))
    );
    // The adapter reports the key without modifiers when Ctrl or Meta is
    // held, so Ctrl+Shift+S is a lower-case 's'.
    assert_eq!(
        chord_from_name("Ctrl+Shift+S"),
        Ok((Key::Char('s'), mods(true, true, false, false)))
    );
    assert_eq!(
        chord_from_name("cmd+shift+z"),
        Ok((Key::Char('z'), mods(false, true, false, true)))
    );
    assert_eq!(
        chord_from_name("alt + f4"),
        Ok((Key::F(4), mods(false, false, true, false)))
    );
    // Shift alone types the capital, as the adapter's logical key does.
    assert_eq!(
        chord_from_name("shift+a"),
        Ok((Key::Char('A'), mods(false, true, false, false)))
    );
    assert_eq!(
        chord_from_name("shift+tab"),
        Ok((Key::Tab, mods(false, true, false, false)))
    );
}

#[test]
fn rust_only_unknown_names_are_refused_with_the_part_named() {
    for (name, says) in [
        ("", "names no key"),
        ("ctrl+", "names no key"),
        ("ctrl", "unknown key \"ctrl\""),
        ("hyper+a", "unknown modifier \"hyper\""),
        ("ctrl++a", "empty part"),
        ("enterr", "unknown key \"enterr\""),
        ("f0", "unknown key \"f0\""),
        ("f25", "unknown key \"f25\""),
        ("ab", "unknown key \"ab\""),
        ("\u{e9}", "unknown key"),
        ("ctrl+plus+a", "unknown modifier \"plus\""),
    ] {
        let refusal = chord_from_name(name).expect_err(name);
        assert!(refusal.contains(says), "{name:?}: {refusal}");
    }
}

/// The events as text: `ForwarderEvent` has no `PartialEq`.
fn spelled(events: &[ForwarderEvent]) -> Vec<String> {
    events.iter().map(|e| format!("{e:?}")).collect()
}

#[test]
fn rust_only_a_chord_presses_its_modifiers_around_the_key_like_the_shell() {
    let (key, held) = chord_from_name("ctrl+shift+s").expect("a chord");
    let ctrl = mods(true, false, false, false);
    let expected = vec![
        ForwarderEvent::ModifiersChanged(ctrl),
        ForwarderEvent::KeyDown {
            key: Key::Other("Control".into()),
            modifiers: None,
        },
        ForwarderEvent::ModifiersChanged(held),
        ForwarderEvent::KeyDown {
            key: Key::Other("Shift".into()),
            modifiers: None,
        },
        ForwarderEvent::KeyDown {
            key: Key::Char('s'),
            modifiers: None,
        },
        ForwarderEvent::KeyUp {
            key: Key::Char('s'),
            modifiers: None,
        },
        ForwarderEvent::ModifiersChanged(ctrl),
        ForwarderEvent::KeyUp {
            key: Key::Other("Shift".into()),
            modifiers: None,
        },
        ForwarderEvent::ModifiersChanged(NONE),
        ForwarderEvent::KeyUp {
            key: Key::Other("Control".into()),
            modifiers: None,
        },
    ];
    assert_eq!(spelled(&chord_events(&key, held)), spelled(&expected));
}

#[test]
fn rust_only_a_plain_key_and_a_typed_character_are_a_down_and_an_up() {
    let down_up = |key: Key| {
        spelled(&[
            ForwarderEvent::KeyDown {
                key: key.clone(),
                modifiers: None,
            },
            ForwarderEvent::KeyUp {
                key,
                modifiers: None,
            },
        ])
    };
    let (enter, held) = chord_from_name("enter").expect("a key");
    assert_eq!(spelled(&chord_events(&enter, held)), down_up(Key::Enter));
    assert_eq!(spelled(&char_events('Q')), down_up(Key::Char('Q')));
    assert_eq!(spelled(&char_events('\n')), down_up(Key::Enter));
    assert_eq!(spelled(&char_events('\t')), down_up(Key::Tab));
}

#[test]
fn rust_only_any_printable_ascii_character_is_a_key_and_plus_and_minus_have_names() {
    let ctrl = mods(true, false, false, false);
    let shift = mods(false, true, false, false);
    for (name, key, held) in [
        ("ctrl+=", '=', ctrl),
        ("ctrl+-", '-', ctrl),
        ("ctrl+/", '/', ctrl),
        ("ctrl+plus", '+', ctrl),
        ("ctrl+MINUS", '-', ctrl),
        ("minus", '-', NONE),
        ("!", '!', NONE),
        // Only letters change case; what Shift makes of `=` is the layout's.
        ("shift+=", '=', shift),
        ("shift+plus", '+', shift),
        ("shift+7", '7', shift),
    ] {
        assert_eq!(chord_from_name(name), Ok((Key::Char(key), held)), "{name}");
    }
}
