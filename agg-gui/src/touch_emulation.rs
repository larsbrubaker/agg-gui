//! Touch → mouse emulation for the primary finger.
//!
//! Companion to [`crate::touch_state`]: while `TouchState` aggregates
//! two-plus-finger gestures into a per-frame [`crate::MultiTouchInfo`],
//! this module makes SINGLE-finger touches drive the existing mouse
//! event pipeline so every widget keeps working without touch-specific
//! code.  [`crate::widget::App`] owns a [`TouchMouseEmu`] and feeds it
//! from `App::on_touch_start/move/end/cancel`; the returned [`EmuCmd`]s
//! are replayed through `App::on_mouse_*`.  Platform shells (web JS,
//! native winit) therefore forward RAW touches only — they must not
//! synthesize mouse events themselves, or every event would fire twice.
//!
//! The gesture contract (ported from the original JS shell in
//! `demo/src/app.ts`):
//!
//!   - A tap (release before moving [`TOUCH_SCROLL_THRESHOLD`] points,
//!     that many logical units times [`crate::device_scale`] in the
//!     physical pixels touches arrive in) is a left click at the point
//!     where the finger went DOWN. A fingertip rolls a few pixels between
//!     landing and lifting; the user aimed with the landing, so a tap that
//!     lands just inside a small target and lifts just outside it still
//!     clicks the target, never its neighbour. The landing moves the
//!     pointer there, and the finger's moves within the tolerance leave it
//!     there: hover, the press and the release all agree on one target.
//!   - A drag past the threshold becomes a MIDDLE-button drag starting
//!     at the touch-down point — `ScrollView` pans on middle-drag, so a
//!     finger drag scrolls by the exact finger delta.  Canvas-style
//!     widgets that want to own finger drags (e.g. the lion demo)
//!     consume middle-drag instead of left-drag.  While that press is
//!     dispatched, [`touch_pan_travel`] reports the finger's travel so a
//!     `ScrollView` takes it only when it can scroll along the drag.
//!   - A drag nothing takes as a middle-drag is the widget's own drag (a
//!     slider, a 3D view): `App` calls [`TouchMouseEmu::press_instead`]
//!     and presses the LEFT button where the finger went down.  Such a
//!     press ends in [`EmuCmd::CancelPress`] (the capture is cancelled,
//!     not released), so a gesture past the tap tolerance never clicks.
//!   - The moment a second finger lands, single-finger emulation is
//!     suppressed until every finger lifts: an in-flight middle drag is
//!     released immediately (a widget's own left drag is cancelled), and
//!     the eventual release emits no click.  (The multi-finger gesture is
//!     reported via `MultiTouchInfo` instead.)  This also kills the
//!     phantom click a pinch used to fire when the first finger barely
//!     moved, and lets go of a press whose release a host dropped.
//!   - A finger held within [`LONG_PRESS_SLOP`] of where it went down for
//!     [`LONG_PRESS_DELAY`] (no drag, no second finger) is a long press: a
//!     RIGHT press and release at the touch-down point, so it opens the
//!     context menu wherever a right click does. The finger is then spent:
//!     its moves and its lift emit nothing. The emulator reads the UI clock
//!     ([`crate::clock`]); `App` polls it as each frame lays out
//!     ([`TouchMouseEmu::poll`]), and once a held finger is past its deadline
//!     `App`'s paint asks for the layout that polls it, because the shells
//!     lay out only when something asks. Every touch event checks the
//!     deadline first, so a late frame never turns a hold into a tap or a
//!     drag. The cue, the touch-origin
//!     flag and the listeners are in [`long_press`].
//!   - The hold is judged by when the finger's events happened, not when
//!     they were handled. A shell that knows an event's own time (a browser's
//!     `timeStamp`) passes it (`on_*_at`, from `App::on_touch_*_at`); without
//!     one the handling time stands in. When frames are slow a browser
//!     delivers the finger's moves late, so a drag that began well inside
//!     [`LONG_PRESS_DELAY`] is still a drag when its move is handled after
//!     the deadline, and a lift inside it still a tap. A frame poll fires a
//!     hold whose landing carried a time only once a whole frame has begun
//!     after the deadline: the shell delivers the input that arrived during
//!     that frame before the next one starts, so a move the finger made
//!     before the deadline has been counted by then. That frame must also have
//!     begun after the landing was handled: a slow frame can hold the landing
//!     back too, a frame can begin before the page takes it, and the browser
//!     hands over the finger's next move or its lift only once the page has
//!     taken the landing. Without event times a poll fires as soon as the
//!     clock passes the deadline.
//!   - A widget that wants the finger after its long press (a text field
//!     selecting words as the finger slides) claims it while handling the
//!     right press ([`long_press::claim_long_press_drag`]). `App` then holds
//!     the right button down instead of releasing it at once
//!     ([`TouchMouseEmu::hold_long_press`]): the finger's moves are mouse
//!     moves to the widget that took the press, its lift releases the right
//!     button there, and a second finger or a cancel cancels the press.
//!   - A finger that lands on a `ScrollView` while it flings catches it
//!     ([`fling`]): the content stops, and the touch is neither a tap nor a
//!     long press, though it can still drag.
//!
//! All coordinates are the same screen-space (Y-down, physical-pixel)
//! units the `App::on_mouse_*` entry points accept.

