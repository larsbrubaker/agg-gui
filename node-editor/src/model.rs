//! `NodeGraphModel` trait — the abstraction the [`crate::NodeEditor`] widget
//! reads/writes to drive any host application's node graph.
//!
//! The widget never talks to a concrete graph type; it always goes through
//! this trait. That means a host can plug in any backing store — its own
//! graph type, a `petgraph` `DiGraph`, a `serde_json`
//! `Value`, anything — by implementing this trait.
//!
//! # Snapshot model
//!
//! `nodes()` and `noodles()` return owned `Vec`s, read on layout, on events and
//! on a paint (one whose canvas content is unchanged reuses its last read).
//! That trades a few allocations per read for *zero* borrow-vs-mutate
//! complexity in the widget. With typical graph sizes (low hundreds of nodes / edges)
//! this is well under the 10 ms frame budget agg-gui targets — measured
//! on a representative AtomArtist scene the snapshot cost is < 50 µs.
//!
//! # Property editing
//!
//! Inline canvas editing covers `Number` (drag), `Bool` (toggle),
//! `Color` (swatch → popup picker), and `Text` (single-line text
//! editor). Anything else round-trips through [`PropertyValue::Other`]
//! and is displayed but not directly editable in the canvas — hosts
//! surface richer editors elsewhere (typically an inspector pane).

use agg_gui::{Color, MenuEntry};

use crate::widget::NodeEditorCommand;

/// Opaque node identifier — host-owned. The widget never inspects the
/// numeric value, only compares it for equality and uses it to fetch
/// node descriptors from the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId(pub u64);

/// The right press that opened a node's context menu, handed to
/// [`NodeGraphModel::node_context_menu_at`] and
/// [`NodeGraphModel::on_node_context_action_at`].
///
/// `#[non_exhaustive]`: the editor builds it and hosts only read it, so
/// more about the press can be added without breaking them.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct NodeContextPress {
    /// The press in canvas space (the space of
    /// [`NodeGraphModel::add_menu`]'s `canvas_pos` and node positions).
    pub canvas_pos: [f64; 2],
    /// The [`agg_gui::Widget::id`]s of the hosted card body's widgets under
    /// the press, innermost first, the body widget itself last. Widgets
    /// without an id (no [`agg_gui::Widget::with_name`]) are left out. Empty
    /// when the press is not on a hosted body: on the card's title bar, on
    /// a simplified card, or on a body widget with no id under it.
    pub widget_ids: Vec<String>,
}

/// Opaque socket-type identifier — host-owned. The widget uses
/// equality to determine connection compatibility (an output of type X
/// can only connect to an input of type X) and routes the id through
/// [`NodeGraphModel::socket_color`] to pick the connection's render
/// colour.  Hosts that want richer compatibility rules (subtyping,
/// implicit conversions) can override [`NodeGraphModel::sockets_compatible`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SocketTypeId(pub u32);

/// Inline-editable property value. Anything richer (Color, Geometry,
/// Path, Matrix) shows in the row but isn't drag-edited in the canvas.
#[derive(Clone, Debug)]
pub enum PropertyValue {
    Number(f64),
    Bool(bool),
    /// A 4-component RGBA color, components in 0..=1. The canvas paints
    /// a swatch; richer pickers live in host-side panels.
    Color([f32; 4]),
    /// An inline-editable single-line string. The canvas paints the
    /// text in a pill and opens a floating single-line text editor on
    /// click (mirroring how `Color` opens the colour-wheel popup).
    /// Hosts map their editable-string fields here; read-only or
    /// multi-line strings stay in [`PropertyValue::Other`].
    Text(String),
    /// Anything not covered by the above variants. The host provides a
    /// short display string so the canvas can render the row's value
    /// area; clicking does nothing (hosts route richer editing
    /// elsewhere — typically an inspector pane).
    Other {
        /// Short display string (≤ 24 chars typical) — what to show in
        /// the property row.
        display: String,
    },
}

impl PropertyValue {
    /// True when the value can be edited directly on the canvas (drag,
    /// toggle, text entry). `Text` opens a single-line text editor on
    /// click. Color / Matrix / Path / Geometry round-trip through
    /// richer host-side (popup / panel) editors.
    pub fn is_editable_inline(&self) -> bool {
        matches!(self, Self::Number(_) | Self::Bool(_) | Self::Text(_))
    }
}

