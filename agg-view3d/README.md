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

## Editor integration

MatterCAD and AtomArtist use the shared light uniform and WGSL functions
for lighting, layer selection, accumulation and resolve. They keep their
own scene passes for selection, materials, beds and tools. The mesh viewer
uses two alternating pairs of depth textures and falls back to separate
front and back colour passes on devices without independent blending.

The code extracted from MatterCAD is covered by [LICENSE-MatterCAD](LICENSE-MatterCAD).
Include that notice with binary distributions.