use std::cell::Cell;
use std::collections::BTreeSet;

use web_time::Instant;

use crate::event::MouseButton;
use crate::touch_state::{TouchDeviceId, TouchId};

pub mod fling;
pub mod long_press;
pub use long_press::{
    claim_long_press_drag, last_press_raises_on_screen_keyboard, last_press_was_pen,
    last_press_was_touch, long_press_cue, long_press_ring_drawn, on_long_press,
    set_long_press_ring_drawn, LongPressCue, LONG_PRESS_CUE_DELAY, LONG_PRESS_DELAY,
    LONG_PRESS_RING_RADIUS, LONG_PRESS_SLOP,
};

/// Distance (logical points) the primary finger must travel before the
/// gesture stops being a potential tap and becomes a drag. Touches arrive
/// in physical pixels, so the emulator compares against this times
/// [`crate::device_scale`] (the monitor's pixels per point, not the UX
/// zoom): on a devicePixelRatio 3.5 phone a fixed 8 physical pixels is
/// about 2 CSS pixels, and ordinary finger jitter turned every tap into a
/// drag (agg-sharp `TouchTapToleranceTests`). It is also the long press's
/// slop ([`LONG_PRESS_SLOP`]): a finger held for a context menu drifts
/// more than a tapping one, and a hold that drifts must not start a scroll.
pub const TOUCH_SCROLL_THRESHOLD: f64 = 10.0;

thread_local! {
    static TOUCH_PAN_TRAVEL: Cell<Option<(f64, f64)>> = const { Cell::new(None) };
}

/// The finger's travel (logical units, Y-up: `x` right, `y` up) while
/// `App` dispatches the middle press of a touch drag, else `None`. A
/// `ScrollView` takes that press only when it can scroll along the
/// drag's main axis, leaving a drag it cannot scroll to its ancestors
/// and, when none can, to the widget under the finger as a left drag.
pub fn touch_pan_travel() -> Option<(f64, f64)> {
    TOUCH_PAN_TRAVEL.with(|t| t.get())
}

/// Set (or clear) [`touch_pan_travel`] around a dispatch.
pub(crate) fn set_touch_pan_travel(travel: Option<(f64, f64)>) {
    TOUCH_PAN_TRAVEL.with(|t| t.set(travel));
}

/// A mouse event the emulator wants replayed through `App::on_mouse_*`.
/// Coordinates are screen-space, matching those entry points.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum EmuCmd {
    MouseMove(f64, f64),
    MouseDown(f64, f64, MouseButton),
    MouseUp(f64, f64, MouseButton),
    MouseLeave,
    /// End a widget's own left drag without a release: the capture holder
    /// gets `Event::MouseCaptureLost`, so a drag never clicks.
    CancelPress,
}

