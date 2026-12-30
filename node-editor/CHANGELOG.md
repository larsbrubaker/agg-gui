# Changelog

All notable changes to `agg-gui-node-editor` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Because the crate is pre-1.0, breaking changes are released in `0.MINOR.0` bumps.

## [0.0.14] - 2026-12-30

### Changed

- Requires agg-gui 0.11.

## [0.0.13] - 2026-12-26

### Added

- Screen readers can read the editor's right-click menus and choose from them. Moving through one
  from the keyboard is not announced, because the editor never has the focus.
- Pointing at a card's `!` badge shows why it is there: the node's `error`, or its `warning`, as the
  badge's tooltip, on hosted cards and on the editor's own nodes. Hosts need no change.

### Changed

- Requires agg-gui 0.10.
- A rubber-band drag and a socket hover lay out no card: their frames are laid out like a pan's.
  A band's step draws again only the hosted cards whose selection ring it changes, and tests the
  cards from the canvas paint's last read of the model; a move still inside the click slop asks for
  no frame. On a graph of about 115 hosted cards a band frame drops from about 37 ms to about 9 ms.
  Hosts need no change.

### Fixed

- Another thread's theme change no longer rebuilds every card of an editor on this thread. The
  visuals are per thread, so the canvas fingerprint hashes `current_thread_visuals_epoch`: a second
  window's UI thread, or a parallel test's, installing its theme left this editor's frames doing a
  full rebuild of the cards they did not need.

## [0.0.12] - 2026-12-18

### Added

- A host's node context menu can tell which row of a hosted card the user right-clicked.
  `NodeGraphModel::node_context_menu_at(&self, node, &NodeContextPress)` and
  `NodeGraphModel::on_node_context_action_at(&mut self, node, action, &NodeContextPress)` get the
  press that opened the menu: its `canvas_pos` and the `widget_ids` (`Widget::id`, set with
  `with_name`) of the hosted body's widgets under it, innermost first, the body last; empty on the
  title bar or on a socket drawn over a row. `NodeContextPress` is `#[non_exhaustive]`: hosts
  read it, the editor builds it. The editor calls these; their defaults answer `node_context_menu` and
  `on_node_context_action`, so existing hosts need no change. `NodeContextPress` is exported from
  the crate root.

## [0.0.11] - 2026-12-12

### Changed

- **Breaking:** agg-gui-node-editor requires agg-gui 0.9.0 (it required 0.8.0). An app moves to
  agg-gui 0.9.0 with it; agg-gui's 0.9.0 entry has the migration.

## [0.0.10]

### Changed

- **Breaking:** agg-gui-node-editor requires agg-gui 0.8.0 (it required 0.7.0). An app moves to
  agg-gui 0.8.0 with it.

## [0.0.9]

### Changed

- **Breaking:** agg-gui-node-editor requires agg-gui 0.7.0 (it required 0.6.0). An app moves to
  agg-gui 0.7.0 with it.

## [0.0.8] - 2026-11-27

### Fixed

- The crate's documentation builds with no broken links: the link to agg-gui resolves, links to
  private items are plain code, and `draw_error`'s links name the real `draw_node` and
  `NodeWidget` paths. No API or behaviour changes.
- The docs say when the editor reads `nodes()` and `noodles()` (on layout, on events and on a
  paint, a paint of unchanged content reusing its last read), and that a `SocketView`'s name
  round-trips through `try_add_noodle` and `remove_noodle`. The README says re-locking the
  model's `Arc` from a trait method deadlocks or panics.

## [0.0.7] - 2026-11-24

### Changed

- A selected hosted card's ring is 3 units wide (was 2) in the theme's accent, with a soft glow
  of the accent fading out over the 4 units beyond it, so the selection reads at a glance. The
  card's retained layer grows to hold the glow.
- **Breaking:** agg-gui-node-editor requires agg-gui 0.6.0 (it required 0.5.17), which builds on
  agg-rust 2.0.0. An app moves to agg-gui 0.6.0 with it.

### Fixed

- A press or move over the open right-click menu goes to the menu, never to a hosted card's
  widget drawn under it: choosing a row over a card's button no longer fires the button, and a
  row over a field no longer focuses the field. The editor claims the pointer over the menu.

## [0.0.6] - 2026-11-20

### Changed

