//! The `AccessBridge` of a build without the `accessibility` feature: the
//! calls of `bridge.rs`, doing nothing.

use agg_gui::App;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::window::Window;

pub(crate) struct AccessBridge;

impl AccessBridge {
    pub(crate) fn new(_title: String, _proxy: EventLoopProxy<()>) -> Self {
        Self
    }

    pub(crate) fn attach(&mut self, _elwt: &ActiveEventLoop, _window: &Window) {}

    pub(crate) fn process_event(&mut self, _window: &Window, _event: &WindowEvent) {}

    pub(crate) fn update(&mut self, _app: &mut App, _window: &Window, _allowed: bool) -> bool {
        false
    }

    pub(crate) fn answer_without_frame(
        &mut self,
        _app: &mut App,
        _window: &Window,
        _allowed: bool,
    ) {
    }

    pub(crate) fn serve(&mut self, _app: &mut App, _window: &Window, _allowed: bool) -> bool {
        false
    }
}