/// State machine tracking the primary finger.  Self-contained (keeps
/// its own active-finger set) so it can be unit-tested without an
/// `App`.
#[derive(Default)]
pub struct TouchMouseEmu {
    /// Every finger currently down, as reported through on_start/on_end.
    active: BTreeSet<(TouchDeviceId, TouchId)>,
    /// The finger driving mouse emulation, if any.
    primary: Option<(TouchDeviceId, TouchId)>,
    /// Primary's touch-down position — anchor for the tap-vs-drag
    /// threshold and the position of the tap's click, the synthetic middle
    /// MouseDown and the long press.
    start_pos: (f64, f64),
    /// Primary's most recent position — the finger's travel and the
    /// releases that end a drag or a held long press (touch-end events
    /// carry no coordinates).
    last_pos: (f64, f64),
    /// True once the threshold was crossed and a middle-drag is in
    /// flight.
    scrolling: bool,
    /// True once the drag fell to the widget under the finger as a left
    /// press ([`Self::press_instead`]).
    pressed: bool,
    /// True once a second finger landed while this primary was active;
    /// no further mouse events are emitted until all fingers lift.
    suppressed: bool,
    /// When the primary finger went down, while it may still long press
    /// (no drag, no second finger, not fired yet): the landing's own event
    /// time when the shell gave one, else when it was handled.
    held_since: Option<Instant>,
    /// The landing carried its own event time, so the frame poll waits for a
    /// whole frame after the deadline before firing (see the module docs).
    timed: bool,
    /// When [`Self::poll`] last ran (the start of the last frame) since the
    /// primary finger's landing was handled; `None` until a frame begins
    /// after it.
    last_frame_poll: Option<Instant>,
    /// True once the long press fired: the finger's later moves and its
    /// lift emit nothing, unless the press is [`Self::held`].
    spent: bool,
    /// True while a fired long press keeps its right button down
    /// ([`Self::hold_long_press`]): moves are mouse moves and the lift
    /// releases the right button.
    held: bool,
    /// True from the lift that released a held long press until `App` asks
    /// ([`Self::take_held_lift`]): that release goes nowhere when the press
    /// lost its capture meanwhile.
    held_lift: bool,
    /// The touch-down point of a long press that fired since the last
    /// [`Self::take_long_press`].
    fired: Option<(f64, f64)>,
    /// True once the primary finger caught a fling ([`Self::catch_fling`]):
    /// its lift taps nothing.
    caught: bool,
}

impl TouchMouseEmu {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on_start(&mut self, device: TouchDeviceId, id: TouchId, x: f64, y: f64) -> Vec<EmuCmd> {
        self.on_start_at(device, id, x, y, None)
    }

    /// [`Self::on_start`] for a landing that happened at `event_time` on the
    /// UI clock (`None`: when it is handled).
    pub fn on_start_at(
        &mut self,
        device: TouchDeviceId,
        id: TouchId,
        x: f64,
        y: f64,
        event_time: Option<Instant>,
    ) -> Vec<EmuCmd> {
        let at = event_at(event_time);
        self.active.insert((device, id));
        if self.primary.is_none() && self.active.len() == 1 {
            // First finger of a fresh gesture: becomes primary and moves
            // the hover position so the eventual tap hits the right
            // widget (matches the old JS shell's touchstart mouse-move).
            self.primary = Some((device, id));
            self.start_pos = (x, y);
            self.last_pos = (x, y);
            self.scrolling = false;
            self.pressed = false;
            self.suppressed = false;
            self.held_since = Some(at);
            self.timed = event_time.is_some();
            // A frame that began before this landing was handled is not one
            // the finger's later events could have reached (module docs).
            self.last_frame_poll = None;
            self.spent = false;
            self.held = false;
            self.caught = false;
            return vec![EmuCmd::MouseMove(x, y)];
        }
        // A hold that came due before this finger landed fires first.
        let mut cmds = self.fire_if_due_at(at);
        // Two fingers are a pinch or a pan, never a long press.
        self.held_since = None;
        // A second (or later) finger: hand the gesture over to the
        // multi-touch aggregate.  Release any in-flight middle drag so
        // ScrollView doesn't keep panning while the user pinches.
        if self.primary.is_some() && !self.suppressed {
            self.suppressed = true;
            if self.pressed || self.held {
                // A widget's own drag (or a press whose release a host
                // dropped, or a held long press) lets go without clicking.
                self.pressed = false;
                self.held = false;
                cmds.push(EmuCmd::CancelPress);
            } else if self.scrolling {
                self.scrolling = false;
                cmds.push(EmuCmd::MouseUp(
                    self.last_pos.0,
                    self.last_pos.1,
                    MouseButton::Middle,
                ));
            }
        }
        cmds
    }

    pub fn on_move(&mut self, device: TouchDeviceId, id: TouchId, x: f64, y: f64) -> Vec<EmuCmd> {
        self.on_move_at(device, id, x, y, None)
    }

