//! Index-path helpers over the widget tree.
//!
//! Carved out of `app.rs` so that file stays under the workspace 800-line
//! cap. These walk the `App` root by `Vec<usize>` child-index paths: collect
//! every focusable widget in paint order, and resolve a path to a (mutable or
//! shared) widget reference, or `None` when the path has gone stale. Used by `App`'s focus, hit-test, and
//! bring-to-front logic. Also drops focus whose path can no longer take it
//! (a hidden or interaction-blocked subtree, such as a closing `Window`).

use crate::widget::Widget;

/// Collect all focusable widgets in paint order (DFS root → leaves).
/// Returns their paths as `Vec<Vec<usize>>`.
///
/// Subtrees that are not visible, or that sit under a widget which
/// [`Widget::blocks_child_interaction`] (a disabled scope), are skipped
/// entirely: keyboard focus must not reach a widget the user cannot see or
/// interact with — matching egui's `UiBuilder::disabled()`/`invisible()`.
pub(super) fn collect_focusable(
    widget: &dyn Widget,
    current_path: &mut Vec<usize>,
    out: &mut Vec<Vec<usize>>,
) {
    if !widget.is_visible() || widget.blocks_child_interaction() {
        return;
    }
    if widget.is_focusable() {
        out.push(current_path.clone());
    }
    for (i, child) in widget.children().iter().enumerate() {
        current_path.push(i);
        collect_focusable(child.as_ref(), current_path, out);
        current_path.pop();
    }
}

/// `true` while every widget on `path`, the target included, could still
/// take focus under [`collect_focusable`]'s rules: visible and not inside a
/// subtree that [`Widget::blocks_child_interaction`]. A stale path is not
/// reachable. `App` drops focus that loses this (agg-sharp's `GuiWidget`
/// unfocuses a subtree that is hidden), so a closing `Window` or a hidden
/// panel keeps no keyboard focus.
pub(super) fn focus_path_reachable(root: &dyn Widget, path: &[usize]) -> bool {
    let mut widget = root;
    for &idx in path {
        if !widget.is_visible() || widget.blocks_child_interaction() {
            return false;
        }
        match widget.children().get(idx) {
            Some(child) => widget = child.as_ref(),
            None => return false,
        }
    }
    widget.is_visible() && !widget.blocks_child_interaction()
}

/// Whether every widget on `path`, the root and the target included, is
/// visible. `false` for a stale path.
pub(super) fn path_visible(root: &dyn Widget, path: &[usize]) -> bool {
    root.is_visible()
        && match path.split_first() {
            Some((&idx, rest)) => root
                .children()
                .get(idx)
                .is_some_and(|child| path_visible(child.as_ref(), rest)),
            None => true,
        }
}

/// Whether `path` names a widget and that widget is out of sight. A path that
/// names none (its widget was removed) is not hidden.
pub(super) fn path_hidden(root: &dyn Widget, path: &[usize]) -> bool {
    widget_at_path_ref(root, path).is_some() && !path_visible(root, path)
}

impl super::App {
    /// Let go of focus held inside a subtree that can no longer take it (see
    /// [`focus_path_reachable`]), or by a widget that is no longer focusable
    /// (a field its owner's enabled cell turned off, which only learns of it at
    /// its own layout); the widget receives `FocusLost`. Run by `App::layout`
    /// after pending focus requests are applied.
    pub(super) fn drop_unreachable_focus(&mut self) {
        let unreachable = self.focus.as_deref().is_some_and(|p| {
            !focus_path_reachable(self.root.as_ref(), p)
                || widget_at_path_ref(self.root.as_ref(), p).is_some_and(|w| !w.is_focusable())
        });
        if unreachable {
            self.set_focus(None);
        }
    }
}

