//! [`Publisher`]: which tree update goes to the platform and when, and the
//! requests that come back carried out. It knows no window: `bridge.rs` gives
//! it the way to the platform, a test its own.
//!
//! While no client listens nothing is done: the app's tree is not walked. A
//! client that connects gets the whole tree, then after each frame only what
//! changed.
//!
//! **Actions come before updates.** A client asks about the tree it was last
//! told, and `AccessTree` refuses a node that may have become another widget
//! since, until its next update settles which widget has the id. So every
//! action received is carried out before the tree is updated, and one that
//! turns up when the platform is about to take an update puts that off.
//!
//! **The result of an action comes with the next frame.** Until the app is laid
//! out again, a widget that rebuilt its contents has them nowhere, and they
//! would be told as gone. A window that can't paint (covered, minimized) still
//! owes its client the result: [`Publisher::answer_without_frame`].

use std::collections::VecDeque;
use std::sync::mpsc::Receiver;

use accesskit::{ActionRequest, TreeUpdate};
use agg_gui::access::AccessTree;
use agg_gui::{App, Size};

use super::mapping::{asked_action, tree_update, Asked};

/// What the platform asks of the shell.
pub(super) enum Request {
    /// A client connected and needs the whole tree. Comes again when one
    /// connects after a [`Deactivate`](Self::Deactivate).
    Activate,
    Action(ActionRequest),
    /// The last client left.
    Deactivate,
}

/// Decides what is sent; see the module docs.
pub(super) struct Publisher {
    tree: AccessTree,
    inbox: Receiver<Request>,
    /// A client listens.
    active: bool,
    /// The platform needs the whole tree next, not the changes.
    owes_whole: bool,
    /// Actions received and not carried out yet.
    actions: VecDeque<ActionRequest>,
    /// The client was not told yet what became of an action.
    unanswered: bool,
}

impl Publisher {
    pub(super) fn new(inbox: Receiver<Request>) -> Self {
        Self {
            tree: AccessTree::new(),
            inbox,
            active: false,
            owes_whole: false,
            actions: VecDeque::new(),
            unanswered: false,
        }
    }

    /// After a painted frame: send what changed in `app` since the last update
    /// through `deliver`, which runs the closure it is given if the platform
    /// still listens. Actions received by now are carried out first, unless not
    /// `allowed`, and if one did something the update waits for the next frame.
    /// Returns whether the app needs that frame.
    pub(super) fn publish(
        &mut self,
        app: &mut App,
        allowed: bool,
        title: impl FnOnce() -> String,
        deliver: impl FnOnce(Box<dyn FnOnce() -> TreeUpdate + '_>),
    ) -> bool {
        let connected = self.receive();
        let done = self.carry_out(app, allowed);
        if connected || !done {
            self.send(app, title, deliver);
        }
        self.unanswered |= done;
        self.unanswered
    }

    /// Between frames: carry out the actions received, dropping them unless
    /// `allowed`. Only a client that just connected is sent anything, the whole
    /// tree. Returns whether the app needs a frame, after which
    /// [`publish`](Self::publish) tells the result.
    pub(super) fn serve(
        &mut self,
        app: &mut App,
        allowed: bool,
        title: impl FnOnce() -> String,
        deliver: impl FnOnce(Box<dyn FnOnce() -> TreeUpdate + '_>),
    ) -> bool {
        let connected = self.receive();
        let done = self.carry_out(app, allowed);
        let owed = self.unanswered;
        if connected {
            self.send(app, title, deliver);
        }
        self.unanswered |= owed;
        done
    }

    /// Tell the client what became of its actions though no frame was painted
    /// for them. Does nothing when nothing is owed.
    ///
    /// The app is laid out first, at the size it was last laid out at, which is
    /// the one its host chose. A layout asked for stays asked for, so the
    /// host's next frame still makes its own.
    pub(super) fn answer_without_frame(
        &mut self,
        app: &mut App,
        allowed: bool,
        title: impl FnOnce() -> String,
        deliver: impl FnOnce(Box<dyn FnOnce() -> TreeUpdate + '_>),
    ) {
        self.receive();
        self.carry_out(app, allowed);
        if !self.unanswered {
            return;
        }
        let scale = agg_gui::ux_scale::effective_scale();
        let logical = agg_gui::current_viewport();
        if logical.width > 0.0 && logical.height > 0.0 {
            let asked = agg_gui::animation::layout_requested();
            app.layout(Size::new(logical.width * scale, logical.height * scale));
            if asked {
                agg_gui::animation::request_layout();
            }
        }
        self.send(app, title, deliver);
    }

    /// Bring the tree up to date and hand it to the platform. Call with no
    /// action waiting.
    ///
    /// The tree is updated only once the platform takes the update, so what it
    /// turns down is still to be told next time.
    fn send(
        &mut self,
        app: &App,
        title: impl FnOnce() -> String,
        deliver: impl FnOnce(Box<dyn FnOnce() -> TreeUpdate + '_>),
    ) {
        self.unanswered = false;
        if !self.active {
            return;
        }
        let title = title();
        deliver(Box::new(|| {
            // The platform's threads may have been at work since the last
            // look. A new client can't use the changes alone, and its request
            // is in the inbox before the platform runs this.
            self.receive();
            if !self.actions.is_empty() {
                // They go first. Tell again what was told, and the changes
                // after them.
                if let Some(told) = self.tree.full() {
                    self.owes_whole = false;
                    self.unanswered = true;
                    return tree_update(&told, true);
                }
            }
            let changes = self.tree.update(app, &title);
            if std::mem::take(&mut self.owes_whole) {
                if let Some(whole) = self.tree.full() {
                    return tree_update(&whole, true);
                }
            }
            tree_update(&changes, false)
        }));
    }

    /// Carry out the actions received, or drop them unless `allowed`. Returns
    /// whether one was done.
    fn carry_out(&mut self, app: &mut App, allowed: bool) -> bool {
        let mut done = false;
        while let Some(request) = self.actions.pop_front() {
            if self.active && allowed {
                done |= self.perform(app, &request);
            }
        }
        self.unanswered = self.active && (self.unanswered || done);
        done
    }

    /// Do what `request` asks. The log says which action it was and of which
    /// node, never what it carries: that may be a password.
    fn perform(&mut self, app: &mut App, request: &ActionRequest) -> bool {
        let (action, node) = (request.action, request.target_node.0);
        let has_text = |id| self.tree.node(id).is_some_and(|node| node.text.is_some());
        let Some((id, asked)) = asked_action(request, has_text) else {
            log::debug!("agg-gui-shell: ignoring the accessibility request {action:?} of {node}");
            return false;
        };
        let done = match asked {
            Asked::Action(action) => self.tree.perform(app, id, &action),
            Asked::Selection { anchor, caret } => self.tree.select_text(app, id, anchor, caret),
        };
        if !done {
            log::debug!(
                "agg-gui-shell: the accessibility request {action:?} of {node} was refused"
            );
        }
        done
    }

    /// Take in what the platform's threads sent. Returns whether a client
    /// connected.
    fn receive(&mut self) -> bool {
        let mut connected = false;
        while let Ok(request) = self.inbox.try_recv() {
            match request {
                Request::Activate => {
                    self.active = true;
                    self.owes_whole = true;
                    connected = true;
                }
                Request::Action(request) => self.actions.push_back(request),
                Request::Deactivate => self.active = false,
            }
        }
        connected
    }
}