- Escape cancels every drag in the editor, as it already cancelled a noodle drag and a rubber
  band. During a card drag every dragged card goes back exactly where it was at the press and
  the snap guides go; during a hosted card's edge resize the card goes back to its size and
  position at the press; during a numeric row's scrub the value goes back to the one at the
  press, and a NumberDrag press Escape ends before it scrubbed opens no inline editor. The rest
  of the gesture, until the button comes up, moves and writes nothing, and the host's
  `on_escape` is not called. A selection the press made stays.
- The host learns of the cancel through the same calls the drag made live: one more
  `set_node_position` per card that moved, `set_node_width` / `set_node_height` with the size at
  the press (none if the pointer never moved), or `set_property` with the value at the press.
  The contract is on each of those `NodeGraphModel` methods. A Slider row pressed and cancelled
  before it moved writes nothing.
- Another press during a card drag or value scrub (a second button, say) ends it where it is, as
  a release would.
- A press on a card's body beside an edge socket reaches the body's own widget at any zoom. A
  socket's hit area still grows as the graph is zoomed out (NodeDesigner style), but on the card
  a press, hover or `NodeEditor::socket_at` takes the socket only closer in than
  `draw::SOCKET_INNER_REACH` (8.5 units) from it; outside the card's edge the whole grown area stays the socket's. A
  hosted card's own claim and the editor's press test draw the same line. A noodle being dropped
  still lands anywhere in the grown area. Hosts keep pressable body widgets at least
  `SOCKET_INNER_REACH` in from an edge that carries sockets; one may start exactly there.

### Added

- `draw::SOCKET_INNER_REACH` (8.5): how far in from an edge socket a press on the card still
  takes the socket, covering the widest drawn socket (the outlined field diamond's point).
- `NodeGraphModel::on_drag_started`, `on_drag_ended` and `on_drag_cancelled` (default no-ops):
  a card drag, a hosted card's edge resize or a value scrub is announced at its press, before
  any live write, and answered exactly once: `on_drag_cancelled` after Escape's restore writes,
  or `on_drag_ended` after the drag's last live write (the release, another press, a lost
  pointer capture, a deactivated window or a mode switch). A click on a card's title bar or a
  numeric row is a drag that wrote nothing (started, then ended); the second press of a
  double-click starts no drag. A host that keeps its own exact state from `on_drag_started`
  restores it in `on_drag_cancelled`.

## [0.0.5] - 2026-11-20

### Fixed

- `NodeEditor::app_origin` and `app_to_canvas` are right for an editor inside a floating
  `Window` that was moved: a drop maps to the canvas point under the pointer, and the add menu
  and inline value editors handed to an `overlay_sink` open over the editor. The origin is
  recorded in the global-overlay pass every painted frame instead of in `paint`, which is
  skipped while the window's retained layer is only composited at its new place.

## [0.0.4] - 2026-11-19

### Changed

- Panning and zooming a graph of hosted cards no longer lays out, re-reads or repaints every card
  each frame. A frame whose only change is the editor's own view (a pan or zoom drag, the wheel,
  the fit tween) lays out only the view: the cards keep their bodies, measured geometry and
  cached layers (`view_frames.rs`). Each hosted card paints into a retained layer of its own, so a
  pan composites the cards at their new places; a zoom composites them stretched while it moves
  and rasterises them again, crisp, `ZOOM_SETTLE` (150 ms) after the zoom last changed
  (`hosted_card.rs`). The canvas's noodles paint from one model read per change of the canvas's
  content (`paint_cache.rs`), and a pan or zoom drag's moves take no snapshot of the model. Any
  other draw request in between makes the next layout a full one, which lays everything out and
  draws every card again, as before. On MatterCAD's Image Converter graph a pan frame went from
  about 160 ms to 14 ms and a wheel-zoom frame from about 175 ms to 15 ms.
- A pan or zoom drag's move and the wheel return `EventResult::ConsumedQuiet`: the editor asks for
  its own frame (`NodeEditor::request_view_draw`), so the dispatcher asks for no other.

## [0.0.3] - 2026-10-30

### Added

- `NodeEditor::show_nodes_readable(min_scale)` and
  `NodeEditor::request_readable_on_draw(min_scale)`: show a graph so its
  cards can be read. The whole graph is fitted as `center_nodes_in_view`
  fits it while that zoom stays at or above the host's `min_scale`;
  otherwise the view zooms to `min_scale` (snapped to 100 % within 5 %)
  and starts at the graph's top-left: its left edge at the margin, its top
  at the top margin when it is taller than the view, and centred along an
  axis it fits. The request form runs on the next layout that can, retried
  and cancelled as `request_center_on_draw` is. `center_nodes_in_view` and
  `request_center_on_draw` are unchanged.