/// Description of one socket (input or output) on a node.
#[derive(Clone, Debug)]
pub struct SocketView {
    /// Stable name — must round-trip through `try_add_noodle` /
    /// `remove_noodle`.  Typically a `&'static str` interned by the
    /// host's node-type registry.
    pub name: String,
    /// Type id used for connection-compatibility checks + render
    /// colour. Hosts that don't care about typed connections can
    /// always return `SocketTypeId(0)`.
    pub socket_type: SocketTypeId,
    /// Optional display label — falls back to `name` when `None`.
    pub display_label: Option<String>,
}

impl SocketView {
    /// Convenience: the label to show in the row — `display_label` if
    /// set, otherwise `name`.
    pub fn label(&self) -> &str {
        self.display_label.as_deref().unwrap_or(&self.name)
    }
}

/// Editor hint — surfaces the host's choice of rich editor for a
/// property when the canvas's inline editor isn't enough.  Hosts forward
/// their schema-side hint (e.g. AtomArtist's
/// `atomartist_lib::registry::EditorKind`) into this enum so the canvas
/// can decide to open a richer popup on a row click.  Variants are
/// intentionally narrow — only the cases the canvas itself can act on
/// (open a colour-wheel popup, etc.) appear here; everything else uses
/// the canvas's default behaviour for the row's `PropertyValue`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorHint {
    /// Open the agg-gui `ColorWheelPicker` popup on click.  Applies to
    /// `PropertyValue::Color` rows only.
    Color,
}

/// One inline-editable property row on a node.
#[derive(Clone, Debug)]
pub struct PropertyView {
    pub name: String,
    /// Optional display label — falls back to `name` when `None`.
    pub display_label: Option<String>,
    pub current: PropertyValue,
    /// Numeric range — the canvas clamps drag deltas to `[min, max]`
    /// when editing. Ignored for non-numeric properties.
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// When `Some(socket_name)`, the property is rendered inline on
    /// that input socket's row instead of getting its own row, and the
    /// editor disappears once the socket is connected. Mirrors
    /// NodeDesigner's per-input fallback editor.
    pub bound_input: Option<String>,
    /// Optional host hint telling the canvas to use a richer popup
    /// editor (e.g. a colour wheel) instead of the default inline
    /// behaviour.  Hosts forward their schema's editor metadata here.
    pub editor: Option<EditorHint>,
    /// Full schema-side editor description — used by the per-kind row
    /// renderers (`paint_row` in agg-gui). When `None` the canvas
    /// falls back to its default text/value pill paint. Hosts
    /// declaring a `EditorKind::Slider` here get a slider row, etc.
    pub editor_kind: Option<agg_gui::widgets::EditorKind>,
}

impl PropertyView {
    /// Convenience: the label to show in the row — `display_label` if
    /// set, otherwise `name`.
    pub fn label(&self) -> &str {
        self.display_label.as_deref().unwrap_or(&self.name)
    }
}

/// Snapshot of a node — what the widget needs for one paint frame.
#[derive(Clone, Debug)]
pub struct NodeView {
    pub id: NodeId,
    /// Stable type identifier — used as the action id when the user
    /// picks "Add this node" from the right-click popup.
    pub type_id: String,
    /// Display name shown in the node header.
    pub display_name: String,
    /// Category — drives the title-bar colour via
    /// [`NodeGraphModel::category_color`].
    pub category: String,
    /// Top-left corner in canvas-space (Y-up — the canvas is Y-up like
    /// the rest of agg-gui).
    pub position: [f64; 2],
    pub inputs: Vec<SocketView>,
    pub outputs: Vec<SocketView>,
    pub properties: Vec<PropertyView>,
    /// Why this node has no valid output right now — `None` when the
    /// node is healthy.
    ///
    /// Hosts whose evaluation can *refuse* a node (a CAD boolean handed
    /// a non-solid operand, a shader node with a type mismatch) put the
    /// node's own message here and the canvas paints an error badge on
    /// the title bar. The canvas has no tooltip path to nodes, so the
    /// text itself is the host's to surface (a status bar, an inspector
    /// pane); the badge answers "*which* node".
    pub error: Option<String>,
    /// Why this node's output is *degraded* — `None` when the node has
    /// nothing to warn about.
    ///
    /// A warning differs from [`error`](Self::error) in that the node
    /// still produced usable output (a CAD boolean that skipped one
    /// refused operand and unioned the rest). It paints the same badge
    /// shape in the palette's warning colour, so a permanently degraded
    /// node stays distinguishable from a clean one long after a
    /// transient status-bar message has scrolled away.
    ///
    /// When both are set the error wins the badge — the louder state is
    /// the one the user has to act on, and only one badge fits on the
    /// title bar. See [`NodeView::badge`].
    pub warning: Option<String>,
}

