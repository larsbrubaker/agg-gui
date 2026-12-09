//! `ThemePreference` resolution and its palettes.
//!
//! `System` follows the OS through `detect_system_theme` (`system_theme.rs`);
//! these tests pin that resolving a preference always lands on a concrete
//! palette (Dark or Light), that the explicit choices keep their palettes, and
//! that the persisted keys still round-trip. They do not assume which theme the
//! host OS is in.

use crate::{detect_system_theme, ThemePreference, Visuals};

const ALL: [ThemePreference; 3] = [
    ThemePreference::Dark,
    ThemePreference::Light,
    ThemePreference::System,
];

#[test]
fn resolve_never_returns_system() {
    for pref in ALL {
        assert_ne!(pref.resolve(), ThemePreference::System, "{pref:?}");
    }
}

#[test]
fn resolve_keeps_explicit_choices() {
    assert_eq!(ThemePreference::Dark.resolve(), ThemePreference::Dark);
    assert_eq!(ThemePreference::Light.resolve(), ThemePreference::Light);
}

#[test]
fn system_resolves_to_the_detected_os_theme() {
    let detected = detect_system_theme();
    assert_ne!(detected, ThemePreference::System);
    assert_eq!(ThemePreference::System.resolve(), detected);
}

#[test]
fn for_preference_light_and_dark_are_the_built_in_palettes() {
    let light = Visuals::for_preference(ThemePreference::Light);
    assert_eq!(light.bg_color, Visuals::light().bg_color);
    assert_eq!(light.text_color, Visuals::light().text_color);
    assert!(!light.is_dark());

    let dark = Visuals::for_preference(ThemePreference::Dark);
    assert_eq!(dark.bg_color, Visuals::dark().bg_color);
    assert_eq!(dark.text_color, Visuals::dark().text_color);
    assert!(dark.is_dark());
}

#[test]
fn for_preference_system_matches_the_resolved_palette() {
    let system = Visuals::for_preference(ThemePreference::System);
    let resolved = Visuals::for_preference(ThemePreference::System.resolve());
    assert_eq!(system.bg_color, resolved.bg_color);
    assert_eq!(
        system.is_dark(),
        ThemePreference::System.resolve() == ThemePreference::Dark
    );
}

#[test]
fn keys_round_trip() {
    for pref in ALL {
        assert_eq!(ThemePreference::from_key(pref.key()), Some(pref));
    }
    assert_eq!(ThemePreference::from_key("sepia"), None);
}
