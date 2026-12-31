//! Event types for the widget system.
//!
//! All coordinates in events are **first-quadrant (Y-up)** by the time any
//! widget code sees them. The single Y-down → Y-up conversion happens at the
//! platform boundary inside [`crate::widget::App`].
//!
//! The click count of the button event being processed (C#'s
//! `MouseEventArgs.Clicks`, `IsDoubleClick`) lives in the `click_count`
//! submodule and is re-exported here; which buttons are held down
//! ([`mouse_button_held`]) lives in `button_held`.

use crate::geometry::Point;
use crate::touch_state::MultiTouchInfo;

mod button_held;
mod click_count;

pub use button_held::mouse_button_held;
pub(crate) use button_held::{any_mouse_button_held, held_mouse_buttons};
pub(crate) use button_held::{note_button_down, note_button_up, release_all_buttons};

pub(crate) use click_count::{begin_press, begin_release, end_release};
pub use click_count::{
    current_click_count, is_double_click, stated_click_count, DOUBLE_CLICK_WINDOW,
};

/// Which mouse button triggered a `MouseDown` or `MouseUp` event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    Other(u8),
}

/// Modifier keys held at the time of an event.
///
/// `meta` is the platform-specific "super" key: **Cmd** on macOS, **Super /
/// Windows key** on Linux, **Windows key** on Windows. Widgets that want
/// portable command shortcuts should use the runtime platform helpers rather
/// than treating `ctrl || meta` as universally equivalent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
}

/// A logical keyboard key.
#[derive(Clone, Debug, PartialEq)]
pub enum Key {
    /// A printable character, already translated through the keyboard layout.
    Char(char),
    Backspace,
    Delete,
    /// The `Insert` key.  Paired with `Shift`/`Ctrl` for classic Windows
    /// clipboard shortcuts (`Shift+Ins` paste, `Ctrl+Ins` copy).
    Insert,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    Home,
    End,
    /// Page-up / page-down — scroll the caret by one viewport height of lines
    /// in a multiline editor.
    PageUp,
    PageDown,
    Tab,
    Enter,
    Escape,
    /// A function key, `F(1)` ... `F(24)` (the number printed on the key).
    /// The shells map winit's `NamedKey::F1`.. and the browser's
    /// `KeyboardEvent.key == "F5"` here, so apps bind `Key::F(5)` rather than
    /// matching a `Key::Other` name string.
    F(u8),
    /// Any key not in the above set — not usually handled, included for
    /// completeness.
    Other(String),
}

impl Key {
    /// The function key a platform key name denotes: `"F1"` ... `"F24"` give
    /// `Key::F(1)` ... `Key::F(24)`; anything else (`"F0"`, `"F25"`, `"Fn"`,
    /// `"f5"`, `"F05"`) gives `None`. winit's `NamedKey` Debug names and the
    /// DOM's `KeyboardEvent.key` agree on this spelling.
    pub fn function_key_from_name(name: &str) -> Option<Key> {
        let digits = name.strip_prefix('F')?;
        if digits.is_empty()
            || digits.starts_with('0')
            || !digits.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        match digits.parse::<u8>() {
            Ok(n) if (1..=24).contains(&n) => Some(Key::F(n)),
            _ => None,
        }
    }
}

