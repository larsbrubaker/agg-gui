//! [`ShellSession`]: the shell's window, GPU and event loop, pumped by the
//! caller instead of owning the thread.
//!
//! [`crate::run`] hands the thread to winit until the window closes. A test
//! driver (agg-gui-automation's `LiveDriver`) needs the opposite: it runs the
//! test body on the UI thread and pumps the window's events itself between
//! steps. `ShellSession` does `run`'s bring-up (`run::bring_up`) and then
//! pumps the very same [`crate::shell_loop::ShellLoop`] through winit's
//! `pump_events` (Windows, macOS, Linux), so every real event takes the arms
//! `run` uses.
//!
//! It also carries the gates an automation run needs (agg-sharp's
//! `RealInputIgnored` and `DesktopDeactivationIgnored`): real input and
//! window activation can be switched off while simulated input, sent through
//! the same [`InputForwarder`], always gets through.
//!
//! A session also remembers whether the desktop is showing the window
//! ([`ShellSession::window_occluded`]). A covered, hidden or locked-away
//! window presents no frames however often one is asked for (its surface
//! refuses them until it is shown again), and a test that waits for frames
//! has to tell that from a shell that stopped painting.
//!
//! **A resize made between pumps reaches the shell at the next pump.** On
//! macOS `Window::request_inner_size` (and maximizing, and fullscreen)
//! resizes the window inside the call, and winit sends `Resized` then and
//! there. Under `run` the shell is listening; a session listens only inside
//! [`ShellSession::pump`], and winit's macOS backend drops an event nobody
//! is listening for (Windows keeps it for the next pump, X11 and Wayland
//! read theirs from the server during one). The shell would go on painting
//! frames of the old size into the resized window. So on macOS each pump
//! first compares the window's size with the last `Resized` the shell was
//! given, and hands it the one it missed ([`missed_resize`]).
//!
//! Unlike `run`, a session leaves agg-gui on its in-process clipboard, so a
//! test never touches the user's clipboard. winit allows one event loop per
//! process, created on the main thread on macOS: one session per process.

#![allow(deprecated)] // winit 0.30's closure `pump_events`, as `run` uses `EventLoop::run`

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use agg_gui::shell_input::{ForwarderEvent, InputForwarder};
use agg_gui::App;
use winit::event::{Event, WindowEvent};
use winit::event_loop::EventLoop;
use winit::platform::pump_events::{EventLoopExtPumpEvents, PumpStatus};
use winit::window::Window;

use crate::host::{ExitAction, ShellHost};
use crate::run::{bring_up, BroughtUp};
use crate::shell_init::ShellInit;
use crate::shell_loop::ShellLoop;
use crate::{ShellConfig, ShellError};

/// An event queued for the next [`ShellSession::pump`], delivered as the OS
/// would deliver it.
enum Queued {
    /// Through the shell's winit arm for it.
    Window(WindowEvent),
    /// At the point a winit arm hands its event on (the real-input gate).
    Platform(ForwarderEvent),
}

/// A shell window whose event loop the caller pumps; see the module docs.
pub struct ShellSession<H: ShellHost> {
    event_loop: EventLoop<()>,
    shell: ShellLoop<H>,
    exit: Rc<Cell<Option<ExitAction>>>,
    error: Rc<RefCell<Option<ShellError>>>,
    queued: VecDeque<Queued>,
    exited: bool,
    seen: Seen,
}

/// What the window's events last told the shell, real or queued.
struct Seen {
    /// The last `WindowEvent::Occluded`.
    occluded: bool,
    /// The size of the last `WindowEvent::Resized` (physical pixels), and
    /// before any, the size the window opened with.
    size: (u32, u32),
}

impl Seen {
    /// Keep in step with a window event on its way to the shell.
    fn note(&mut self, event: &WindowEvent) {
        match event {
            WindowEvent::Occluded(now) => self.occluded = *now,
            WindowEvent::Resized(size) => self.size = (size.width, size.height),
            _ => {}
        }
    }
}

/// The size of the `Resized` the shell is owed, if any: the window is `now`
/// and the last `Resized` the shell was given said `seen` (see the module
/// docs). An empty size is a minimized window, which the shell does not
/// resize for.
fn missed_resize(seen: (u32, u32), now: (u32, u32)) -> Option<(u32, u32)> {
    (now != seen && now.0 > 0 && now.1 > 0).then_some(now)
}

