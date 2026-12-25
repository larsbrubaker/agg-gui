//! The [`App`]'s part in accessibility: where the tree is on the window, and
//! an assistive technology's action delivered as an event is, so ancestors
//! repaint, a radio button's siblings settle, and a handler can ask where it
//! sits in the window. Which node an action is for and whether it offers it
//! is decided before, in `access/tree.rs`.

use super::tree_paths::widget_at_path_ref;
use crate::access::{AccessAction, Identity};
use crate::geometry::Rect;
use crate::widget::keyboard_scroll::current_lift;
use crate::widget::tree::active_modal_path;
use crate::widget::{event_root, App, Widget};
use crate::widgets::radio_button::{settle_pending_check, settle_pending_check_at_root};

impl App {
    /// `rect` of root logical space (Y-up) as it shows on the window: in
    /// physical pixels from its top-left corner, y down, raised with the tree
    /// while the on-screen keyboard lifts it.
    pub(crate) fn access_window_rect(&self, rect: Rect) -> Rect {
        let scale = crate::ux_scale::effective_scale().max(1e-6);
        let top = rect.y + rect.height + current_lift();
        Rect::new(
            rect.x * scale,
            (self.viewport_height - top) * scale,
            rect.width * scale,
            rect.height * scale,
        )
    }

    /// The whole window in physical pixels.
    pub(crate) fn access_window_bounds(&self) -> Rect {
        let scale = crate::ux_scale::effective_scale().max(1e-6);
        let size = self.viewport_size;
        Rect::new(0.0, 0.0, size.width * scale, size.height * scale)
    }

    /// An assistive technology's request arrived: the user's input, as a key
    /// is. Call before finding its widget, because following the tracked paths
    /// can tell a replaced widget it has focus, and so change the tree.
    pub(crate) fn begin_access_action(&mut self) {
        crate::animation::note_user_input();
        self.resolve_tracked_paths();
    }

    /// Do `action` on the widget at `path`, on its part `virtual_child` when
    /// one is named. Returns whether it was done. Refused outside an active
    /// modal, which takes all input.
    ///
    /// Focus is moved here, shown as when the keyboard moves it; the widget is
    /// asked only to go on to a part that is not its active one.
    pub(crate) fn run_access_action(
        &mut self,
        path: &[usize],
        virtual_child: Option<u64>,
        action: &AccessAction,
    ) -> bool {
        if active_modal_path(self.root.as_ref()).is_some_and(|modal| !path.starts_with(&modal)) {
            return false;
        }
        if *action == AccessAction::Focus {
            let asked = widget_at_path_ref(self.root.as_ref(), path).map(Identity::of);
            self.set_focus_visible(true);
            self.set_focus(Some(path.to_vec()));
            crate::animation::request_draw();
            // The handlers of the focus change may have put another widget
            // there, whose parts are not the ones the user was told of.
            let widget = widget_at_path_ref(self.root.as_ref(), path);
            if widget.map(Identity::of) != asked {
                return false;
            }
            let active = widget
                .and_then(|w| w.access_node())
                .and_then(|node| node.active_child);
            if virtual_child.is_none() || virtual_child == active {
                return true;
            }
        }
        let done = {
            let _root = event_root::enter_dispatch(self.root.as_ref());
            deliver_action(self.root.as_mut(), path, action, virtual_child)
        };
        settle_pending_check_at_root(self.root.as_mut());
        self.remember_told_selection();
        done
    }
}

/// Hand `action` to the widget at `path` below `widget`, marking the widgets
/// on the way dirty when something changed, as `tree::dispatch_event` does.
fn deliver_action(
    widget: &mut dyn Widget,
    path: &[usize],
    action: &AccessAction,
    virtual_child: Option<u64>,
) -> bool {
    let before = crate::animation::invalidation_epoch();
    let done = match path.split_first() {
        None => {
            let done = widget.perform_access_action(action, virtual_child);
            if done {
                crate::animation::request_draw();
            }
            done
        }
        Some((&index, rest)) => {
            let Some(bounds) = widget.children().get(index).map(|c| c.bounds()) else {
                return false;
            };
            let done = {
                let _child = event_root::enter_child(widget, bounds);
                widget
                    .children_mut()
                    .get_mut(index)
                    .is_some_and(|c| deliver_action(c.as_mut(), rest, action, virtual_child))
            };
            settle_pending_check(widget, index);
            done
        }
    };
    if before != crate::animation::invalidation_epoch() {
        widget.mark_dirty();
    }
    done
}
