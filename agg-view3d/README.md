# agg-view3d

AGG widgets share a Z-up CAD home view and a wgpu viewport. The host owns the
widget tree, controls and scene data.

* For a mesh preview, build a `TriangleMesh` from unindexed XYZ triangles,
  call `MeshViewer::set_mesh`, and pass the same widget-local rectangle to
  `on_navigation_event` and `paint`. Forward captured moves and releases,
  leave, focus loss and capture loss too. Vertices are
  normalized for display. Keep the source file separately for export.
* For an editor, pass a custom scene renderer to `viewport::paint_scene`.
  It converts the local bounds to target pixels and queues the scene
  between the widget background and overlays. A false return lets the
  widget draw its software fallback.
* `ViewportLayout::new` supplies the visible viewport, parent scissor and
  projection correction for direct rendering. Offscreen renderers can use
  it to skip invisible frames and keep their full target aspect ratio.
* AtomArtist and the standalone preview use `camera::OrbitCamera`.
  MatterCAD retains its double-precision WorldView, projection animation
  and picking, adapting the shared correction to row-vector matrices.

## Mesh previews

Notewell and Thingi10K call `decode_mesh(extension, bytes)` for STL, OBJ,
OFF and PLY. These readers preserve open surfaces and repeated vertices.
Polygon faces use a triangle fan. PLY accepts ASCII and binary little-endian
files with float XYZ first, optional scalar vertex attributes, and uchar
counts with 32-bit vertex indices. Input is capped at 256 MiB and indexed
faces at four million output triangles. Model previews require wgpu.

Hosts can expose any subset of `ViewAction::ALL` and bind the same actions
via `ViewAction::from_key`. The default is a solid model with MatterCAD's
eye-space lighting and automatic supersampling up to 3× per axis. Set
`MeshViewer::options` to choose the background, surface RGBA, lights, AA
or layer budget. Translucent meshes use six layers by default. A zero
budget uses unsorted alpha blending. Opaque previews skip peeling and its
extra textures. Call `release_gpu` when hiding a tab to reclaim device memory.

## Navigation

The preview starts with a labelled cube and a ring of controls. Click a
face, edge or corner to align the camera, or drag the cube to orbit.
Choose a tool for left drags. Hold Command (Ctrl on Windows or Linux) or use the right button to rotate. Add Shift to pan or Option/Alt to zoom. Middle drag pans. The ring shows the temporary mode until release.
Home resets the camera. Fit preserves the current angle. Projection and turntable use the same camera settings
as the toolbar. Show `viewer.navigation.hint()` in a status line. The Nav
action (N) toggles the overlay. `NavigationDisplay` also allows cube-only
views. Small views collapse to the cube and hide it below 116 logical pixels.

For a separate framebuffer, call `Navigation::paint` after drawing the
scene. Pass the same rectangle to `control_at` for hit testing and
`MeshViewer::on_navigation_event` for captured input. Call `step` with
elapsed seconds during face alignment. See the TinyBVH demo for an
example with the scene and controls on different threads.

Editors can use the individual pieces in `navigation`.

* `ring::icon_svg` supplies the eight original MatterCAD glyphs. Use
  `ring_group_band_outline` for each entry in `ring::HUD_GROUP_ARCS` and
  `ring::paint_checked_ring` in local button coordinates. For an extra
  group of tools such as grid and snap controls, use `ring::capsule_outline`
  with `ring::GROUP_BAND_HALF_WIDTH` around the first and last centres.

* `OrbitCube` borrows the camera for each event and frame. Advance it
  before painting the scene. Pass cube-local pointer coordinates.
* `tumble_cube` accepts any `TumbleCubeCamera`, style and font. MatterCAD
  uses this to keep its world-space pivot, trackball and camera animations.
* Use `HudElement::angle` with `ring_offset` or `rotated_margin` for the
  standard slots. Extra controls can take any angle. The editor owns the
  buttons, selection, compact layout, reveal animation and custom actions.
* Resolve `gesture_override(PressKeys::new(button, modifiers))` at press
  time. Keep the active mode when there is no override and let PartSelect
  presses go to the editor's tools.

## Editor integration

MatterCAD and AtomArtist use the shared light uniform and WGSL functions
for lighting, layer selection, accumulation and resolve. They keep their
own scene passes for selection, materials, beds and tools. The mesh viewer
uses two alternating pairs of depth textures and falls back to separate
front and back colour passes on devices without independent blending.

The code extracted from MatterCAD is covered by [LICENSE-MatterCAD](LICENSE-MatterCAD).
Include that notice with binary distributions.