    /// [`Self::on_move`] for a move that happened at `event_time` on the UI
    /// clock (`None`: when it is handled).
    pub fn on_move_at(
        &mut self,
        device: TouchDeviceId,
        id: TouchId,
        x: f64,
        y: f64,
        event_time: Option<Instant>,
    ) -> Vec<EmuCmd> {
        if self.primary != Some((device, id)) || self.suppressed {
            return Vec::new();
        }
        // The deadline is checked against where the finger was until this
        // move happened, before the move counts.
        let mut cmds = self.fire_if_due_at(event_at(event_time));
        if self.spent {
            if self.held {
                self.last_pos = (x, y);
                cmds.push(EmuCmd::MouseMove(x, y));
            }
            return cmds;
        }
        self.last_pos = (x, y);
        if !self.scrolling && !self.pressed {
            let dx = x - self.start_pos.0;
            let dy = y - self.start_pos.1;
            let threshold = TOUCH_SCROLL_THRESHOLD * crate::device_scale();
            if (dx * dx + dy * dy).sqrt() < threshold {
                // Still a potential tap, whose target is where the finger
                // landed: the roll of the fingertip must not move the
                // pointer onto a neighbour.
                return cmds;
            }
            // Threshold crossed: this is a drag, not a tap.  The middle
            // button goes down at the START point so the scroll pan covers
            // the full finger travel.
            self.scrolling = true;
            self.held_since = None;
            cmds.push(EmuCmd::MouseDown(
                self.start_pos.0,
                self.start_pos.1,
                MouseButton::Middle,
            ));
        }
        // Once the touch is a drag the finger drives the pointer.
        cmds.push(EmuCmd::MouseMove(x, y));
        cmds
    }

    /// The primary finger's travel from where it went down, in the
    /// screen-space (Y-down, physical-pixel) units of the commands.
    pub fn travel(&self) -> (f64, f64) {
        (
            self.last_pos.0 - self.start_pos.0,
            self.last_pos.1 - self.start_pos.1,
        )
    }

    /// Nothing took the drag's middle press: the gesture becomes the
    /// widget's own left drag, which `App` presses at the touch-down point.
    /// Later moves stay plain moves and the lift cancels the press
    /// ([`EmuCmd::CancelPress`]) instead of releasing it.
    pub fn press_instead(&mut self) {
        if self.scrolling {
            self.scrolling = false;
            self.pressed = true;
        }
    }

    /// The primary finger landed on content that was still flinging and
    /// stopped it ([`fling`]). The user aimed at moving content, not at the
    /// row that happened to be under the finger: the touch's lift is no tap
    /// and holding it is no long press. It can still become a drag (a pan
    /// that takes over from the fling). Does nothing once the finger has
    /// dragged or the gesture went multi-touch.
    pub fn catch_fling(&mut self) {
        if self.primary.is_some() && !self.suppressed && !self.scrolling && !self.pressed {
            self.caught = true;
            self.held_since = None;
        }
    }

    /// The touch-down point of the primary finger (screen space).
    pub fn start_pos(&self) -> (f64, f64) {
        self.start_pos
    }

    pub fn on_end(&mut self, device: TouchDeviceId, id: TouchId) -> Vec<EmuCmd> {
        self.on_end_at(device, id, None)
    }

    /// [`Self::on_end`] for a lift that happened at `event_time` on the UI
    /// clock (`None`: when it is handled).
    pub fn on_end_at(
        &mut self,
        device: TouchDeviceId,
        id: TouchId,
        event_time: Option<Instant>,
    ) -> Vec<EmuCmd> {
        self.finish(device, id, /*allow_tap=*/ true, event_at(event_time))
    }

    /// Platform cancelled the touch (browser gesture hand-off, palm
    /// rejection, …).  Like `on_end` but a cancelled tap must NOT click.
    pub fn on_cancel(&mut self, device: TouchDeviceId, id: TouchId) -> Vec<EmuCmd> {
        self.finish(device, id, /*allow_tap=*/ false, crate::clock::now())
    }