impl<H: ShellHost + 'static> ShellSession<H> {
    /// Open the window, bring up wgpu, build the app and paint its first
    /// frame, exactly as [`crate::run`] does, then return without running
    /// the loop. Marks the calling thread as the UI thread.
    ///
    /// The window is still hidden when this returns: as under `run`, handling
    /// its first event shows it, so it appears during the first
    /// [`pump`](Self::pump). The gates set between the two hold from the
    /// window's first moment on screen.
    pub fn open<B>(config: ShellConfig, build: B) -> Result<Self, ShellError>
    where
        B: FnOnce(&ShellInit<'_>) -> Result<(App, H), ShellError>,
    {
        agg_gui::ui_thread::mark_current_thread_as_ui_thread();
        let BroughtUp {
            event_loop,
            shell,
            exit,
            error,
        } = bring_up(config, build)?;
        let size = shell.window.inner_size();
        Ok(Self {
            event_loop,
            shell,
            exit,
            error,
            queued: VecDeque::new(),
            exited: false,
            seen: Seen {
                occluded: false,
                size: (size.width, size.height),
            },
        })
    }
}

impl<H: ShellHost> ShellSession<H> {
    /// Run the event loop once: the queued events first, then whatever the
    /// OS has, waiting at most `timeout` for something to arrive (`None`
    /// waits). Returns `false` once the loop has exited (a close, a failure),
    /// after which pumping does nothing.
    pub fn pump(&mut self, timeout: Option<Duration>) -> bool {
        if self.exited {
            return false;
        }
        self.queue_missed_resize();
        let shell = &mut self.shell;
        let queued = &mut self.queued;
        let seen = &mut self.seen;
        let status = self.event_loop.pump_events(timeout, |event, elwt| {
            // Before the queued events: they are for a window on screen.
            shell.show_window_before(&event, elwt);
            while let Some(next) = queued.pop_front() {
                match next {
                    Queued::Window(event) => {
                        seen.note(&event);
                        shell.window_event(event, elwt);
                    }
                    Queued::Platform(event) => shell.forward(event),
                }
            }
            if let Event::WindowEvent { event, .. } = &event {
                seen.note(event);
            }
            shell.handle(event, elwt);
        });
        if let PumpStatus::Exit(_) = status {
            self.exited = true;
        }
        !self.exited
    }

    /// Queue, ahead of everything else, the `Resized` of a resize made since
    /// the last pump that winit dropped (macOS only: see the module docs).
    /// Asking the window its size is a local call there; on X11 it is a
    /// round trip to the server, which no pump should pay for nothing.
    fn queue_missed_resize(&mut self) {
        if !cfg!(target_os = "macos") {
            return;
        }
        let now = self.shell.window.inner_size();
        if let Some((width, height)) = missed_resize(self.seen.size, (now.width, now.height)) {
            // Recorded now, so a pump that delivers nothing does not queue
            // it twice.
            self.seen.size = (width, height);
            self.queued.push_front(Queued::Window(WindowEvent::Resized(
                winit::dpi::PhysicalSize::new(width, height),
            )));
        }
    }

    /// Whether the loop has exited.
    pub fn has_exited(&self) -> bool {
        self.exited
    }

    /// The first error that ended the loop (a lost surface, a failed GPU
    /// rebuild), taken.
    pub fn take_error(&mut self) -> Option<ShellError> {
        self.error.borrow_mut().take()
    }

    /// The app.
    pub fn app(&self) -> &App {
        &self.shell.app
    }

    /// The app, mutably.
    pub fn app_mut(&mut self) -> &mut App {
        &mut self.shell.app
    }

    /// The host.
    pub fn host(&self) -> &H {
        &self.shell.host
    }

    /// The host, mutably.
    pub fn host_mut(&mut self) -> &mut H {
        &mut self.shell.host
    }

    /// The OS window.
    pub fn window(&self) -> &Window {
        &self.shell.window
    }

    /// The window's input bookkeeping (cursor, held buttons and modifiers,
    /// click counting, the real-input gate).
    pub fn forwarder(&self) -> &InputForwarder {
        &self.shell.input
    }

