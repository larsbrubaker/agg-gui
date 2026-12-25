//! The parts of [`ShellLoop`] that concern the window itself rather than the
//! events of a frame: putting it on screen, its geometry and saved bounds, and
//! what a screen reader asks of it. The loop that calls them is
//! `shell_loop.rs`.

use winit::event::Event;
use winit::event_loop::ActiveEventLoop;

use crate::bounds::SavedBounds;
use crate::host::{ShellHost, WindowGeometry};
use crate::shell_loop::ShellLoop;

impl<H: ShellHost> ShellLoop<H> {
    /// Put the window on screen, once, before the loop handles its first
    /// event. Its first frame is already painted (`run::bring_up`), so it never
    /// flashes an OS-default background.
    ///
    /// Any event can be the first: macOS delivers the window's own events
    /// before `NewEvents(Init)`. It waits for one because the accessibility
    /// adapter needs the running loop and must be attached to a window that was
    /// never visible. A loop that ends first shows nothing.
    pub(crate) fn show_window_before(&mut self, event: &Event<()>, elwt: &ActiveEventLoop) {
        if self.shown || matches!(event, Event::LoopExiting) {
            return;
        }
        self.shown = true;
        self.access.attach(elwt, &self.window);
        self.window.set_visible(true);
        if let Some(start) = self.startup {
            eprintln!("[startup] window shown: {:.2?}", start.elapsed());
        }
    }

    /// Do what a screen reader asked for since the last call. It is the
    /// user's input, so the real-input gate that holds back the mouse and
    /// keyboard holds it back too.
    pub(crate) fn serve_accessibility(&mut self) {
        let allowed = self.input.platform_input_enabled();
        let acted = self.access.serve(&mut self.app, &self.window, allowed);
        self.frame_after_accessibility(acted);
    }

    /// Tell screen readers what a painted frame changed.
    pub(crate) fn publish_accessibility(&mut self) {
        let allowed = self.input.platform_input_enabled();
        let acted = self.access.update(&mut self.app, &self.window, allowed);
        self.frame_after_accessibility(acted);
    }

    /// Tell a screen reader what its request did when the loop iteration
    /// painted no frame to tell it: the window is covered or minimized, or its
    /// surface refused the frame.
    pub(crate) fn answer_accessibility_without_frame(&mut self) {
        let allowed = self.input.platform_input_enabled();
        self.access
            .answer_without_frame(&mut self.app, &self.window, allowed);
    }

    /// Ask for the frame that shows what a screen reader did, if it `acted`.
    fn frame_after_accessibility(&mut self, acted: bool) {
        if acted {
            self.input_since_frame = true;
            self.window.request_redraw();
        }
    }

    fn geometry(&self) -> WindowGeometry {
        let size = self.window.inner_size();
        WindowGeometry {
            width: size.width,
            height: size.height,
            maximized: self.maximized,
            fullscreen: self.window.fullscreen().is_some(),
            scale_factor: crate::display_metrics::usable_display_scale(self.window.scale_factor()),
            display_size: self.display_size.get(),
        }
    }

    pub(crate) fn notify_geometry(&mut self) {
        if let Some(monitor) = self.window.current_monitor() {
            let size = monitor.size();
            self.display_size
                .set(f64::from(size.width), f64::from(size.height));
        }
        let geometry = self.geometry();
        self.host.on_geometry_changed(geometry);
    }

    pub(crate) fn current_bounds(&self) -> SavedBounds {
        let (width, height) = self.windowed_size.size();
        SavedBounds {
            width,
            height,
            maximized: self.maximized,
        }
    }

    /// Persist the window bounds when they changed and no mouse button is
    /// held, so a drag-resize doesn't hit the store on every intermediate
    /// size.
    pub(crate) fn save_bounds_if_changed(&mut self) {
        let Some(store) = self.bounds_store.as_ref() else {
            return;
        };
        let bounds = self.current_bounds();
        let idle = self.input.buttons_down() == 0;
        if self.bounds_auto.should_save(idle, bounds) {
            store.save(bounds);
        }
        if let Some(position) = self.windowed_position.position() {
            if self.position_auto.should_save(idle, position) {
                store.save_position(position);
            }
        }
    }
}
