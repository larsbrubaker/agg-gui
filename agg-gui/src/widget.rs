//! Widget trait, tree traversal, and the top-level [`App`] struct.
//!
//! # Coordinate system
//!
//! Widget bounds are expressed in **parent-local** first-quadrant (Y-up)
//! coordinates. A widget at `bounds.x = 10, bounds.y = 20` is drawn 10 units
//! right and 20 units up from its parent's bottom-left corner.
//!
//! OS/browser mouse events arrive in Y-down screen coordinates. The single
//! conversion `y_up = viewport_height - y_down` happens inside
//! [`App::on_mouse_move`] / [`App::on_mouse_down`] / [`App::on_mouse_up`].
//! All widget code sees Y-up coordinates only.
//!
//! # Tree traversal
//!
//! Paint: root → leaves (children painted on top of parents).
//! Hit test: root → leaves (deepest child under cursor wins).
//! Event dispatch: leaf → root (events bubble up; any widget can consume).

// Submodules (`app`, `tree`, `paint`, ...) glob-import these via `super::*`.
use crate::draw_ctx::DrawCtx;
use crate::event::{Event, EventResult, Key, Modifiers};
use crate::geometry::{Point, Rect, Size};

mod text_revision;
mod widget_trait;

pub use text_revision::TextRevision;
pub use widget_trait::{CaretWord, TextSelection, Widget};

mod app;
mod backbuffer;
mod clear_spot;
pub mod coords;
mod event_observer;
pub(crate) mod event_root;
pub(crate) mod keyboard_lift;
pub(crate) mod keyboard_resize;
pub(crate) mod keyboard_scroll;
mod named_target;
mod paint;
pub mod paint_geometry;
pub(crate) mod paint_timing;
pub(crate) mod paint_walk;
mod preview_route;
mod tree;
mod tree_inspector;

pub(crate) use app::{deliver_action_from, first_focusable_below, Anchored};
pub use app::{under_mouse_state_of, App, UnderMouseState, WidgetAnchor, WidgetId};
pub(crate) use backbuffer::next_content_version;
pub use backbuffer::{
    BackbufferBand, BackbufferCache, BackbufferKind, BackbufferMode, BackbufferSpec,
    BackbufferState, CompositingLayer,
};
pub use clear_spot::nearest_clear_spot;
pub use event_observer::{observe_events, EventObserver};
pub use event_root::{event_pointer_local, event_rect_to_root, event_root_transform};
pub use named_target::NamedTarget;
pub(crate) use paint::paint_subtree_forced;
pub use paint::{
    current_paint_clip, is_local_rect_in_paint_clip, logical_root_transform, paint_global_overlays,
    paint_subtree, visible_root_rect,
};
pub use paint_walk::{painted_over, walk_painted, PaintWalk};
pub use preview_route::previewed_child;
pub use tree::{
    activate_action_at, active_modal_path, cancel_action_path, default_action_path, dispatch_event,
    dispatch_event_broadcast, dispatch_event_dyn, dispatch_unconsumed_key, global_overlay_hit_path,
    hit_test_subtree, mark_subtree_dirty,
};
pub(crate) use tree_inspector::inspector_node_on_screen;
#[cfg(feature = "reflect")]
pub use tree_inspector::{apply_inspector_edit, reflect_fields, InspectorEdit};
pub use tree_inspector::{
    apply_widget_base_edit, collect_inspector_nodes, current_mouse_world, current_viewport,
    debug_draw_report, find_widget_by_id, find_widget_by_id_mut, find_widget_by_type,
    find_widget_screen_rect, find_widget_visible_rect, set_current_mouse_world,
    set_current_viewport, walk_path, walk_path_mut, InspectorNode, InspectorOverlay,
    WidgetBaseEdit, WidgetBaseField,
};