    /// Deliver a simulated input event now, through the forwarder the winit
    /// arms feed. Never gated.
    pub fn send_simulated(&mut self, event: ForwarderEvent) {
        self.shell.input_since_frame = true;
        self.shell.input.simulated(&mut self.shell.app, event);
    }

    /// Queue a window event for the start of the next [`pump`](Self::pump),
    /// where it takes the shell's own winit arm, as an event from the OS
    /// does (a real mouse move, a cursor leave, a focus change, a close).
    pub fn queue_window_event(&mut self, event: WindowEvent) {
        self.queued.push_back(Queued::Window(event));
    }

    /// Queue OS input for the start of the next [`pump`](Self::pump), at the
    /// point the shell's winit arms hand their events on, the real-input
    /// gate included. For what winit cannot build outside itself: a key
    /// press (`winit::event::KeyEvent` has private fields) becomes the
    /// `ForwarderEvent` its `KeyboardInput` arm would forward.
    pub fn queue_platform_input(&mut self, event: ForwarderEvent) {
        self.queued.push_back(Queued::Platform(event));
    }

    /// Let real input through, or drop it (agg-sharp's `RealInputIgnored`):
    /// gates every input arm; the window still paints, resizes and closes.
    pub fn set_platform_input_enabled(&mut self, enabled: bool) {
        self.shell.input.set_platform_input_enabled(enabled);
    }

    /// Whether real input reaches the app.
    pub fn platform_input_enabled(&self) -> bool {
        self.shell.input.platform_input_enabled()
    }

    /// Let the window gaining or losing key status reach the app, or drop it
    /// (agg-sharp's `DesktopDeactivationIgnored`).
    pub fn set_platform_deactivation_enabled(&mut self, enabled: bool) {
        self.shell.platform_deactivation = enabled;
    }

    /// Whether window activation changes reach the app.
    pub fn platform_deactivation_enabled(&self) -> bool {
        self.shell.platform_deactivation
    }

    /// Ask the window to close as its close button does: the next pump runs
    /// the `CloseRequested` arm, so [`ShellHost::on_close_requested`] may
    /// veto it.
    pub fn request_close(&mut self) {
        self.queue_window_event(WindowEvent::CloseRequested);
    }

    /// Close the window at the next pump, with no veto.
    pub fn force_close(&mut self) {
        if self.exit.get().is_none() {
            self.exit.set(Some(ExitAction::Exit));
        }
    }

    /// Frames painted so far, the first (hidden-window) frame included.
    pub fn presented_frames(&self) -> u64 {
        self.shell.painter.frames_painted()
    }

    /// Whether the desktop has stopped showing the window: covered by other
    /// windows, hidden, minimized, on another desktop or behind a locked
    /// screen. It is what the OS last reported (`WindowEvent::Occluded`), so
    /// it is `false` until the OS reports, and stays `false` where the
    /// platform never does (Windows, Wayland) or for a window that opened
    /// already covered (macOS reports changes only).
    ///
    /// While it is `true` the surface may refuse every frame (macOS does),
    /// so [`presented_frames`](Self::presented_frames) stands still however
    /// often a frame is asked for, and the shell paints again when the
    /// window is shown again. A test that waits for frames should not count
    /// that time against the shell.
    pub fn window_occluded(&self) -> bool {
        self.seen.occluded
    }
}

impl<H: ShellHost> Drop for ShellSession<H> {
    /// The loop's final flush (bounds, [`ShellHost::on_exit`], the GPU
    /// drained within its budget), once, if the loop never exited.
    fn drop(&mut self) {
        self.shell.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::missed_resize;

    #[test]
    fn a_window_of_another_size_than_the_shell_heard_owes_it_a_resize() {
        assert_eq!(missed_resize((640, 480), (400, 300)), Some((400, 300)));
        assert_eq!(missed_resize((640, 480), (640, 300)), Some((640, 300)));
    }

    #[test]
    fn a_window_of_the_size_the_shell_heard_owes_it_nothing() {
        assert_eq!(missed_resize((640, 480), (640, 480)), None);
    }

    #[test]
    fn a_minimized_window_owes_no_resize() {
        // The shell ignores empty sizes; restoring reports a real one.
        assert_eq!(missed_resize((640, 480), (0, 0)), None);
        assert_eq!(missed_resize((640, 480), (0, 480)), None);
        assert_eq!(missed_resize((640, 480), (640, 0)), None);
    }
}