## [0.0.2] - 2026-10-28

### Added

- Rubber-band selection: in the Select interaction mode a left drag from
  empty canvas (past the 3 px click slop) draws a selection rectangle and
  selects every card it touches, the cards showing their selection ring
  while it drags. Shift adds to the selection held at the press; Shift with
  Ctrl (Cmd on a Mac) toggles each touched card against it (Ctrl/Cmd alone
  still pans the view); Escape cancels and restores it. On release the
  primary selection stays if the band kept it, else becomes the top-most
  selected card (or none), reported through `on_primary_selection_changed`
  only when it changes. A press that does not pass the slop is a click on
  empty canvas as before. A band raises no hosted card. If the pointer
  capture is lost or the window deactivates mid-band, or a mode change or
  another button's press interrupts it, the band is cancelled as by Escape.
  The editor remembers the primary selection it last reported, so a host
  whose `primary_selection` keeps the `None` default still hears `None`
  when a band clears everything. The rectangle is drawn in the new
  `CanvasPalette::selection_band_border` / `selection_band_fill` colours
  (from the theme accent in `from_visuals`). Pan and Zoom modes, middle-
  and right-drag pan are unchanged.

- Automatic graph layout. `arrange(&[ArrangeNode], &[ArrangeEdge],
  &ArrangeOptions) -> Vec<(NodeId, [f64; 2])>` (module `arrange`, pure,
  no widget) places a graph's cards in columns: `ArrangeRole::Input`
  nodes first, `Output` nodes last, every edge running left to right,
  and a node nothing feeds (a constant) just left of its nearest
  consumer. Columns are ordered to cut noodle crossings (the feed into a
  socket above the feed into the socket below it), cards are placed so
  the main noodle into each runs straight and no two cards come closer
  than `row_gap`, long noodles get a lane of their own, separate graphs
  stack top to bottom `component_gap` apart, and the whole keeps its
  current top-left corner. An Input or Output card with no noodles joins
  the main graph (the one with the most cards, then the smallest id)
  rather than being stacked apart: Inputs at the top of the first column
  (a column of their own unless a wired Input is there), Outputs at the
  top of the last, likewise; with nothing else, unwired Inputs and
  Outputs sit in one row, Inputs left. Positions are whole canvas units. Results are
  deterministic, and arranging an arranged graph changes nothing (cyclic
  graphs and positions a host's arithmetic left a rounding error off
  included); cycles, self-loops, duplicate edges, socket indices out of
  range and sizes that are not finite, negative or huge are tolerated. In
  a release build 100 nodes take about 0.6 ms, 200 about 2 ms and 500
  about 5 ms; a graph with very many long noodles costs more (a 500-card
  chain whose every card also feeds the last: about 70 ms).
- `NodeEditor::arrange_plan(&ArrangeOptions) -> Vec<(NodeId, [f64; 2])>`:
  that layout for the live graph, with the cards' laid-out sizes and
  socket heights (hosted cards included, each at the size it is laid out
  at), returning the nodes that move without moving them, so a host
  applies them as one undo step; empty when the graph is already
  arranged (a node within a millionth of a unit of its place counts as
  not moving).
- `NodeGraphModel::arrange_role(NodeId) -> ArrangeRole` (default
  `Normal`): which nodes are the graph's inputs and outputs for
  `arrange_plan`.
- `NodeEditor::select_nodes(&[NodeId], bool) -> usize`: make exactly a
  set of cards the selection, as the user Shift-clicking each in order would
  (the last existing id becomes the primary selection reported through
  `on_primary_selection_changed`), so a host can leave every pasted or
  duplicated card selected. Unknown and repeated ids are ignored; an empty
  list clears the selection and reports `None`; a single card behaves
  exactly as `select_node`. With `reveal` the view pans, zoom unchanged, so
  the cards' bounding box is centred when any of it is off screen.