/// Get a mutable reference to the widget at the given path; `None` when the
/// path no longer names a widget (a stored path whose widget, or an ancestor
/// of it, has since been removed from the tree).
pub(super) fn widget_at_path<'a>(
    root: &'a mut Box<dyn Widget>,
    path: &[usize],
) -> Option<&'a mut dyn Widget> {
    let Some((&idx, rest)) = path.split_first() else {
        return Some(root.as_mut());
    };
    widget_at_path(root.children_mut().get_mut(idx)?, rest)
}

/// Shared-reference form of [`widget_at_path`]; `None` for a stale path.
pub(super) fn widget_at_path_ref<'a>(
    root: &'a dyn Widget,
    path: &[usize],
) -> Option<&'a dyn Widget> {
    let Some((&idx, rest)) = path.split_first() else {
        return Some(root);
    };
    widget_at_path_ref(root.children().get(idx)?.as_ref(), rest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw_ctx::DrawCtx;
    use crate::event::{Event, EventResult};
    use crate::geometry::{Rect, Size};

    /// A leaf widget that reports itself focusable (stands in for a TextField).
    struct Focusable {
        bounds: Rect,
        children: Vec<Box<dyn Widget>>,
    }
    impl Widget for Focusable {
        fn bounds(&self) -> Rect {
            self.bounds
        }
        fn set_bounds(&mut self, b: Rect) {
            self.bounds = b;
        }
        fn children(&self) -> &[Box<dyn Widget>] {
            &self.children
        }
        fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
            &mut self.children
        }
        fn layout(&mut self, available: Size) -> Size {
            available
        }
        fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
        fn on_event(&mut self, _e: &Event) -> EventResult {
            EventResult::Ignored
        }
        fn is_focusable(&self) -> bool {
            true
        }
    }

    /// A scope wrapping one focusable child, mirroring the demo's `GalleryScope`
    /// Visible / Interactive controls via `is_visible` / `blocks_child_interaction`.
    struct Scope {
        bounds: Rect,
        children: Vec<Box<dyn Widget>>,
        visible: bool,
        blocked: bool,
    }
    impl Widget for Scope {
        fn bounds(&self) -> Rect {
            self.bounds
        }
        fn set_bounds(&mut self, b: Rect) {
            self.bounds = b;
        }
        fn children(&self) -> &[Box<dyn Widget>] {
            &self.children
        }
        fn children_mut(&mut self) -> &mut Vec<Box<dyn Widget>> {
            &mut self.children
        }
        fn layout(&mut self, available: Size) -> Size {
            available
        }
        fn paint(&mut self, _ctx: &mut dyn DrawCtx) {}
        fn on_event(&mut self, _e: &Event) -> EventResult {
            EventResult::Ignored
        }
        fn is_visible(&self) -> bool {
            self.visible
        }
        fn blocks_child_interaction(&self) -> bool {
            self.blocked
        }
    }

    fn scope(visible: bool, blocked: bool) -> Scope {
        Scope {
            bounds: Rect::new(0.0, 0.0, 10.0, 10.0),
            children: vec![Box::new(Focusable {
                bounds: Rect::new(0.0, 0.0, 10.0, 10.0),
                children: Vec::new(),
            })],
            visible,
            blocked,
        }
    }

    fn focusable_paths(root: &dyn Widget) -> Vec<Vec<usize>> {
        let mut out = Vec::new();
        collect_focusable(root, &mut Vec::new(), &mut out);
        out
    }

    #[test]
    fn interactive_scope_exposes_child_to_focus() {
        let root = scope(true, false);
        assert_eq!(focusable_paths(&root), vec![vec![0]]);
    }

    #[test]
    fn non_interactive_scope_hides_child_from_focus() {
        // Interactive off (blocks_child_interaction): Tab must not reach the field.
        let root = scope(true, true);
        assert!(focusable_paths(&root).is_empty());
    }

    #[test]
    fn invisible_scope_hides_child_from_focus() {
        // Visible off: the field is neither painted nor focusable.
        let root = scope(false, false);
        assert!(focusable_paths(&root).is_empty());
    }
}
