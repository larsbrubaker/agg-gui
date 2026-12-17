# agg-view3d

AGG widgets share a Z-up CAD home view and a wgpu viewport. The host owns the
widget tree, controls and scene data.

* For a mesh preview, build a `TriangleMesh` from unindexed XYZ triangles,
  call `MeshViewer::set_mesh`, route drag deltas and wheel notches to the
  viewer, and call `paint` with the widget-local rectangle. Vertices are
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