/// How serious a node's badge is.
///
/// [`badge_of`] is *the* place the winner between an error and a warning
/// is decided — don't re-derive that with `max` here, or the canvas and
/// its host can disagree about which badge a node wears. The `Ord`
/// derive exists so severities can be sorted or keyed, not to define the
/// tie-break.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BadgeSeverity {
    /// The node produced usable but degraded output.
    Warning,
    /// The node produced nothing.
    Error,
}

impl NodeView {
    /// The one badge this node wears, if any — error beats warning.
    pub fn badge(&self) -> Option<(BadgeSeverity, &str)> {
        badge_of(self.error.as_deref(), self.warning.as_deref())
    }
}

/// Shared error-beats-warning rule, so [`NodeView`] and the layout /
/// widget types that carry the same pair can never disagree.
pub fn badge_of<'a>(
    error: Option<&'a str>,
    warning: Option<&'a str>,
) -> Option<(BadgeSeverity, &'a str)> {
    match (error, warning) {
        (Some(e), _) => Some((BadgeSeverity::Error, e)),
        (None, Some(w)) => Some((BadgeSeverity::Warning, w)),
        (None, None) => None,
    }
}

/// Snapshot of one edge.
#[derive(Clone, Debug)]
pub struct NoodleView {
    pub from_node: NodeId,
    pub from_socket: String,
    pub to_node: NodeId,
    pub to_socket: String,
}

/// Description of one node type — feeds the right-click "Add Node"
/// popup. Grouped by category; the canvas builds a submenu per
/// category and one item per type.
#[derive(Clone, Debug)]
pub struct NodeTypeView {
    pub type_id: String,
    pub display_name: String,
    pub category: String,
}

/// Outcome of an attempted noodle connection.
///
/// Replacing the noodle already in a single input, or appending to a
/// multi-input ([`NodeGraphModel::socket_multi_input`]), is the host's
/// call inside [`NodeGraphModel::try_add_noodle`]; the editor only asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoodleResult {
    /// Noodle was added cleanly.
    Connected,
    /// The target input was already connected; the host removed the
    /// existing noodle and added the new one (hosts that don't allow
    /// multi-input or want different replacement semantics return
    /// `Rejected` and let the user disconnect manually).
    Replaced,
    /// Noodle was rejected — incompatible socket types, would create a
    /// cycle, or any other host-defined reason.
    Rejected,
}

/// The trait the [`crate::NodeEditor`] widget drives. Hosts implement
/// this against their own graph store.
///
/// All `&self` methods may be called multiple times per frame (paint
/// snapshot + hit-tests). Keep them cheap; if the underlying store is
/// expensive to read, cache snapshots with a "dirty" flag the host
/// flips on mutation.
pub trait NodeGraphModel {
    // ── Read snapshots ──────────────────────────────────────────────────

    /// Snapshot every node visible in the canvas — used for layout,
    /// hit-testing, and paint.
    fn nodes(&self) -> Vec<NodeView>;

    /// Snapshot every edge between visible nodes — used for paint.
    fn noodles(&self) -> Vec<NoodleView>;

    /// Right-click "Add Node" menu source — categories with the types
    /// that belong to each. Order is preserved in the menu.
    fn node_types_by_category(&self) -> Vec<(String, Vec<NodeTypeView>)>;