- `NodeEditor::set_snap_guides(bool)` / `snap_guides()`: turn node-drag
  snapping on or off on the live editor (until now only
  `with_snap_guides` at construction), so a host's Snap toggle no longer
  rebuilds the editor. A drag in flight follows the change on its next
  move; turning it off mid-drag clears the guides that drag drew and
  re-rasters the canvas, so none stay on screen.
- A new noodle let go on empty canvas opens the host's add menu
  (`NodeEditor::with_add_menu`) at the release, with
  `AddMenuRequest::from_socket: Option<SocketRef>` naming the socket it was
  dragged from (node, side, name, type), so the host can list only nodes
  that take it and wire the pick to it; Shift+A and a right-click give
  `None`. The noodle itself is gone, so closing the menu without a pick
  changes nothing. Drops on a socket or a card, a release beside a ringed
  socket, a noodle picked up off an input (which disconnects) and editors
  without `with_add_menu` behave as before. Code that builds an
  `AddMenuRequest` with a struct literal adds the field.
- A `reflect` feature (on by default) forwarding to agg-gui's `reflect`.
  agg-gui is now depended on with its default features off, so a consumer
  that sets `default-features = false` on this crate leaves `bevy_reflect`
  out of its build; with defaults on nothing changes.
- `NodeEditor::with_card_title_height(f64)` / `set_card_title_height` /
  `card_title_height()` (default `TITLE_HEIGHT`, 26): the hosted cards'
  title-bar height. The title bar's paint and error badge, the socket
  anchors (measured from the body's top, this far below the card's top),
  the body's place, the title-bar double-click and the height reported
  through `on_node_measured` follow it (MatterCAD's node windows: 20).
- `NodeEditor::with_min_card_width(f64)` / `set_min_card_width` /
  `min_card_width()` (default `MIN_HOSTED_CARD_WIDTH`, 80): the least width
  a hosted card is laid out at and a right-edge drag gives it (MatterCAD's
  node windows: 30).
- `NodeEditor::set_palette_fn(Fn(&Visuals) -> CanvasPalette)` /
  `with_palette_fn`: the host builds the canvas palette from agg-gui's
  visuals on every layout and paint, so its own theme changes reach the
  canvas and the cards with no further call (the palette takes part in the
  paint fingerprint). `with_palette(CanvasPalette)`, `clear_palette()` and
  `palette()`; `PaletteFn` is the boxed function type. `CanvasPalette` is
  now `Clone`, `Debug` and `PartialEq`.
- `NodeEditor::with_axes(bool)` / `axes()` (off by default): a red x axis
  and a green y axis through the canvas origin, 1 unit wide across the
  whole editor at any pan and zoom, over the canvas background and grid
  and under the noodles (MatterCAD's `NodeEditor.OnDraw`).
- `NodeEditor::with_canvas_grid(bool)` / `canvas_grid()` (on by default):
  off, the canvas draws no grid backdrop (MatterCAD's node editor draws a
  plain canvas).
- `NodeEditor::with_card_shadow(CardShadow { blur, offset, color })`:
  hosted cards paint the host's drop shadow instead of agg-gui's window
  shadow, whose 14 unit blur reaches over the start of the noodles beside
  a card (MatterCAD's node card: a 3.5 unit blur, 1.5 down).

- `NodeEditor::socket_at(local) -> Option<(NodeId, SocketSide, String)>`:
  the socket under an editor-local point, with the same hit area a press,
  hover or drop uses.
- `NodeEditor::set_show_sockets(bool)` / `show_sockets()` (on by default):
  off, no socket, socket ring or dragged noodle is drawn; noodles between
  nodes still draw and sockets still hit-test (MatterCAD's
  `NodeEditor.ShowSockets`).
- `draw::socket_hit` and `NodeLayoutInfo::socket_within`, the shared socket
  hit test.
- `NodeGraphModel::node_vertical_resize(id) -> Option<f64>` (default
  `None`) and `NodeGraphModel::set_node_height(id, height, top)`: a hosted
  card the model opts in (`Some(min_height)`) gets top and bottom resize
  bands; dragging one moves only that edge, never below the minimum, and
  tells the host the card's new height and top (MatterCAD's Output node
  window, whose height is its own rather than fitted to its rows).

### Changed

- Docs: `with_raise_on_click` says a host can turn raising off to keep the
  cards in model order, and the press preview's doc says why raising a card
  mid-press is safe: agg-gui's pointer capture follows the pressed widget,
  not its child index, so after the hosted layer is re-sorted a button in
  the raised card still clicks on the first press and a slider there still
  follows the drag (now pinned by tests through agg-gui's real `App`).
- A right press on a hosted card raises it (with raise-on-click on), as a
  left press does, so the card a context menu is for is the one on top.
- A press on empty canvas clears the selection on release instead of on
  the press, so a drag can become a rubber band; the end state of a click
  is the same.
- A left drag on empty canvas with Shift and Ctrl/Cmd held toggles cards
  with a rubber band instead of panning; Ctrl/Cmd without Shift still pans.
- A hosted card's right-edge resize band is a 5-unit border outside the
  drawn card (agg-sharp `WindowWidget`'s grab handles) instead of 6 units
  inside it, so a press anywhere on the drawn card, up to its edge, reaches
  the body's controls; the band runs the card's full height and scales with
  the zoom.
- A right-click on a node that is already selected keeps the whole
  selection, so a node menu's Delete (`NodeEditorCommand::DeleteSelection`)
  acts on all of it, as in a file browser; a right-click on any other node
  still selects just that node (Shift adds it).
- With `NoodleStyle::NodeDesigner` a socket's hit area is MatterCAD's box,
  6 x 10 canvas units either side and never under 8 device pixels a side,
  instead of the round `SOCKET_HIT_RADIUS` (still used by
  `NoodleStyle::Simple`).

- The add menu opens at the pointer on Shift+A as well as on a right-click
  on empty canvas, from the first source that answers:
  `NodeEditor::with_add_menu(|AddMenuRequest| -> Option<Box<dyn Widget>>)`,
  a host widget (a search box over a list) placed top-left at the pointer
  and kept inside the editor, handed to the `overlay_sink` or shown over the
  canvas (a press outside it, Escape or its `close` flag closes it);
  `NodeGraphModel::add_menu(canvas_pos) -> Option<Vec<MenuEntry>>`, entries
  shown in the editor's popup with each pick handed to
  `on_add_menu_action(action, canvas_pos) -> Option<NodeEditorCommand>`;
  or the built-in category submenus. `open_add_menu(local)`,
  `is_add_menu_open()` and `close_add_menu()` drive it from outside. An
  empty add menu no longer opens an empty popup.
- `NodeEditor::with_right_drag_pan(true)`: a right-drag on empty canvas
  pans, and a right-click released within 3 px of its press opens the add
  menu at the release (NodeDesigner). Off by default, keeping the menu on
  the press.
- `NodeGraphModel::on_escape() -> bool` (default `false`): Escape with no
  editor menu open goes to the host, and is consumed when it returns `true`;
  an open add or context menu closes first.
- `NodeEditor::screen_to_canvas` / `canvas_to_screen` (editor-local ↔
  canvas), `app_origin()` and `app_to_canvas` (app-absolute → canvas, for a
  drag from another panel).
- `NodeEditor::set_drop_feedback(bool)` / `drop_feedback()`: a 2 px
  theme-accent ring round the editor while an external drag will drop.
- `ViewAnchor` and `NodeEditor::with_view_anchor`: `ViewAnchor::Center`
  measures `pan()`, `set_view` and `on_canvas_pan_changed` from the
  editor's centre, as NodeDesigner does, and a resize keeps the centre
  fixed; the default `ViewAnchor::Origin` is the old bottom-left.
- `NodeEditor::center_nodes_in_view() -> bool`, NodeDesigner's
  `CenterNodesInView` (fit at most at 100 %, instant; `false` for an empty
  graph or a panel too short), and `request_center_on_draw()` /
  `cancel_center_on_draw()` / `is_center_pending()`: centre on the next
  layout that can, retried while the panel is too short, cancelled when the
  user pans, zooms or wheels (`cancel_view_animation` drops it too).

- `NodeEditor` implements `Widget::as_any` / `as_any_mut`, so a host holding
  it as a `Box<dyn Widget>` child can downcast it and call
  `open_context_menu()`, `select_node()` and the rest.
- `NodeGraphModel::socket_visible(node, side, socket) -> bool` (default
  `true`): a hidden socket is neither drawn (simplified card dot, hosted card)
  nor hit-tested (hover, press, drop snap), while a noodle wired to it still
  draws to its laid-out place. `SocketLayout` gains the matching
  `hidden: bool`.
- `NodeEditor::socket_position(node, side, socket) -> Option<Point>`: a
  socket's laid-out centre in editor-local coordinates at the current pan
  and zoom (hidden sockets included).
- Connection semantics for noodle drags, all defaulted so today's behaviour
  stays (new module `connection`, `SocketRef` re-exported):
  `NodeGraphModel::can_connect(from, to) -> Result<(), String>` is asked on
  every pointer move of a drag and at the drop (`from` is the end that stays
  put, so a drag backwards from an empty input has it on the input side);
  `Ok` rings and snaps, `Err(reason)` refuses, and a non-empty reason is
  shown beside the pointer in a note kept inside the editor
  (`connection::refusal_note_position`, MatterCAD's `RefusalPosition`;
  `NodeEditor::noodle_refusal()` reads it). The default
  (`connection::default_can_connect`) is the old rule: an output to a
  `sockets_compatible` input on another node, refused silently.
  `auto_pick_socket(node, from, candidates) -> Option<String>` picks the
  socket for a drop on a card body among the card's accepting sockets
  (default `None`, nothing connects; `connection::node_designer_auto_pick`
  is NodeDesigner's same type → any type → free input order).
  `NodeEditor::with_deferred_noodle_pickup(true)` keeps a noodle picked up
  off its input in the model, undrawn, until the drop, then calls the new
  `NodeGraphModel::move_noodle(picked_up, to)` once (one undo step): to the
  socket or auto-picked card dropped on, or `None` on empty canvas, which
  deletes it; a drop back in place or where nothing accepts it changes
  nothing. Off by default (the press removes the noodle at once). A press
  on a multi-input picks up the noodle landing nearest the press.
- Hosts can supply a node's right-click menu:
  `NodeGraphModel::node_context_menu(node) -> Option<Vec<MenuEntry>>`
  (default `None`, the built-in "Delete" + Add Node menu; an empty list opens
  no menu) and `on_node_context_action(node, action) -> Option<NodeEditorCommand>`,
  called with the chosen item's `action` string (which hosts use as the
  item's automation name, e.g. MatterCAD's `"Delete Node Menu Item"`); the
  returned command is applied after the model lock is released.
  `NodeEditor::open_context_menu()` exposes the open `PopupMenu` (editor-local
  coordinates) so automation can find a row.
- `NodeGraphModel::can_delete_from_keyboard()` (default `true`): returning
  `false` leaves Delete / Backspace unconsumed, so the host can send the key
  elsewhere.
- `NodeEditor::select_node(id, reveal)` and
  `NodeEditorCommand::SelectNode { id, reveal }`: make one node the selection
  and primary selection (MatterCAD's `NodeEditor.SelectNode`), optionally
  panning so its card is centred when it is not wholly on screen.

- `NodeEditor::with_raise_on_click(false)` keeps hosted cards in model order,
  as MatterCAD's NodeDesigner keeps its node windows: a press on a card
  selects it without raising it, and where two cards overlap the one later in
  model order stays on top and takes the press. On by default (a pressed card
  is raised, as before).
- Socket and noodle presentation, all opt-in (the existing look stays the
  default). New `NodeGraphModel` methods, each with a default:
  `socket_shape(node, side, socket, ty) -> SocketShape` (`Circle`, `Bar`,
  `Diamond`, `DiamondDot`), `socket_multi_input(node, socket)` (two or more
  noodles stretch the socket into a pill and land 10 units apart in
  `noodles()` order, the first highest), `noodle_dashed(&NoodleView)`
  (8 on, 8 off), `noodle_color(&NoodleView) -> Option<Color>` (overrides the
  source socket's colour) and `socket_hover_text(node, side, socket)`.
  `NodeEditor::with_noodle_style(NoodleStyle::NodeDesigner)` draws
  NodeDesigner's noodles (a 3-unit core over a 7-unit `#444` edge with a
  5-unit dot at the middle) and sockets (radius 6 with a 1-unit `#444`
  outline round every shape) and rings the drop target in the theme's text
  colour; `with_socket_hover(true)` rings the socket under the pointer and
  names it with `socket_hover_text` (`hovered_socket()` reports it). The
  drawing helpers are public in `socket_style` (`draw_socket`,
  `draw_socket_ring`, `draw_noodle`, `multi_input_stretch`,
  `landing_offset`), and `SocketLayout` carries `shape` and `landed`.
  Shapes reach the widget-tree cards, hosted cards and `draw_node`.
- A press on a widget inside a hosted card body (a slider, a text field)
  selects and raises the card, as a press anywhere in a MatterCAD node card
  does, while the widget still gets the press. The editor does this in its
  `Widget::preview_event`; Shift adds to the selection, a press on an already
  selected card keeps the selection, and sockets and the resize band are left
  to the editor's own handlers.
- Hosted cards: a host can supply each node card's body as real agg-gui
  widgets. `NodeEditor::with_body_factory(factory)` takes a `NodeBodyFactory`
  (any `FnMut(&NodeView) -> Option<HostedNodeBody>`, called with no model lock
  held); a `HostedNodeBody` is the body widget plus an optional
  `with_socket_anchor(|body, socket| Some((SocketSide, distance_from_body_top)))`
  resolver (sockets without an anchor stack under the title bar, outputs
  first). The editor keeps noodles, sockets, gestures, selection and menus and
  draws the card chrome and sockets; the body sits under the title bar in a
  canvas layer whose `child_transform` is the pan/zoom, so it paints, takes
  clicks and focus at the right place at any zoom. Bodies are cached per node
  and rebuilt only when `NodeGraphModel::body_epoch()` changes. Card width
  comes from `NodeGraphModel::node_width(id)` (default `NODE_WIDTH`), the right
  edge drags it (`set_node_width(id, width)`, at least
  `MIN_HOSTED_CARD_WIDTH`), and the height fits the body
  (`Widget::measure_min_height`), growing down from the fixed top and reported
  through `on_node_measured(id, height)` when it changes. The pressed card is
  painted on top with its sockets (`hosted_card_order`, `raise_card`); a
  socket or the resize band over a body belongs to the editor. Nodes the
  factory declines keep the simplified card; without a factory nothing
  changes. All new `NodeGraphModel` methods have defaults.
- `NodeEditor::with_collapse_enabled(bool)` and `with_snap_guides(bool)` turn
  off the collapse toggle and the node-drag snap guides (both on by default).
- `SocketSide` is re-exported at the crate root.

### Fixed

- Losing the pointer capture (`Event::MouseCaptureLost`) or the window's
  activation (`Event::WindowDeactivated`) mid-press ends the gesture: a
  pan, zoom, node drag, property scrub or card resize keeps what it
  applied and stops following the pointer, no menu or inline editor opens,
  and a noodle drag is cancelled as by Escape: switching windows mid-drag
  never deletes a wire the user did not let go of.
- Escape during a noodle drag cancels it (it used to go on to the host's
  `on_escape` with the drag still live): a new noodle is dropped, and one
  picked up off an input goes back to the same sockets. A deferred
  pick-up never left the model; one removed at the press is added again
  through `try_add_noodle`, so among a multi-input's noodles it may come
  back last.
- Hit tests agree with what is painted on top: a socket or property row of
  a card lying under another card's body takes no press, no hover and no
  noodle drop ring (the ring uses the press's rule at the pointer, so a
  socket on an abutting card's edge rings where it can be pressed), so on overlapping cards a press, a right-press menu and
  a noodle drop all go to the card the user sees on top (the raised card
  with raise-on-click on, the later card in model order with it off).
- A hosted card's body fills the whole card, title strip included, and the
  title colour lies over it, as agg-sharp's `WindowWidget.DrawBody` paints
  a window: a translucent title tint (MatterCAD's node windows) now reads
  as a tint of the body instead of showing the canvas and the card's
  shadow through the title bar. Opaque title colours look the same.
- A selected hosted card's ring runs outside the card (its inside half a
  unit beyond the card's edge, 2 units wide, its corners concentric with
  the card's, in card units so it follows the zoom), as MatterCAD's node
  cards ring theirs, instead of a 2 unit stroke over the card's border
  and content; selection no longer recolours the card's border, so the
  card itself looks the same selected or not.
- `NodeEditor::set_palette` lasts: paint and layout no longer rebuild the
  palette from the visuals over it, so the canvas, the simplified cards and
  the hosted cards' chrome keep the host's colours through every repaint
  and relayout.
- `NodeEditor::set_show_sockets` reaches the hosted cards on the next paint
  instead of the next layout, and requests a layout for the simplified
  cards.

- Dashed noodles stroke with butt caps, as MatterCAD / NodeDesigner do; the
  default round cap nearly closed their 8-unit gaps.