/// A GUI event delivered to a widget.
///
/// Coordinate positions are in the **local** coordinate space of the widget
/// receiving the event (bottom-left origin, Y-up). The framework translates
/// positions as it descends the widget tree.
#[derive(Clone, Debug)]
pub enum Event {
    /// The cursor moved to `pos` (may be outside widget bounds — used to
    /// clear hover state).
    MouseMove { pos: Point },
    /// A mouse button was pressed at `pos`.
    MouseDown {
        pos: Point,
        button: MouseButton,
        modifiers: Modifiers,
    },
    /// A mouse button was released at `pos`.
    MouseUp {
        pos: Point,
        button: MouseButton,
        modifiers: Modifiers,
    },
    /// A key was pressed while this widget (or a descendant) had focus.
    KeyDown { key: Key, modifiers: Modifiers },
    /// A key was released.
    KeyUp { key: Key, modifiers: Modifiers },
    /// Text the platform committed for the focused widget: an input method
    /// (IME) finished a composition (`"日本語"`), or the OS delivered text
    /// that has no key press behind it (dictation, an emoji picker, a
    /// browser soft keyboard). Insert it at the caret, replacing the
    /// selection and any [`Event::ImePreedit`] being shown.
    ///
    /// Plain typing keeps arriving as [`Event::KeyDown`] with
    /// [`Key::Char`]; the shells send `TextInput` only for text that did not
    /// come through a key event, so a widget never inserts a character
    /// twice. Delivered along the focus path like a key (modal first), and
    /// never offered to accelerators.
    TextInput { text: String },
    /// An input method's composition (preedit) text changed.
    ///
    /// `text` is the whole composition so far, to be shown inline at the
    /// caret and underlined; an empty `text` ends the composition (it was
    /// committed with [`Event::TextInput`] or cancelled) and clears what was
    /// shown. `cursor` is the caret inside `text` as a byte range
    /// `(start, end)` on char boundaries (winit's convention), or `None`
    /// when the input method wants no caret drawn. The composition is not
    /// part of the widget's text: it is not undoable and does not raise
    /// change callbacks until committed.
    ImePreedit {
        text: String,
        cursor: Option<(usize, usize)>,
    },
    /// Sent by the framework when this widget gains keyboard focus.
    FocusGained,
    /// Sent by the framework when this widget loses keyboard focus.
    FocusLost,
    /// Mouse wheel scrolled.  Convention matches `winit` /
    /// `WheelEvent` after the OS applies its natural-scroll
    /// preference: **positive `delta_y` means the user wants to see
    /// content ABOVE the current view** (wheel rotated forward on
    /// Windows / wheel forward + natural-scroll on macOS).  Scroll
    /// containers should DECREASE their scroll offset when `delta_y`
    /// is positive.  `delta_x` follows the same sign rule for
    /// horizontal scroll (positive = see content to the LEFT).
    /// Magnitude is in wheel **notches**, not pixels: one classic wheel
    /// click (one line) is 1.0, and a precision device's pixel delta
    /// arrives as a fraction of a notch
    /// ([`wheel::PIXELS_PER_NOTCH`](crate::wheel::PIXELS_PER_NOTCH) = 40
    /// px per notch). Shells convert their platform's deltas with
    /// [`wheel::to_notches`](crate::wheel::to_notches); each consumer
    /// scales the notches itself (a `ScrollView` moves
    /// `PIXELS_PER_NOTCH` px per notch, a zoom raises its per-notch
    /// factor to the power of the delta).
    MouseWheel {
        pos: Point,
        delta_y: f64,
        delta_x: f64,
        modifiers: Modifiers,
    },
    /// One or more files were dropped onto the window at `pos`.
    ///
    /// `paths` is non-empty. Native windowing layers (winit) typically
    /// emit one path per `WindowEvent::DroppedFile` — the framework
    /// either forwards each as its own `FileDropped` event, or batches
    /// drops within a single gesture into one event. Receivers should
    /// not rely on batching behaviour: handle each path in the vec.
    ///
    /// Coordinates follow the same convention as `MouseMove`/`MouseDown`:
    /// widget-local Y-up. The cursor lives at `pos` at the moment of
    /// drop, so widgets can spawn objects under the user's intent.
    FileDropped {
        pos: Point,
        paths: Vec<std::path::PathBuf>,
    },
    /// One or more files were dropped onto the window at `pos`, delivered
    /// as their contents rather than as paths.
    ///
    /// The browser counterpart of [`Event::FileDropped`]: a web page never
    /// sees a dropped file's path, only its name and bytes, so the web shell
    /// reads every dropped file and sends them together in one event once
    /// all have been read. Native shells keep sending `FileDropped` (paths).
    /// An app that runs in both places handles both variants. `files` is
    /// non-empty; routing and coordinates are exactly those of
    /// `FileDropped`.
    FileDataDropped {
        pos: Point,
        files: Vec<DroppedFileData>,
    },
    /// A file drag from outside the app is over the window at `pos` (it
    /// entered, or moved).
    ///
    /// Lets a widget show drop-target feedback or a live preview before the
    /// drop. Routed like a drop: to the widget under `pos`, bubbling, then
    /// offered to the rest of the tree if nothing on that path consumed it.
    /// The drag ends with [`Event::FileDragLeave`].
    ///
    /// `paths` lists the dragged files where the platform reveals them
    /// (native: winit reports each hovered path). It is **empty in the
    /// browser**, which hides file names and contents until the drop.
    ///
    /// How often it arrives depends on the platform: the browser sends one
    /// per `dragover` (continuously as the pointer moves); native shells
    /// send one per hovered file when the drag enters, then again on every
    /// cursor move the OS reports during the drag — on Windows and macOS
    /// winit reports none, so the position is the entry point.
    FileDragHover {
        pos: Point,
        paths: Vec<std::path::PathBuf>,
    },
    /// The file drag that sent [`Event::FileDragHover`] is over: it left the
    /// window, was cancelled, or ended in a drop. Delivered to **every**
    /// widget in the tree (it does not bubble and cannot be consumed), so
    /// any widget showing drag feedback can clear it. On a drop it arrives
    /// before the `FileDropped` / `FileDataDropped` event.
    FileDragLeave,
    /// A two-or-more-finger touch gesture is active this frame.
    ///
    /// Routed like a captured pointer: on the frame the gesture begins,
    /// the framework hit-tests [`MultiTouchInfo::center_pos`] down the
    /// tree and delivers to the deepest widget that consumes it; that
    /// widget then receives every subsequent frame's aggregate until the
    /// gesture ends, even if the centroid drifts outside its bounds
    /// (standard capture semantics). Widgets accumulate the per-frame
    /// `zoom_delta` / `rotation_delta` / `translation_delta` into their
    /// own transform state.
    ///
    /// `info.center_pos` is translated into the receiving widget's local
    /// Y-up space as the event descends, exactly like a mouse `pos`. The
    /// deltas are displacement vectors and are **not** translated — they
    /// are the same in every coordinate frame.
    MultiTouch { info: MultiTouchInfo },
    /// The set of held modifier keys changed with no other key involved
    /// (e.g. Shift pressed or released mid-drag).
    ///
    /// Sent by [`crate::widget::App::on_modifiers_changed`] to the widget
    /// holding mouse capture (an in-progress drag), and to the focused
    /// widget when that is a different widget. Widgets that don't care can
    /// ignore it. Pointer events that predate this variant
    /// (`MouseMove`) don't carry modifiers; read [`current_modifiers`]
    /// while handling them instead.
    ModifiersChanged { modifiers: Modifiers },
    /// The pointer entered this widget's bounds: it is now on the hovered
    /// chain (the widget under the pointer, or one of its ancestors).
    ///
    /// Sent by [`crate::widget::App`] to **every** widget that joins the
    /// chain, shallowest first, before the `MouseMove` that caused it is
    /// dispatched — whichever descendant then handles that move. This is
    /// agg-sharp's `MouseEnterBounds`: a composite (a field wrapper, a tab
    /// strip) learns the pointer arrived even though a child takes the
    /// moves. Delivered straight to the widget (it does not bubble); the
    /// result only decides whether a repaint is scheduled. While a widget
    /// holds pointer capture its ancestors stay on the chain and only the
    /// captured widget itself leaves and re-enters as the pointer crosses
    /// it; everything else is settled when capture ends.
    MouseEnter,
    /// The pointer left this widget's bounds (it is no longer on the
    /// hovered chain). agg-sharp's `MouseLeaveBounds`. Sent deepest first,
    /// before the `MouseMove` that caused it; see [`Event::MouseEnter`].
    MouseLeave,
    /// This widget became the *first* widget under the pointer: the deepest
    /// widget on the hovered chain, so the pointer is over its own surface
    /// and not over one of its children. agg-sharp's `MouseEnter` (as
    /// opposed to `MouseEnterBounds`, which is [`Event::MouseEnter`] here).
    ///
    /// Sent by [`crate::widget::App`] after the chain's `MouseEnter`s, before
    /// the move or press that caused it is dispatched; delivered straight to
    /// the widget (it does not bubble). While a widget holds pointer capture
    /// only the captured widget can be first, and only while the pointer is
    /// over it. [`crate::under_mouse_state_of`] already reports the new state
    /// while this is handled.
    MouseOver,
    /// This widget stopped being the first widget under the pointer — the
    /// pointer left it or moved onto one of its children. agg-sharp's
    /// `MouseLeave` (as opposed to `MouseLeaveBounds`, which is
    /// [`Event::MouseLeave`] here). Sent before the chain's `MouseLeave`s;
    /// see [`Event::MouseOver`].
    MouseOut,
    /// The window became the active (key / focused) window again: the user
    /// switched back to the app, or clicked its window.
    ///
    /// Sent by [`crate::widget::App::on_window_activated`] to **every**
    /// widget in the tree (it does not bubble and cannot be consumed), once
    /// per change. agg-sharp's `SystemWindow` raises no activation event of
    /// its own; this is the counterpart of [`Event::WindowDeactivated`] so a
    /// widget that dims or pauses while inactive can undo it.
    WindowActivated,
    /// The window lost activation: the user switched to another application
    /// (Cmd/Alt+Tab, a click on another window), or the browser tab or page
    /// lost focus. agg-sharp's `SystemWindow.Deactivated`.
    ///
    /// Sent by [`crate::widget::App::on_window_deactivated`] to **every**
    /// widget in the tree (it does not bubble and cannot be consumed), once
    /// per change. It is not a focus change: keyboard focus stays where it
    /// was (as on agg-sharp, where a text field stays focused across an app
    /// switch) and no [`Event::FocusLost`] is sent. A pointer capture does
    /// end — see [`Event::MouseCaptureLost`], which reaches the capture
    /// holder before this event. Open popups (menus, combo lists, the
    /// colour picker's panel) close on it, as agg-sharp's do.
    WindowDeactivated,
    /// The widget holding pointer capture (the one that consumed the
    /// `MouseDown` of an in-progress press or drag) lost it **without** a
    /// `MouseUp`: the press is over and no release will follow.
    ///
    /// Sent by [`crate::widget::App`] when the window deactivates mid-press
    /// — the OS hands the release to whichever app or window the user
    /// switched to, so it never arrives here — and when the holder, or a
    /// widget around it, is hidden: the release then goes to nobody.
    /// Dispatched along the capture
    /// path like a release (leaf first, bubbling until consumed). A widget
    /// with drag state ends the drag here; whether that commits or abandons
    /// it is the widget's call (agg-gui's `Slider` fires its `on_release`,
    /// as it does when focus loss ends a drag; agg-sharp's MatterCAD
    /// abandons its property-slider drag on `Deactivated`). A button must
    /// not click: the press was never released over it. After this the App
    /// holds no capture, so later moves go to whatever is under the pointer.
    MouseCaptureLost,
}