    /// "Primary selected" node id sourced *from outside the widget* —
    /// e.g. the host has another widget (a 3-D viewport, an inspector
    /// pane) that writes a selection that the canvas should also
    /// highlight.  The canvas reads this on every paint and OR's it
    /// with its own multi-select set.  Default returns `None`.
    fn primary_selection(&self) -> Option<NodeId> {
        None
    }

    // ── Visual mapping ──────────────────────────────────────────────────

    /// Connection / socket colour for a given socket type id. Default
    /// returns a neutral grey so hosts that don't care about typed
    /// sockets get a sensible fallback.
    fn socket_color(&self, _ty: SocketTypeId) -> Color {
        Color::rgba(0.55, 0.58, 0.66, 1.0)
    }

    /// Title-bar colour for nodes in `category`. Default returns the
    /// theme accent so an undecorated category still reads as a node.
    fn category_color(&self, _category: &str, fallback: Color) -> Color {
        fallback
    }

    /// Whether an output of `out_ty` can connect to an input of
    /// `in_ty`. Default: equality. Override for subtyping / coercion.
    fn sockets_compatible(&self, out_ty: SocketTypeId, in_ty: SocketTypeId) -> bool {
        out_ty == in_ty
    }

    // ── Socket and noodle presentation (see `crate::socket_style`) ──────

    /// How `socket` on `node` is drawn. Default: a circle. MatterCAD
    /// answers a bar for a single value, a diamond for a field output and
    /// a diamond with a dot for a field input.
    fn socket_shape(
        &self,
        _node: NodeId,
        _side: crate::draw::SocketSide,
        _socket: &str,
        _ty: SocketTypeId,
    ) -> crate::socket_style::SocketShape {
        crate::socket_style::SocketShape::Circle
    }

    /// Whether `socket` on `node` is drawn. A hidden socket is neither
    /// drawn nor hit-tested (no hover, no drag from it, no drop onto it),
    /// but a noodle already wired to it still draws to its laid-out place.
    /// MatterCAD hides the unwired socket of a hidden row; a wired one it
    /// keeps visible in a strip at the card bottom, which is the host's
    /// anchor choice (`HostedNodeBody::with_socket_anchor`). Default: `true`.
    fn socket_visible(&self, _node: NodeId, _side: crate::draw::SocketSide, _socket: &str) -> bool {
        true
    }

    /// Whether input `socket` on `node` takes several noodles. A
    /// multi-input with more than one noodle is drawn as a pill along the
    /// node's edge, each noodle landing at its own point in the order
    /// [`Self::noodles`] lists them (the first highest). Default: `false`.
    fn socket_multi_input(&self, _node: NodeId, _socket: &str) -> bool {
        false
    }

    /// Whether `noodle` is drawn dashed (8 on, 8 off). MatterCAD dashes a
    /// noodle into a field input. Default: `false`.
    fn noodle_dashed(&self, _noodle: &NoodleView) -> bool {
        false
    }

    /// The colour of `noodle`, overriding its source socket's
    /// [`Self::socket_color`] (MatterCAD: an "any" input draws as the type
    /// that flows into it). Default: `None`, the source socket's colour.
    fn noodle_color(&self, _noodle: &NoodleView) -> Option<Color> {
        None
    }

    /// The text named beside a hovered socket when the editor has
    /// `with_socket_hover(true)`; `None` (the default) rings the socket
    /// without a label. MatterCAD shows "Name (type)".
    fn socket_hover_text(
        &self,
        _node: NodeId,
        _side: crate::draw::SocketSide,
        _socket: &str,
    ) -> Option<String> {
        None
    }

    // ── Connection semantics (see `crate::connection`) ──────────────────

    /// Whether a noodle dragged from `from` (the end that stays put) may be
    /// dropped on `to`, asked on every pointer move of the drag and at the
    /// drop. `Ok` rings `to` and snaps the noodle to it; `Err(reason)`
    /// refuses it, and a non-empty reason is shown beside the pointer
    /// ("That would make a loop"). Either end may be the input: a drag
    /// backwards from an empty input has `from` on the input side. Not
    /// asked for the socket the drag started on, nor for a picked-up
    /// noodle's own place (putting it back is always allowed).
    ///
    /// Default: [`crate::connection::default_can_connect`] — an output to
    /// an input on another node with [`Self::sockets_compatible`] types,
    /// refusing silently.
    fn can_connect(
        &self,
        from: &crate::connection::SocketRef,
        to: &crate::connection::SocketRef,
    ) -> Result<(), String> {
        crate::connection::default_can_connect(self, from, to)
    }