    fn finish(
        &mut self,
        device: TouchDeviceId,
        id: TouchId,
        allow_tap: bool,
        at: Instant,
    ) -> Vec<EmuCmd> {
        let mut cmds = Vec::new();
        if self.primary == Some((device, id)) && allow_tap {
            // A hold that came due before the lift fires, not a tap.
            cmds = self.fire_if_due_at(at);
        }
        self.active.remove(&(device, id));
        if self.primary == Some((device, id)) {
            self.primary = None;
            self.held_since = None;
            let (x, y) = self.last_pos;
            if self.held {
                // A held long press: the lift releases its right button where
                // the finger is; a cancel lets go without a release.
                self.held = false;
                self.held_lift = allow_tap;
                cmds.push(if allow_tap {
                    EmuCmd::MouseUp(x, y, MouseButton::Right)
                } else {
                    EmuCmd::CancelPress
                });
                cmds.push(EmuCmd::MouseLeave);
            } else if self.suppressed || self.spent {
                // Also the lift after a long press: its right click
                // already happened, so the lift only clears hover.
                // The gesture went multi-touch: the middle button was
                // already released when the second finger landed, so
                // only the hover state needs clearing — and crucially,
                // NO click fires.
                cmds.push(EmuCmd::MouseLeave);
            } else if self.pressed {
                self.pressed = false;
                cmds.push(EmuCmd::CancelPress);
                cmds.push(EmuCmd::MouseLeave);
            } else if self.scrolling {
                self.scrolling = false;
                cmds.push(EmuCmd::MouseUp(x, y, MouseButton::Middle));
                cmds.push(EmuCmd::MouseLeave);
            } else if allow_tap && !self.caught {
                // A tap clicks where the finger went down, where the pointer
                // has stayed (see the module docs).
                let (x, y) = self.start_pos;
                cmds.push(EmuCmd::MouseDown(x, y, MouseButton::Left));
                cmds.push(EmuCmd::MouseUp(x, y, MouseButton::Left));
                cmds.push(EmuCmd::MouseLeave);
            } else {
                cmds.push(EmuCmd::MouseLeave);
            }
        }
        if self.active.is_empty() {
            // All fingers lifted: fully reset so the next touch can
            // become primary even after a suppressed gesture.
            self.primary = None;
            self.scrolling = false;
            self.pressed = false;
            self.suppressed = false;
            self.spent = false;
            self.held = false;
            self.caught = false;
            self.held_since = None;
        }
        cmds
    }

    /// The frame poll: fire the long press if it has come due on the UI
    /// clock, a right press and release at the touch-down point; empty
    /// otherwise. `App::layout` calls it as it starts; a hold past its
    /// deadline makes `App`'s paint request that layout. A hold whose
    /// landing carried its own event time also waits until a whole frame has
    /// begun since the deadline, so moves the finger made before the deadline
    /// have been delivered (see the module docs).
    pub fn poll(&mut self) -> Vec<EmuCmd> {
        let now = crate::clock::now();
        let previous_frame = self.last_frame_poll.replace(now);
        let due = self.long_press_deadline().is_some_and(|deadline| {
            now >= deadline && (!self.timed || previous_frame.is_some_and(|p| p >= deadline))
        });
        if !due {
            return Vec::new();
        }
        self.fire()
    }

    /// Fire the long press if it was due by `at`, the time the touch event
    /// being handled happened.
    fn fire_if_due_at(&mut self, at: Instant) -> Vec<EmuCmd> {
        if !self
            .long_press_deadline()
            .is_some_and(|deadline| at >= deadline)
        {
            return Vec::new();
        }
        self.fire()
    }

    /// The long press fires: a right press and release at the touch-down
    /// point, and the finger is spent.
    fn fire(&mut self) -> Vec<EmuCmd> {
        self.held_since = None;
        self.spent = true;
        self.fired = Some(self.start_pos);
        let (x, y) = self.start_pos;
        vec![
            EmuCmd::MouseDown(x, y, MouseButton::Right),
            EmuCmd::MouseUp(x, y, MouseButton::Right),
        ]
    }

    /// Keep the right button of the long press that just fired held down,
    /// because the widget that took its press claimed the finger
    /// ([`long_press::claim_long_press_drag`]): the finger's moves become
    /// mouse moves and its lift releases the right button. `App` calls it
    /// right after dispatching the press and then skips the release that
    /// came with it. `false` (and nothing changes) when no fired long press
    /// has a finger still down.
    pub fn hold_long_press(&mut self) -> bool {
        if self.primary.is_none() || !self.spent || self.suppressed {
            return false;
        }
        self.held = true;
        true
    }

    /// Whether the right release being replayed ends a held long press
    /// (rather than coming with its press); clears the mark.
    pub(crate) fn take_held_lift(&mut self) -> bool {
        std::mem::take(&mut self.held_lift)
    }

