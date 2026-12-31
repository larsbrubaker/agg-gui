//! The operating system's light / dark setting, for [`ThemePreference::System`].
//!
//! [`detect_system_theme`] asks the OS which theme the user has chosen and
//! answers [`ThemePreference::Dark`] or [`ThemePreference::Light`];
//! [`ThemePreference::resolve`] and [`Visuals::for_preference`] (both in
//! `theme.rs`) call it so `System` follows the OS instead of always meaning
//! Dark.
//!
//! The reading comes from the `dark-light` crate behind the `system-theme`
//! feature (default-on):
//! - Windows: the `AppsUseLightTheme` registry value of the current user.
//! - macOS: the user's `AppleInterfaceStyle` default. An appearance the app
//!   sets on itself does not change the answer.
//! - Linux and the BSDs: the freedesktop portal's `color-scheme` over D-Bus
//!   (a new session-bus connection on every call). It is the only source: a
//!   desktop that runs no portal, or one too old to have the `ReadOne` call,
//!   gives no answer.
//! - wasm32: the page's `prefers-color-scheme` media query (`matchMedia`).
//!
//! There is no change notification: an app that wants to follow the user
//! switching the OS theme while it runs polls. A synchronous call is cheap on
//! Windows (one registry read, about 20 µs), macOS (a user defaults read,
//! about 1 µs) and in the browser, but on Linux it opens a D-Bus connection,
//! which can take milliseconds or, with a slow bus, far longer. So an app
//! polling from its UI thread calls [`system_theme_cached`] instead: it
//! answers at once from the last reading and, at most every
//! [`SYSTEM_THEME_REFRESH`], starts a fresh reading on a background thread
//! (Windows, Linux and the BSDs). macOS reads on the calling thread, a
//! reading costing less than a thread would; wasm32 reads directly too,
//! `matchMedia` being cheap and threads unavailable.
//!
//! An OS that reports no preference, or cannot be asked, reads as Light, the
//! OS default everywhere. Without the `system-theme` feature nothing is asked and the
//! answer is always Dark, the crate's default palette, so a minimal build
//! carries no OS-settings dependencies (on Linux `dark-light` brings zbus).
//!
//! [`Visuals::for_preference`]: crate::theme::Visuals::for_preference

use std::time::Duration;

use crate::theme::ThemePreference;

/// How often [`system_theme_cached`] starts a fresh reading of the OS
/// setting.
pub const SYSTEM_THEME_REFRESH: Duration = Duration::from_secs(2);

/// The theme the operating system (or, on wasm32, the browser) is set to:
/// always [`ThemePreference::Dark`] or [`ThemePreference::Light`], never
/// `System`. Asks the OS on the calling thread, which can block on Linux
/// (see the module docs); a UI thread polling it wants
/// [`system_theme_cached`].
#[cfg(feature = "system-theme")]
pub fn detect_system_theme() -> ThemePreference {
    theme_of(dark_light::detect())
}

/// The theme a reading of the OS stands for: Light unless the OS said Dark,
/// so no preference and a failed reading are both the OS default.
#[cfg(feature = "system-theme")]
fn theme_of(reading: Result<dark_light::Mode, dark_light::Error>) -> ThemePreference {
    match reading {
        Ok(dark_light::Mode::Dark) => ThemePreference::Dark,
        Ok(dark_light::Mode::Light | dark_light::Mode::Unspecified) | Err(_) => {
            ThemePreference::Light
        }
    }
}

/// The theme the operating system is set to. Built without the
/// `system-theme` feature, so the OS is not asked and the answer is always
/// [`ThemePreference::Dark`], the crate's default palette.
#[cfg(not(feature = "system-theme"))]
pub fn detect_system_theme() -> ThemePreference {
    ThemePreference::Dark
}

/// [`detect_system_theme`] for polling from a UI thread: never blocks on the
/// OS after the first call. It answers the last reading and starts a new one
/// on a background thread when [`SYSTEM_THEME_REFRESH`] has passed since the
/// last start, so a change shows up one call after its reading finishes. The
/// very first call reads synchronously, so an app starting up gets the right
/// theme for its first frame. On macOS and wasm32 it is
/// [`detect_system_theme`] itself (see the module docs).
#[cfg(all(not(target_arch = "wasm32"), not(target_os = "macos")))]
pub fn system_theme_cached() -> ThemePreference {
    use std::sync::OnceLock;
    static CACHE: OnceLock<background::CachedTheme> = OnceLock::new();
    CACHE
        .get_or_init(|| background::CachedTheme::new(detect_system_theme, SYSTEM_THEME_REFRESH))
        .read(std::time::Instant::now())
}

/// [`detect_system_theme`] for polling from a UI thread. On macOS and wasm32
/// the reading is cheap and belongs on the calling thread, so this is
/// [`detect_system_theme`] itself.
#[cfg(any(target_arch = "wasm32", target_os = "macos"))]
pub fn system_theme_cached() -> ThemePreference {
    detect_system_theme()
}