    /// The socket of `node` a noodle dragged from `from` connects to when it
    /// is dropped on the card's body rather than on a socket. `candidates`
    /// are the card's sockets that accept it ([`Self::can_connect`]), in
    /// card order; an answer not among them is ignored. Default `None`: a
    /// drop on a body connects nothing. MatterCAD answers
    /// [`crate::connection::node_designer_auto_pick`].
    fn auto_pick_socket(
        &self,
        _node: NodeId,
        _from: &crate::connection::SocketRef,
        _candidates: &[crate::connection::SocketRef],
    ) -> Option<String> {
        None
    }

    // ── Mutation ────────────────────────────────────────────────────────

    /// A card drag, a hosted card's edge resize or a numeric row's scrub
    /// begins: called once at the press that starts it, before any live
    /// write ([`Self::set_node_position`], [`Self::set_node_width`],
    /// [`Self::set_node_height`], [`Self::set_property`]), so a host can
    /// note its own state as it was. A press that turns out to be a click
    /// (released without moving) is still a drag that wrote nothing: it
    /// gets this call and then [`Self::on_drag_ended`]; the second press
    /// of a title-bar double-click starts no drag and gets neither.
    ///
    /// Every call is answered by exactly one of [`Self::on_drag_ended`] or
    /// [`Self::on_drag_cancelled`]. Called with the model locked: don't
    /// re-lock the same model `Arc`.
    fn on_drag_started(&mut self) {}

    /// The drag [`Self::on_drag_started`] announced ended where it is,
    /// keeping what it wrote live: the button came up, another press came,
    /// or the pointer capture was lost, the window deactivated or the
    /// interaction mode switched. Called after the drag's last live write.
    /// Called with the model locked: don't re-lock the same model `Arc`.
    fn on_drag_ended(&mut self) {}

    /// Escape cancelled the drag [`Self::on_drag_started`] announced.
    /// Called once, after the editor's restore writes (the calls the
    /// mutation methods below describe), and nothing follows until the
    /// next press: a host that keeps its own exact state from
    /// `on_drag_started` restores it here. Called with the model locked:
    /// don't re-lock the same model `Arc`.
    fn on_drag_cancelled(&mut self) {}

    /// Move a node. `pos` is canvas-space top-left.
    ///
    /// A card drag calls this live, on every pointer move, for each card
    /// it carries, between [`Self::on_drag_started`] and the call that
    /// ends it. [`Self::on_drag_ended`] follows its last write: the last
    /// position written is where the card stays. Escape during the drag
    /// cancels it: the editor writes each card that moved back to the
    /// position it had at the press (one more call per card, none for a
    /// card still there), then calls [`Self::on_drag_cancelled`], and
    /// nothing more until the next press, so a cancelled drag leaves every
    /// card where it was before the press.
    fn set_node_position(&mut self, id: NodeId, pos: [f64; 2]);

    /// Insert a node of `type_id` at canvas-space `pos`.  Returns the
    /// new node's id, or `None` if the host rejected the insertion.
    fn add_node(&mut self, type_id: &str, pos: [f64; 2]) -> Option<NodeId>;

    /// Remove a node and any edges incident to it.
    fn remove_node(&mut self, id: NodeId);

    /// Remove several nodes as one logical operation (a multi-node
    /// delete). The default forwards to [`Self::remove_node`] per id;
    /// hosts with an undo stack should override this to record the
    /// whole group as a single undo step.
    fn remove_nodes(&mut self, ids: &[NodeId]) {
        for &id in ids {
            self.remove_node(id);
        }
    }

    /// Try to add an edge. The widget calls this on connection-drag
    /// release; it's responsible for socket-direction inference (the
    /// caller passes producer-first / consumer-second).
    fn try_add_noodle(
        &mut self,
        from_node: NodeId,
        from_socket: &str,
        to_node: NodeId,
        to_socket: &str,
    ) -> NoodleResult;

