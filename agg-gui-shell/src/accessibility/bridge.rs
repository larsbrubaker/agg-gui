//! [`AccessBridge`]: a window's AccessKit adapter, and the handlers through
//! which it reaches the shell.
//!
//! The platform may call the handlers on a thread of its own, where the app
//! cannot be touched. So they only put the request in a channel and wake the
//! loop, which serves it on the UI thread. The tree a client asks for comes
//! with the update that follows; until then AccessKit shows it an empty window.

use std::sync::mpsc::{channel, Sender};

use accesskit::{ActionHandler, ActionRequest, ActivationHandler, DeactivationHandler, TreeUpdate};
use accesskit_winit::Adapter;
use agg_gui::App;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::window::Window;

use super::publisher::{Publisher, Request};

/// The shell's end of a window's accessibility.
pub(crate) struct AccessBridge {
    /// `None` until the loop runs ([`attach`](Self::attach)).
    adapter: Option<Adapter>,
    publisher: Publisher,
    handler: Handler,
    /// The title the window was created with, for a platform where winit does
    /// not give the current one back (X11).
    title: String,
}

impl AccessBridge {
    /// The bridge of a window titled `title`, whose handlers wake the loop
    /// through `proxy`.
    pub(crate) fn new(title: String, proxy: EventLoopProxy<()>) -> Self {
        let (requests, inbox) = channel();
        Self {
            adapter: None,
            publisher: Publisher::new(inbox),
            handler: Handler { requests, proxy },
            title,
        }
    }

    /// Attach the platform adapter to `window`, which must not have been shown
    /// yet: AccessKit panics on a visible one. An app that showed it while it
    /// was being built goes without, rather than down.
    pub(crate) fn attach(&mut self, elwt: &ActiveEventLoop, window: &Window) {
        if window.is_visible() == Some(true) {
            log::warn!(
                "agg-gui-shell: the window was shown before the event loop ran, so screen \
                 readers cannot read it"
            );
            return;
        }
        self.adapter = Some(Adapter::with_direct_handlers(
            elwt,
            window,
            self.handler.clone(),
            self.handler.clone(),
            self.handler.clone(),
        ));
    }

    /// Tell the platform of a window event (the focus, the window's place),
    /// before the app handles it.
    pub(crate) fn process_event(&mut self, window: &Window, event: &WindowEvent) {
        if let Some(adapter) = &mut self.adapter {
            adapter.process_event(window, event);
        }
    }

    /// Send what changed since the last call, if a client listens. Call after
    /// a painted frame, which has laid the widgets out. Returns whether the app
    /// needs another frame, because an action was carried out.
    ///
    /// Here and below, clients' actions are dropped unless `allowed`.
    pub(crate) fn update(&mut self, app: &mut App, window: &Window, allowed: bool) -> bool {
        let (adapter, title) = (&mut self.adapter, &self.title);
        self.publisher.publish(
            app,
            allowed,
            || current_title(window, title),
            deliver_to(adapter),
        )
    }

    /// Carry out what clients asked for since the last call. Returns whether
    /// the app did anything, and so needs a frame, which tells the client.
    pub(crate) fn serve(&mut self, app: &mut App, window: &Window, allowed: bool) -> bool {
        let (adapter, title) = (&mut self.adapter, &self.title);
        self.publisher.serve(
            app,
            allowed,
            || current_title(window, title),
            deliver_to(adapter),
        )
    }

    /// Tell clients what became of their actions if no frame did. Call at the
    /// end of a loop iteration, after any painting.
    pub(crate) fn answer_without_frame(&mut self, app: &mut App, window: &Window, allowed: bool) {
        let (adapter, title) = (&mut self.adapter, &self.title);
        self.publisher.answer_without_frame(
            app,
            allowed,
            || current_title(window, title),
            deliver_to(adapter),
        );
    }
}

fn current_title(window: &Window, created_with: &str) -> String {
    let title = window.title();
    if title.is_empty() {
        created_with.to_owned()
    } else {
        title
    }
}

/// How the publisher reaches the platform: AccessKit runs the update's closure
/// only while a client listens.
fn deliver_to(
    adapter: &mut Option<Adapter>,
) -> impl FnOnce(Box<dyn FnOnce() -> TreeUpdate + '_>) + '_ {
    move |make| {
        if let Some(adapter) = adapter {
            adapter.update_if_active(make);
        }
    }
}

/// Passes AccessKit's calls on to the loop; see the module docs.
#[derive(Clone)]
struct Handler {
    requests: Sender<Request>,
    proxy: EventLoopProxy<()>,
}

impl Handler {
    /// Neither failure is an error: the shell is gone, and so is the window.
    fn pass_on(&self, request: Request) {
        let _ = self.requests.send(request);
        let _ = self.proxy.send_event(());
    }
}

impl ActivationHandler for Handler {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.pass_on(Request::Activate);
        None
    }
}

impl ActionHandler for Handler {
    fn do_action(&mut self, request: ActionRequest) {
        self.pass_on(Request::Action(request));
    }
}

impl DeactivationHandler for Handler {
    fn deactivate_accessibility(&mut self) {
        self.pass_on(Request::Deactivate);
    }
}
