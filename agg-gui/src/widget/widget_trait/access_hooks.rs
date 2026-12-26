//! Accessibility hooks of the [`Widget`](super::Widget) trait: how a widget
//! describes itself to a screen reader and does what one asks.
//!
//! A trait's items cannot be spread over several files, so this module holds
//! them as a macro that `widget_trait.rs` expands inside `pub trait Widget`.
//! The types are in `access/node.rs`; `access/walk.rs` asks the first hook and
//! `widget/app/access.rs` calls the second. Siblings: `paint_hooks.rs`,
//! `layout_hooks.rs`.

/// The accessibility methods of `Widget`; expanded once, inside the trait.
macro_rules! widget_access_hooks {
    () => {
        /// What this widget is to assistive technology
        /// ([`access`](crate::access)): its role, name, state and what it can
        /// be asked to do.
        ///
        /// Asked on every accessibility update, so it only reads state. The
        /// widget speaks for itself alone: names given by the app, disabled
        /// scopes around it, its place and its focus are worked out for it.
        ///
        /// Default: `None`. The widget is then left out and what is inside it
        /// is reported in its place, which suits a layout container. A
        /// focusable widget is still reported, as an unknown control.
        fn access_node(&self) -> Option<crate::access::AccessNode> {
            None
        }

        /// Do what an assistive technology asks, as if the user had done it
        /// with the mouse or keyboard (the same callbacks run); returns
        /// whether it was done. Called only for actions
        /// [`access_node`](Self::access_node) lists, and only while the widget
        /// can be used. `virtual_child` names the part it is for, by its
        /// [`key`](crate::access::AccessVirtualChild::key).
        ///
        /// A widget taking the focus is the [`App`](crate::App)'s work;
        /// [`Focus`](crate::access::AccessAction::Focus) comes here only to
        /// move between it and its parts:
        /// - to a part that lists it, once the widget has the focus, or, while
        ///   it is the active modal and names an active part, to move that
        ///   highlight with the app's focus left where it is;
        /// - without a part, when the widget itself is asked for while it names
        ///   an active part. Go back from the part if the keys can be on the
        ///   widget (a field with a list of suggestions), else return `false`.
        ///
        /// A redraw is requested when this returns `true`.
        fn perform_access_action(
            &mut self,
            _action: &crate::access::AccessAction,
            _virtual_child: Option<u64>,
        ) -> bool {
            false
        }
    };
}