    /// Remove the noodle whose endpoints match exactly. Used by the
    /// disconnect-by-drag flow: the user clicks a connected input
    /// socket and drags away — the widget pops the existing noodle
    /// off and starts a re-attach drag from the source side.
    /// Returns `true` if a matching noodle was found + removed.
    fn remove_noodle(
        &mut self,
        from_node: NodeId,
        from_socket: &str,
        to_node: NodeId,
        to_socket: &str,
    ) -> bool;

    /// Move a noodle the user picked up off its input: to `to`, or, with
    /// `None`, nowhere (it was dropped on empty canvas, which deletes it).
    /// Called once per drop by an editor with
    /// [`crate::NodeEditor::with_deferred_noodle_pickup`], so a host with an
    /// undo stack records one step; not called when the noodle is put back
    /// where it was or dropped where nothing accepts it. Default: remove it
    /// with [`Self::remove_noodle`], then add `to` with
    /// [`Self::try_add_noodle`].
    fn move_noodle(&mut self, picked_up: &NoodleView, to: Option<&NoodleView>) {
        self.remove_noodle(
            picked_up.from_node,
            &picked_up.from_socket,
            picked_up.to_node,
            &picked_up.to_socket,
        );
        if let Some(n) = to {
            let _ = self.try_add_noodle(n.from_node, &n.from_socket, n.to_node, &n.to_socket);
        }
    }

    /// Update a property value: called with `Number`, `Bool`, `Color` and
    /// `Text` values (an enum row writes its variant as `Text`), never `Other`.
    ///
    /// A numeric row's scrub calls this live, on every pointer move.
    /// Escape during the scrub cancels it with one more call carrying the
    /// value at the press, then [`Self::on_drag_cancelled`], and nothing
    /// more until the next press; Escape on a press whose scrub has
    /// written nothing yet writes nothing. A scrub that ends any other way
    /// is followed by [`Self::on_drag_ended`].
    fn set_property(&mut self, id: NodeId, name: &str, value: PropertyValue);

    // ── Notification hooks ──────────────────────────────────────────────

    /// Called once per scroll-zoom event with the new zoom level.  Hosts
    /// that surface zoom in a status bar (typical) read it from here;
    /// hosts that don't care default to a no-op.
    fn on_canvas_zoom_changed(&mut self, _zoom: f64) {}

    /// Called whenever the canvas pan offset changes — the middle /
    /// space drag that slides the canvas, and the offset shift a
    /// cursor-anchored zoom applies.  `pan` is the editor-local
    /// translation applied to canvas space, i.e. the `offset` half of
    /// `local = canvas * zoom + offset`.
    ///
    /// Hosts that need to map a pointer position *outside* the editor
    /// (a palette / library panel dragging an item onto the canvas)
    /// into canvas space need the pair `(pan, zoom)`; this is the pan
    /// half, mirroring [`NodeGraphModel::on_canvas_zoom_changed`].  Hosts that
    /// don't care default to a no-op.
    fn on_canvas_pan_changed(&mut self, _pan: [f64; 2]) {}

    /// Called when the user changes the primary selected node — the
    /// last-clicked node, or `None` after a click on empty canvas.
    /// Hosts use this to drive companion UI (3-D viewport outline,
    /// inspector pane) without polling.
    fn on_primary_selection_changed(&mut self, _id: Option<NodeId>) {}

    /// Called when the user double-clicks a node.  Return `true` if the
    /// model handled the activation (e.g. it navigated into a subgraph
    /// / drilled into a component), in which case the widget suppresses
    /// its default double-click behaviour (the collapse toggle).  Return
    /// `false` — the default — to let the widget fall through to its
    /// built-in collapse toggle.
    ///
    /// Hosts that want double-click-to-drill-in (AtomArtist's
    /// component navigation) override this; hosts that don't get the
    /// unchanged collapse behaviour for free.
    ///
    /// Caution: the widget holds this model's mutex for the duration of
    /// the callback, so the implementation must **not** re-lock the same
    /// model `Arc` — the mutex is non-reentrant and would deadlock.
    fn on_node_activated(&mut self, _node: NodeId) -> bool {
        false
    }

    // ── Context menu and keyboard ───────────────────────────────────────