/// One file of an [`Event::FileDataDropped`]: its name (no directory — the
/// browser never reveals one) and its contents.
///
/// The bytes are reference-counted so the event can be cloned as it descends
/// the widget tree without copying file contents.
#[derive(Clone, PartialEq, Eq)]
pub struct DroppedFileData {
    /// The file name as the platform reports it, e.g. `"part.stl"`.
    pub name: String,
    /// The whole file.
    pub bytes: std::sync::Arc<[u8]>,
}

impl DroppedFileData {
    pub fn new(name: impl Into<String>, bytes: impl Into<std::sync::Arc<[u8]>>) -> Self {
        Self {
            name: name.into(),
            bytes: bytes.into(),
        }
    }
}

impl std::fmt::Debug for DroppedFileData {
    // The contents can be megabytes; the length is what a log needs.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DroppedFileData")
            .field("name", &self.name)
            .field("len", &self.bytes.len())
            .finish()
    }
}

thread_local! {
    static CURRENT_MODIFIERS: std::cell::Cell<Modifiers> =
        std::cell::Cell::new(Modifiers::default());
}

/// The keyboard modifiers held as of the most recent input event the
/// [`crate::widget::App`] processed.
///
/// `Event::MouseMove` has no `modifiers` field (adding one would break every
/// `MouseMove { pos }` pattern in downstream apps), so a widget that needs
/// Shift/Ctrl during hover or a drag reads this while handling the move.
/// The App updates it on every modifier-carrying input (mouse down/up, key
/// down/up, wheel) and on [`crate::widget::App::on_modifiers_changed`],
/// which platform shells call whenever the OS reports a modifier change.
pub fn current_modifiers() -> Modifiers {
    CURRENT_MODIFIERS.with(|m| m.get())
}