    /// This hold will not long press (the finger is on a surface where a
    /// right click means nothing, such as the on-screen keyboard): it stays
    /// a tap or a drag, whatever its length.
    pub fn cancel_long_press(&mut self) {
        self.held_since = None;
    }

    /// When the pending long press fires, if a finger is being held.
    pub fn long_press_deadline(&self) -> Option<Instant> {
        if self.primary.is_none() || self.suppressed || self.scrolling || self.pressed {
            return None;
        }
        self.held_since.map(|t| t + LONG_PRESS_DELAY)
    }

    /// The pending long press's touch-down point (screen space) and progress
    /// (0 at [`LONG_PRESS_CUE_DELAY`], 1 at the deadline), once the cue is
    /// due; `None` before that and when nothing is held.
    pub fn long_press_progress(&self) -> Option<((f64, f64), f64)> {
        let deadline = self.long_press_deadline()?;
        let held = crate::clock::since(deadline - LONG_PRESS_DELAY);
        if held < LONG_PRESS_CUE_DELAY {
            return None;
        }
        let span = (LONG_PRESS_DELAY - LONG_PRESS_CUE_DELAY).as_secs_f64();
        let progress = ((held - LONG_PRESS_CUE_DELAY).as_secs_f64() / span).min(1.0);
        Some((self.start_pos, progress))
    }

    /// The touch-down point of a long press that fired since the last call.
    pub fn take_long_press(&mut self) -> Option<(f64, f64)> {
        self.fired.take()
    }
}

/// When a touch event happened: its own time on the UI clock, never later
/// than now, or now when the shell gave none.
fn event_at(event_time: Option<Instant>) -> Instant {
    let now = crate::clock::now();
    event_time.map_or(now, |t| t.min(now))
}

#[cfg(test)]
mod long_press_tests;

#[cfg(test)]
mod tests {
    use super::*;

    const DEV: TouchDeviceId = TouchDeviceId(0);
    const F1: TouchId = TouchId(1);
    const F2: TouchId = TouchId(2);
    const F3: TouchId = TouchId(3);

    #[test]
    fn tap_is_left_click_at_landing_point() {
        let mut emu = TouchMouseEmu::new();
        assert_eq!(
            emu.on_start(DEV, F1, 100.0, 100.0),
            vec![EmuCmd::MouseMove(100.0, 100.0)]
        );
        // Sub-threshold roll keeps it a tap and leaves the pointer on the
        // target the finger landed on.
        assert_eq!(emu.on_move(DEV, F1, 103.0, 102.0), Vec::<EmuCmd>::new());
        assert_eq!(emu.travel(), (3.0, 2.0));
        assert_eq!(
            emu.on_end(DEV, F1),
            vec![
                EmuCmd::MouseDown(100.0, 100.0, MouseButton::Left),
                EmuCmd::MouseUp(100.0, 100.0, MouseButton::Left),
                EmuCmd::MouseLeave,
            ]
        );
    }

    #[test]
    fn still_tap_clicks_where_it_landed() {
        let mut emu = TouchMouseEmu::new();
        assert_eq!(
            emu.on_start(DEV, F1, 40.0, 60.0),
            vec![EmuCmd::MouseMove(40.0, 60.0)]
        );
        assert_eq!(
            emu.on_end(DEV, F1),
            vec![
                EmuCmd::MouseDown(40.0, 60.0, MouseButton::Left),
                EmuCmd::MouseUp(40.0, 60.0, MouseButton::Left),
                EmuCmd::MouseLeave,
            ]
        );
    }

    #[test]
    fn drag_that_rolled_first_still_presses_at_start_and_releases_at_lift() {
        let mut emu = TouchMouseEmu::new();
        emu.on_start(DEV, F1, 50.0, 50.0);
        assert_eq!(emu.on_move(DEV, F1, 53.0, 50.0), Vec::<EmuCmd>::new());
        assert_eq!(
            emu.on_move(DEV, F1, 62.0, 50.0),
            vec![
                EmuCmd::MouseDown(50.0, 50.0, MouseButton::Middle),
                EmuCmd::MouseMove(62.0, 50.0),
            ]
        );
        assert_eq!(
            emu.on_end(DEV, F1),
            vec![
                EmuCmd::MouseUp(62.0, 50.0, MouseButton::Middle),
                EmuCmd::MouseLeave
            ]
        );
    }