    /// The right-click menu of `node`. `None` — the default — keeps the
    /// editor's built-in menu ("Delete", then the Add Node submenus).
    /// `Some(entries)` replaces it; an empty list opens no menu at all
    /// (the right-click still selects the node). Each item's `action`
    /// string is handed back to [`Self::on_node_context_action`]; hosts
    /// whose automation finds menu rows by name (MatterCAD's
    /// `"Delete Node Menu Item"`) use that name as the action. The
    /// right-clicked node is selected before this is asked. The editor asks
    /// through [`Self::node_context_menu_at`], whose default lands here;
    /// override that one instead to see where the press landed.
    ///
    /// Called with the model locked: don't re-lock the same model `Arc`.
    fn node_context_menu(&self, _node: NodeId) -> Option<Vec<MenuEntry>> {
        None
    }

    /// [`Self::node_context_menu`] with the press that opened the menu:
    /// where it landed and which of the hosted card body's widgets are
    /// under it ([`NodeContextPress`]), so a host can offer items for the
    /// row the user right-clicked (MatterCAD's "Add On-Screen Handle" for a
    /// parameter row). The editor calls this one; the default answers
    /// [`Self::node_context_menu`], so a host that doesn't care about the
    /// press overrides only that.
    ///
    /// Called with the model locked: don't re-lock the same model `Arc`.
    fn node_context_menu_at(
        &self,
        node: NodeId,
        _press: &NodeContextPress,
    ) -> Option<Vec<MenuEntry>> {
        self.node_context_menu(node)
    }

    /// The user chose the item with `action` from the menu
    /// [`Self::node_context_menu`] supplied for `node`. Return a command
    /// for the editor to apply once the model lock is released — e.g.
    /// [`NodeEditorCommand::DeleteSelection`] for a "Delete Node" item
    /// (the right-clicked node is selected), so the deletion takes the
    /// editor's own path — or `None` when the host did all the work.
    ///
    /// Called with the model locked: don't re-lock the same model `Arc`.
    fn on_node_context_action(
        &mut self,
        _node: NodeId,
        _action: &str,
    ) -> Option<NodeEditorCommand> {
        None
    }

    /// [`Self::on_node_context_action`] with the press that opened the
    /// menu (the one [`Self::node_context_menu_at`] was asked with). The
    /// editor calls this one; the default answers
    /// [`Self::on_node_context_action`].
    ///
    /// Called with the model locked: don't re-lock the same model `Arc`.
    fn on_node_context_action_at(
        &mut self,
        node: NodeId,
        action: &str,
        _press: &NodeContextPress,
    ) -> Option<NodeEditorCommand> {
        self.on_node_context_action(node, action)
    }

    /// Whether the editor's own Delete / Backspace handling may delete the
    /// selected nodes right now. Default `true`. A host returns `false`
    /// when the key belongs elsewhere — MatterCAD's editor loses focus
    /// when the user's last press was outside it, and Delete then goes to
    /// the design — and the editor leaves the key unconsumed.
    fn can_delete_from_keyboard(&self) -> bool {
        true
    }

    /// The add menu opened by Shift+A or a right-click on empty canvas at
    /// `canvas_pos` (the pointer in canvas space). `None` — the default —
    /// keeps the built-in category submenus of
    /// [`Self::node_types_by_category`]; `Some(entries)` replaces them, an
    /// empty list opening nothing. Each item's `action` goes back to
    /// [`Self::on_add_menu_action`]. A host whose menu is a widget (a
    /// search box over a list) uses `NodeEditor::with_add_menu` instead,
    /// which takes precedence.
    ///
    /// Called with the model locked: don't re-lock the same model `Arc`.
    fn add_menu(&self, _canvas_pos: [f64; 2]) -> Option<Vec<MenuEntry>> {
        None
    }

    /// The user chose the item with `action` from [`Self::add_menu`]'s
    /// entries for a menu opened at `canvas_pos`. Return a command for the
    /// editor to apply once the model lock is released, or `None`.
    ///
    /// Called with the model locked: don't re-lock the same model `Arc`.
    fn on_add_menu_action(
        &mut self,
        _action: &str,
        _canvas_pos: [f64; 2],
    ) -> Option<NodeEditorCommand> {
        None
    }

