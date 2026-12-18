//! `agg-gui-node-editor` — a reusable, model-agnostic node-graph editor
//! widget for [`agg-gui`](agg_gui).
//!
//! # Overview
//!
//! Drop a [`NodeEditor`] into your widget tree and point it at an
//! implementation of [`NodeGraphModel`]. The widget handles the canvas
//! UX (pan, zoom, drag-to-connect, right-click menu, keyboard delete,
//! property drags); the host owns the underlying graph and decides how
//! mutations propagate.
//!
//! ```ignore
//! use std::sync::{Arc, Mutex};
//! use agg_gui_node_editor::{NodeEditor, NodeGraphModel, SharedModel};
//!
//! struct MyModel { /* ... */ }
//! impl NodeGraphModel for MyModel { /* ... */ }
//!
//! let model: SharedModel =
//!     Arc::new(Mutex::new(MyModel { /* ... */ }));
//! let editor = NodeEditor::new(model);
//! ```
//!
//! # Architecture
//!
//! - [`NodeGraphModel`] — the trait the widget reads/writes through.
//! - [`NodeView`], [`NoodleView`], [`NodeTypeView`], [`PropertyView`] —
//!   owned data the model returns from snapshot calls. The widget
//!   never holds a long-lived borrow into the host graph.
//! - [`NodeEditor`] — the widget itself. Implements `agg_gui::Widget`.
//! - [`arrange()`] — automatic layout of a graph into tidy columns;
//!   [`NodeEditor::arrange_plan`] plans it for the live graph and returns
//!   the moves for the host to apply.
//! - [`CanvasPalette`] — theme-driven colour bundle (auto-rebuilt
//!   from `ctx.visuals()` per paint, or set manually with
//!   [`NodeEditor::set_palette`]).
//!
//! See [`crate::model`] for the trait + view types and [`crate::widget`]
//! for the widget implementation.

pub mod arrange;
pub mod connection;
#[cfg(test)]
mod connection_tests;
pub mod draw;
pub mod draw_error;
pub mod draw_immediate;
#[cfg(test)]
mod draw_tests;
pub mod model;
mod palette;
pub mod socket_style;
#[cfg(test)]
mod socket_style_tests;
#[cfg(test)]
mod test_recorder;
pub mod widget;

pub use arrange::{arrange, ArrangeEdge, ArrangeNode, ArrangeOptions, ArrangeRole};
pub use connection::SocketRef;
pub use draw::{CanvasPalette, SocketSide};
pub use draw_immediate::draw_node;
pub use model::{
    BadgeSeverity, EditorHint, NodeContextPress, NodeGraphModel, NodeId, NodeTypeView, NodeView,
    NoodleResult, NoodleView, PropertyValue, PropertyView, SocketTypeId, SocketView,
};
pub use socket_style::{NoodleStyle, SocketShape};
pub use widget::{
    AddMenuRequest, CardShadow, HostedCard, HostedNodeBody, InteractionMode, NodeBodyFactory,
    NodeEditor, NodeEditorCommand, NodeEditorHandle, PaletteFn, SharedModel, SocketAnchor,
    SocketAnchorFn, ViewAnchor, MIN_HOSTED_CARD_WIDTH, ZOOM_SETTLE,
};