    #[test]
    fn drag_past_threshold_becomes_middle_drag_from_start_point() {
        let mut emu = TouchMouseEmu::new();
        emu.on_start(DEV, F1, 50.0, 50.0);
        // Crossing the threshold: middle-down at the START pos, then move.
        assert_eq!(
            emu.on_move(DEV, F1, 62.0, 50.0),
            vec![
                EmuCmd::MouseDown(50.0, 50.0, MouseButton::Middle),
                EmuCmd::MouseMove(62.0, 50.0),
            ]
        );
        // Further moves are plain moves.
        assert_eq!(
            emu.on_move(DEV, F1, 70.0, 55.0),
            vec![EmuCmd::MouseMove(70.0, 55.0)]
        );
        assert_eq!(
            emu.on_end(DEV, F1),
            vec![
                EmuCmd::MouseUp(70.0, 55.0, MouseButton::Middle),
                EmuCmd::MouseLeave
            ]
        );
    }

    #[test]
    fn second_finger_releases_middle_drag_and_suppresses() {
        let mut emu = TouchMouseEmu::new();
        emu.on_start(DEV, F1, 0.0, 0.0);
        emu.on_move(DEV, F1, 20.0, 0.0); // middle-drag in flight
                                         // Second finger lands → the drag must end IMMEDIATELY.
        assert_eq!(
            emu.on_start(DEV, F2, 100.0, 100.0),
            vec![EmuCmd::MouseUp(20.0, 0.0, MouseButton::Middle)]
        );
        // Suppressed: primary moves emit nothing.
        assert_eq!(emu.on_move(DEV, F1, 40.0, 0.0), Vec::<EmuCmd>::new());
        // Primary release: hover clear only, NO click, NO middle-up.
        assert_eq!(emu.on_end(DEV, F1), vec![EmuCmd::MouseLeave]);
        assert_eq!(emu.on_end(DEV, F2), Vec::<EmuCmd>::new());
        // A fresh finger afterwards becomes primary again.
        assert_eq!(
            emu.on_start(DEV, F3, 5.0, 5.0),
            vec![EmuCmd::MouseMove(5.0, 5.0)]
        );
    }

    #[test]
    fn pinch_with_still_primary_fires_no_phantom_click() {
        let mut emu = TouchMouseEmu::new();
        let mut all = Vec::new();
        all.extend(emu.on_start(DEV, F1, 100.0, 100.0));
        all.extend(emu.on_start(DEV, F2, 200.0, 100.0));
        all.extend(emu.on_move(DEV, F1, 98.0, 100.0)); // tiny move, < threshold
        all.extend(emu.on_move(DEV, F2, 205.0, 100.0));
        all.extend(emu.on_end(DEV, F2));
        all.extend(emu.on_end(DEV, F1));
        assert!(
            !all.iter()
                .any(|c| matches!(c, EmuCmd::MouseDown(_, _, MouseButton::Left))),
            "a pinch must never synthesize a left click, got: {all:?}"
        );
    }

    #[test]
    fn cancel_during_drag_releases_middle_without_click() {
        let mut emu = TouchMouseEmu::new();
        emu.on_start(DEV, F1, 0.0, 0.0);
        emu.on_move(DEV, F1, 30.0, 0.0);
        assert_eq!(
            emu.on_cancel(DEV, F1),
            vec![
                EmuCmd::MouseUp(30.0, 0.0, MouseButton::Middle),
                EmuCmd::MouseLeave
            ]
        );
    }

    #[test]
    fn cancel_before_threshold_fires_no_click() {
        let mut emu = TouchMouseEmu::new();
        emu.on_start(DEV, F1, 0.0, 0.0);
        assert_eq!(emu.on_cancel(DEV, F1), vec![EmuCmd::MouseLeave]);
    }

    #[test]
    fn non_primary_fingers_never_emit() {
        let mut emu = TouchMouseEmu::new();
        emu.on_start(DEV, F1, 0.0, 0.0);
        emu.on_start(DEV, F2, 50.0, 50.0);
        assert_eq!(emu.on_move(DEV, F2, 80.0, 80.0), Vec::<EmuCmd>::new());
        assert_eq!(emu.on_end(DEV, F2), Vec::<EmuCmd>::new());
        // F1 was suppressed by F2's arrival; its release is leave-only.
        assert_eq!(emu.on_end(DEV, F1), vec![EmuCmd::MouseLeave]);
    }
}