    /// Escape reached the editor with no menu of its own open (an open add
    /// or context menu closes first) and no drag in flight: Escape during a
    /// noodle drag, rubber band, card drag, card resize or value scrub
    /// cancels that instead and is not offered here. Return `true` when the host acted on
    /// it — MatterCAD steps back out of a nested graph — so the key is
    /// consumed; the default `false` leaves it unconsumed for the window.
    ///
    /// Called with the model locked: don't re-lock the same model `Arc`.
    fn on_escape(&mut self) -> bool {
        false
    }

    /// Where node `id` belongs when the graph is arranged
    /// ([`crate::NodeEditor::arrange_plan`]): graph inputs in the first
    /// column, outputs in the last. Default [`crate::ArrangeRole::Normal`],
    /// placed by its connections alone.
    fn arrange_role(&self, _id: NodeId) -> crate::arrange::ArrangeRole {
        crate::arrange::ArrangeRole::Normal
    }

    // ── Hosted cards (see `NodeEditor::with_body_factory`) ──────────────
    //
    // Read only when the editor has a body factory; hosts without one can
    // ignore all four.

    /// Version of the hosted card bodies. The editor builds a node's body
    /// once and keeps it (with its focus and any edit in progress) until
    /// this value changes, then rebuilds every body. Bump it when what the
    /// bodies show changes shape (a setting appears or disappears); plain
    /// value changes belong to the body widgets themselves.
    fn body_epoch(&self) -> u64 {
        0
    }

    /// Width of the node's hosted card in canvas units; `None` uses the
    /// default [`crate::draw::NODE_WIDTH`].
    fn node_width(&self, _id: NodeId) -> Option<f64> {
        None
    }

    /// The user dragged the hosted card's right edge to `width`. Hosts
    /// store it and answer it from [`Self::node_width`].
    ///
    /// Called live on every pointer move of the drag. Escape during it
    /// cancels it with one more call carrying the width at the press
    /// ([`crate::draw::NODE_WIDTH`] when [`Self::node_width`] answered
    /// `None`), unless the pointer never moved, then
    /// [`Self::on_drag_cancelled`]; nothing follows until the next press.
    /// A resize that ends any other way is followed by
    /// [`Self::on_drag_ended`].
    fn set_node_width(&mut self, _id: NodeId, _width: f64) {}

    /// Opt-in vertical resizing of a hosted card: `Some(min_height)` gives
    /// the card top and bottom edge handles (beside the right edge every
    /// hosted card has), never sizing it below `min_height` canvas units.
    /// For a card whose height is the host's to keep rather than fitted to
    /// its content (MatterCAD's Output node window); `None`, the default,
    /// keeps the card's height its body's measured height.
    fn node_vertical_resize(&self, _id: NodeId) -> Option<f64> {
        None
    }

    /// The user dragged the top or bottom edge of a card that
    /// [`Self::node_vertical_resize`] opted in: its new `height` and the
    /// canvas y of its top edge (`top`, the new [`NodeView::position`]'s
    /// y). A bottom drag keeps `top`; a top drag keeps the bottom
    /// (`top - height`). Hosts store both, move the node to `top` and lay
    /// the body out at `height`: the card's height is still its body's
    /// measured height, reported through [`Self::on_node_measured`].
    ///
    /// Called live on every pointer move of the drag. Escape during it
    /// cancels it with one more call carrying the card's height and top
    /// at the press, unless the pointer never moved, then
    /// [`Self::on_drag_cancelled`]; nothing follows until the next press.
    /// A resize that ends any other way is followed by
    /// [`Self::on_drag_ended`].
    fn set_node_height(&mut self, _id: NodeId, _height: f64, _top: f64) {}

    /// The hosted card's height, measured from its body, changed to
    /// `height` canvas units. The card grows downward from its top-left
    /// [`NodeView::position`], so a host that keeps the top fixed needs
    /// nothing more; a host that saves card sizes stores it here.
    ///
    /// Called from the editor's `layout()` with the model locked: don't
    /// re-lock the same model `Arc` here.
    fn on_node_measured(&mut self, _id: NodeId, _height: f64) {}
}