/// The cache behind [`system_theme_cached`]: the last reading, and at most
/// one background reading in flight. Built where [`system_theme_cached`]
/// uses it (not macOS, not wasm32).
#[cfg(all(not(target_arch = "wasm32"), not(target_os = "macos")))]
mod background {
    use std::sync::{Arc, Mutex, PoisonError};
    use std::time::{Duration, Instant};

    use crate::theme::ThemePreference;

    struct Shared {
        /// The last finished reading (`None` before the first).
        last: Option<ThemePreference>,
        /// A background reading is running.
        refreshing: bool,
        /// When the last reading started.
        started: Option<Instant>,
    }

    /// The last reading of `detect`, refreshed in the background.
    pub(super) struct CachedTheme {
        detect: fn() -> ThemePreference,
        interval: Duration,
        shared: Arc<Mutex<Shared>>,
    }

    impl CachedTheme {
        pub(super) fn new(detect: fn() -> ThemePreference, interval: Duration) -> CachedTheme {
            CachedTheme {
                detect,
                interval,
                shared: Arc::new(Mutex::new(Shared {
                    last: None,
                    refreshing: false,
                    started: None,
                })),
            }
        }

        /// The last reading as of `now`, starting a background reading when
        /// one is due (see [`super::system_theme_cached`]).
        pub(super) fn read(&self, now: Instant) -> ThemePreference {
            let mut shared = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(last) = shared.last else {
                // First call: read here, so the first frame is right.
                let theme = (self.detect)();
                shared.last = Some(theme);
                shared.started = Some(now);
                return theme;
            };
            let due = shared
                .started
                .is_none_or(|started| now.saturating_duration_since(started) >= self.interval);
            if due && !shared.refreshing {
                shared.refreshing = true;
                shared.started = Some(now);
                let (detect, cell) = (self.detect, Arc::clone(&self.shared));
                let spawned = std::thread::Builder::new()
                    .name("agg-gui system theme".to_owned())
                    .spawn(move || {
                        let theme = detect();
                        let mut shared = cell.lock().unwrap_or_else(PoisonError::into_inner);
                        shared.last = Some(theme);
                        shared.refreshing = false;
                    });
                if spawned.is_err() {
                    // No thread to be had: try again at the next refresh.
                    shared.refreshing = false;
                }
            }
            last
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

        // One fake OS per test function (they run in parallel), as statics
        // because the detector is a plain `fn`.
        static DARK: AtomicBool = AtomicBool::new(true);
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        static GATE: Mutex<()> = Mutex::new(());

        fn fake_os() -> ThemePreference {
            let _wait = GATE.lock().unwrap_or_else(PoisonError::into_inner);
            CALLS.fetch_add(1, Ordering::SeqCst);
            if DARK.load(Ordering::SeqCst) {
                ThemePreference::Dark
            } else {
                ThemePreference::Light
            }
        }

        #[test]
        fn readings_after_the_first_never_wait_for_the_os() {
            let interval = Duration::from_secs(2);
            let cache = CachedTheme::new(fake_os, interval);
            let t0 = Instant::now();
            assert_eq!(
                cache.read(t0),
                ThemePreference::Dark,
                "first read is direct"
            );
            assert_eq!(CALLS.load(Ordering::SeqCst), 1);

            // Within the interval: the cached answer, no new reading.
            assert_eq!(
                cache.read(t0 + Duration::from_secs(1)),
                ThemePreference::Dark
            );
            assert_eq!(CALLS.load(Ordering::SeqCst), 1);

            // The OS switches to Light and hangs: the read still answers at once.
            DARK.store(false, Ordering::SeqCst);
            let hang = GATE.lock().unwrap_or_else(PoisonError::into_inner);
            let later = t0 + interval;
            assert_eq!(
                cache.read(later),
                ThemePreference::Dark,
                "answers from the cache"
            );
            assert_eq!(
                cache.read(later),
                ThemePreference::Dark,
                "one reading in flight"
            );
            drop(hang);

            // The background reading lands.
            let deadline = Instant::now() + Duration::from_secs(10);
            while cache.read(later) != ThemePreference::Light {
                assert!(
                    Instant::now() < deadline,
                    "the background reading never landed"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(CALLS.load(Ordering::SeqCst), 2, "one reading per interval");
        }
    }
}

#[cfg(all(test, feature = "system-theme"))]
mod tests {
    use super::*;
    use dark_light::{Error, Mode};

    #[test]
    fn only_a_dark_reading_is_dark() {
        assert_eq!(theme_of(Ok(Mode::Dark)), ThemePreference::Dark);
        assert_eq!(theme_of(Ok(Mode::Light)), ThemePreference::Light);
        assert_eq!(theme_of(Ok(Mode::Unspecified)), ThemePreference::Light);
        assert_eq!(theme_of(Err(Error::Timeout)), ThemePreference::Light);
    }
}
