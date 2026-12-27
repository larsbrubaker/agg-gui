//! The [`App`]'s part in accessibility: where the tree is on the window, and
//! an assistive technology's action delivered as an event is, so ancestors
//! repaint, a radio button's siblings settle, and a handler can ask where it
//! sits in the window. Which node an action is for and whether it offers it
//! is decided before, in `access/tree.rs`.

use super::tree_paths::{collect_focusable, widget_at_path_ref};
use crate::access::{AccessAction, AccessNode, AccessRole, AccessVirtualChild, Identity};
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
    /// Focus is moved here, shown as when the keyboard moves it. The widget is
    /// asked only to go on to a part that is not its active one, or told, asked
    /// for itself, that the user wants it and not the active part it has: a
    /// field goes from a suggestion back to its text. One whose keys are always
    /// on a part (a list, a tree) ignores that, and the answer. A widget that
    /// takes no focus itself but folds one that does leaves it to that one. A
    /// part of an open popup is only highlighted by its widget: the focus stays
    /// on the field a menu left it on, unless the widget has it already.
    ///
    /// A widget told to open its popup takes the focus first, as a press gives
    /// it, so that it is there when the popup closes. A page swapped for that of
    /// another tab lets go of the focus first, as a press has it, or what had it
    /// would not hear and the focus fall to whatever stands there in the other.
    /// So does all else inside the tabs' widget, a sidebar that stays too: a
    /// press takes the focus from there as well.
    pub(crate) fn run_access_action(
        &mut self,
        path: &[usize],
        virtual_child: Option<u64>,
        action: &AccessAction,
    ) -> bool {
        let modal = active_modal_path(self.root.as_ref());
        if modal.as_ref().is_some_and(|modal| !path.starts_with(modal)) {
            return false;
        }
        if *action == AccessAction::Focus {
            let in_popup = virtual_child.is_some()
                && modal.as_deref() == Some(path)
                && self.focus != Some(self.focus_holder(path));
            let highlighted = in_popup.then(|| self.active_part(path)).flatten();
            let done = match highlighted {
                Some(_) => virtual_child == highlighted,
                None => match self.focus_for_access(path) {
                    true => virtual_child.is_none() || virtual_child == self.active_part(path),
                    false => return false,
                },
            };
            if done {
                if virtual_child.is_none() && self.active_part(path).is_some() {
                    deliver_action_from(self.root.as_mut(), path, action, None);
                }
                return true;
            }
        }
        if virtual_child.is_none()
            && matches!(action, AccessAction::Click | AccessAction::Expand)
            && self.focuses_to_open(path)
            && !self.focus_for_access(path)
        {
            return false;
        }
        if *action == AccessAction::Click {
            if let Some((key, tab)) = self.tab_over_focus(path, virtual_child) {
                let asked = widget_at_path_ref(self.root.as_ref(), path).map(Identity::of);
                self.set_focus(None);
                // Whoever heard of it may have replaced the tabs or closed one,
                // and another now stand under the same key.
                let same_widget =
                    widget_at_path_ref(self.root.as_ref(), path).map(Identity::of) == asked;
                let same_tab = self
                    .tab_part(path, key)
                    .is_some_and(|now| now.name == tab.name && !now.disabled);
                if !same_widget || !same_tab {
                    return false;
                }
            }
        }
        let done = deliver_action_from(self.root.as_mut(), path, action, virtual_child);
        self.remember_told_selection();
        done
    }

    /// Move the focus to the widget at `path`, or the one that holds it for
    /// that, shown as when the keyboard moves it. Returns false when the
    /// handlers of the focus change put another widget at either place: its
    /// parts are not the ones the user was told of.
    fn focus_for_access(&mut self, path: &[usize]) -> bool {
        let holder = self.focus_holder(path);
        let identities = |app: &Self| {
            [path, &holder].map(|at| widget_at_path_ref(app.root.as_ref(), at).map(Identity::of))
        };
        let asked = identities(self);
        self.set_focus_visible(true);
        self.set_focus(Some(holder.clone()));
        crate::animation::request_draw();
        identities(self) == asked
    }

    /// The path of the widget that has the focus when the one at `path` is
    /// said to: itself, or, when it takes none, a widget folded into it: the
    /// one focused now, or else the first that can be.
    fn focus_holder(&self, path: &[usize]) -> Vec<usize> {
        let folding = widget_at_path_ref(self.root.as_ref(), path).filter(|widget| {
            !widget.is_focusable() && widget.access_node().is_some_and(|n| n.children_folded)
        });
        let Some(folding) = folding else {
            return path.to_vec();
        };
        if let Some(focus) = self.focus.as_ref().filter(|focus| focus.starts_with(path)) {
            return focus.clone();
        }
        let below = first_focusable_below(folding).unwrap_or_default();
        [path, &below].concat()
    }

    /// The widget at `path` opens a popup and takes the focus when pressed.
    fn focuses_to_open(&self, path: &[usize]) -> bool {
        widget_at_path_ref(self.root.as_ref(), path).is_some_and(|widget| {
            widget.is_focusable()
                && !widget.keeps_focus_on_press()
                && widget
                    .access_node()
                    .is_some_and(|node| node.popup.is_some())
        })
    }

    /// The part `part` of the widget at `path`, with its key, if that is the tab
    /// of a page not on show and the focus is inside the widget.
    fn tab_over_focus(&self, path: &[usize], part: Option<u64>) -> Option<(u64, AccessNode)> {
        let below = |focus: &[usize]| focus.starts_with(path) && focus.len() > path.len();
        let key = part.filter(|_| self.focus.as_deref().is_some_and(below))?;
        let tab = self.tab_part(path, key)?;
        (tab.selected == Some(false)).then_some((key, tab))
    }

    /// The tab that is the part `key` of the widget at `path`.
    fn tab_part(&self, path: &[usize], key: u64) -> Option<AccessNode> {
        fn find(parts: Vec<AccessVirtualChild>, key: u64) -> Option<AccessNode> {
            parts.into_iter().find_map(|part| {
                if part.key == key {
                    return Some(part.node);
                }
                find(part.node.virtual_children, key)
            })
        }
        let widget = widget_at_path_ref(self.root.as_ref(), path)?;
        find(widget.access_node()?.virtual_children, key)
            .filter(|node| node.role == AccessRole::Tab)
    }

    /// The part the widget at `path` names as its active one.
    fn active_part(&self, path: &[usize]) -> Option<u64> {
        let widget = widget_at_path_ref(self.root.as_ref(), path)?;
        widget.access_node()?.active_child
    }
}

/// The path below `widget` of the first widget there that Tab reaches.
pub(crate) fn first_focusable_below(widget: &dyn Widget) -> Option<Vec<usize>> {
    let mut found = Vec::new();
    collect_focusable(widget, &mut Vec::new(), &mut found);
    found.into_iter().find(|path| !path.is_empty())
}

/// Hand `action` to the widget at `path` below `root`, with what a dispatch
/// does around an event: a handler can ask where it sits, and a radio button
/// settles. `root` is the app's, or a widget outside its tree that a menu's row
/// hosts.
pub(crate) fn deliver_action_from(
    root: &mut dyn Widget,
    path: &[usize],
    action: &AccessAction,
    virtual_child: Option<u64>,
) -> bool {
    let done = {
        let _root = event_root::enter_dispatch(root);
        deliver_action(root, path, action, virtual_child)
    };
    settle_pending_check_at_root(root);
    done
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