/// Record the current modifier state. Returns `true` when it changed.
/// Called by the App's input entry points; widgets should not need it.
pub(crate) fn set_current_modifiers(mods: Modifiers) -> bool {
    CURRENT_MODIFIERS.with(|m| m.replace(mods) != mods)
}

thread_local! {
    static PHYSICAL_KEY: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

/// The physical key behind the [`Event::KeyDown`] or [`Event::KeyUp`] being
/// delivered, by its W3C `KeyboardEvent.code` name (`"KeyZ"`, `"Slash"`,
/// `"ShiftLeft"`), or `None` when the shell does not know it.
///
/// An event's `key` is what the key types, which Shift and Option change
/// while it is down: a key pressed as `/` can repeat and be released as `?`.
/// A game that tracks which keys are held tells them apart by this instead.
/// It is no event field because one would break every `KeyDown { key,
/// modifiers }` pattern in downstream apps.
pub fn physical_key() -> Option<String> {
    PHYSICAL_KEY.with(|k| k.borrow().clone())
}

/// Run `deliver`, which delivers a key event, with `code` as its
/// [`physical_key`]. For platform shells, and for tests of what reads it.
pub fn with_physical_key<R>(code: Option<String>, deliver: impl FnOnce() -> R) -> R {
    /// Puts the outer key back, also when `deliver` panics.
    struct Restore(Option<String>);
    impl Drop for Restore {
        fn drop(&mut self) {
            PHYSICAL_KEY.with(|k| *k.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(PHYSICAL_KEY.with(|k| k.replace(code)));
    deliver()
}

thread_local! {
    static WINDOW_ACTIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Whether the window is active (the key / focused window), as last reported
/// to [`crate::widget::App::on_window_activated`] /
/// [`crate::widget::App::on_window_deactivated`]. `true` until a shell
/// reports otherwise. Per UI thread, like [`current_modifiers`], so a widget
/// can read it while painting or handling any event.
pub fn window_is_active() -> bool {
    WINDOW_ACTIVE.with(|a| a.get())
}

/// Record the window's activation. Returns `true` when it changed. Called
/// by the App's activation entry points; widgets should not need it.
pub(crate) fn set_window_active(active: bool) -> bool {
    WINDOW_ACTIVE.with(|a| a.replace(active) != active)
}

/// What a widget returns from [`crate::widget::Widget::on_event`].
///
/// # Automatic invalidation
///
/// The framework's event dispatcher (see [`crate::widget::tree`]) treats a
/// [`Consumed`](EventResult::Consumed) result as "this widget changed
/// something visible" and schedules a repaint via
/// [`crate::animation::request_draw`] on the widget's behalf.  This makes the
/// correct default automatic: the most common framework bug is a new widget
/// that mutates paint-affecting state on an event but forgets to request a
/// draw, so parts of it don't repaint.  With auto-invalidation a plain
/// `Consumed` is always safe.
///
/// A widget that consumes a *high-frequency* event (typically `MouseMove`)
/// **without** any visual change — for example, a hover affordance that only
/// updates the OS cursor — should return
/// [`ConsumedQuiet`](EventResult::ConsumedQuiet) so it doesn't schedule a
/// wasteful repaint on every event.  `ConsumedQuiet` still stops propagation
/// exactly like `Consumed`; it only suppresses the automatic draw request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventResult {
    /// The widget handled the event and may have changed its appearance;
    /// stop propagation and schedule a repaint automatically.
    Consumed,
    /// The widget handled the event (stop propagation) but produced **no**
    /// visual change, so the dispatcher must NOT schedule a repaint.  Use
    /// this only for genuinely quiet consumption of high-frequency events.
    ConsumedQuiet,
    /// The widget did not handle the event; continue bubbling up.
    Ignored,
}

impl EventResult {
    /// `true` for both [`Consumed`](EventResult::Consumed) and
    /// [`ConsumedQuiet`](EventResult::ConsumedQuiet).
    ///
    /// Propagation, capture, and focus logic should branch on this rather
    /// than comparing against `Consumed` directly, so a quietly-consuming
    /// widget still stops the event exactly like a loud one.
    pub const fn is_consumed(self) -> bool {
        matches!(self, EventResult::Consumed | EventResult::ConsumedQuiet)
    }

    /// `true` only for [`Consumed`](EventResult::Consumed) — i.e. the
    /// dispatcher should call [`crate::animation::request_draw`] for this
    /// result.  `ConsumedQuiet` and `Ignored` return `false`.
    pub const fn requests_redraw(self) -> bool {
        matches!(self, EventResult::Consumed)
    }
}

#[cfg(test)]
mod physical_key_tests {
    use super::*;

    #[test]
    fn a_physical_key_is_known_only_while_its_event_is_delivered() {
        assert_eq!(physical_key(), None);
        with_physical_key(Some("KeyZ".into()), || {
            assert_eq!(physical_key().as_deref(), Some("KeyZ"));
            with_physical_key(None, || assert_eq!(physical_key(), None));
            assert_eq!(physical_key().as_deref(), Some("KeyZ"));
        });
        assert_eq!(physical_key(), None);
    }
}
