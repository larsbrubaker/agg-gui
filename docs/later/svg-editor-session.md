# Drawing a tool icon with the shared SVG editor

**December 12, 2026 · Windows · AGG GUI and MatterCAD**

The camera was easiest to read once the body filled in. The circular lens and rectangular viewfinder stayed clear, so I could tell which parts would become holes before exporting. MatterCAD showed both openings in the imported path. I also checked the actual graph icon raster at 64 × 64. The lens center was transparent and the body was opaque.

![The camera drawn with the Pen, Ellipse and Rectangle tools](svg-editor/camera.png)

## What I tried

I launched the native gallery from the AGG GUI workspace with both `cargo run` and `cargo dev`. The watcher rebuilt and relaunched the gallery on a Rust edit. For the drawing sessions I used the gallery's editor widget with AGG GUI's headless automation runner. It sent pointer and key events through the app, including clicks on the named toolbar buttons. The images here are software-rendered frames from those sessions. This was a scripted usability review, without a human test panel or a live MCP connection.

### 1. Cut holes in a camera

I cleared the house sample, chose **Pen**, clicked eight corners and clicked the first point to close the body. The fill appeared on closure. I dragged an **Ellipse** inside the body for the lens and a **Rectangle** for the viewfinder. Each shape returned me to Select. Undo removed only the viewfinder and Redo brought it back.

**Outline** hid the fill without changing the path data. In this view it was difficult to tell whether the lens was a hole or a disc. Switching back answered that question immediately.

![Outline view of the same three contours](svg-editor/outline.png)

Clicking the rightmost lens point revealed eight control handles. They made the ellipse editable, but it took a second look to separate the two handles that belonged to that point from the six others.

![The lens selected, with its control handles exposed](svg-editor/handles.png)

### 2. Mix closed curves with an open stroke

I used Pen drags to curve a leaf, closed its outline, then started another Pen path for the stem. **Enter** ended the stem without closing it. Copy SVG, Clear and Paste SVG brought back the curved outline and the open stem. The view refitted on paste. In a separate open-curve exercise I moved a handle, undid the change and cancelled a new draft with Escape. An invalid paste also left the previous path intact.

![Closed leaf with a separate unfilled stem](svg-editor/leaf.png)

### 3. Check the same work in MatterCAD

I exported the camera using **Copy SVG**. The MatterCAD test supplied that exact file to **File → Import SVG** through the in-memory file dialog, painted the Custom Path canvas, and passed the object through the graph icon builder and icon renderer. The checks sampled the body and lens in both renders. A separate graph test dragged an outline to the Output node's Icon socket. These are separate checks, so this session did not save and reopen a complete camera tool.

![MatterCAD's 500-pixel test host with the imported path and CAD controls](svg-editor/mattercad.png)

I also used **Draw → Ellipse** on a square in MatterCAD, toggled **Draw → Outline only**, and undid and redid the ellipse through the scene history. The view toggle added no undo step. The CAD host retains its point constraints, expressions, snapping for point edits, and 3D selection. New contours require both mirror modes off. The draft has no mirrored counterpart.

### 4. Mirror an outline and change the corner type

I drew a rectangle, enabled both mirrors and pulled one corner inward. The three other corners moved with it. Choosing **Matched** rounded all four corners. The blue buttons and dashed guides made the two active axes easy to see. The **Matched** and **Aligned** icons look similar at this size. Hovering for the tooltip helped.

![The same point edited in four places with both mirror axes on](svg-editor/mirror.png)

With just left/right mirroring on, I dragged a bottom corner to the dashed line. The bottom pair became a single vertex and the rectangle became a triangle. Dragging that vertex back out created a pair again. Undo restored the triangle. On an open curve I dragged a handle under each constraint. **Matched** moved the opposite handle equally, **Aligned** kept its length, **Free** left it alone, and **Sharp** removed both handles.

The X and Y fields appear in the footer when a point or handle is selected. Dragging the X value 20 pixels to the right added two drawing units and moved the opposite point two units to the left.

The gallery fixes its guides at the drawing's bounding-box center when each mirror is enabled. An empty canvas starts at (50, 50). MatterCAD uses its model origin. Select a point before enabling a mirror to choose the side to keep. Otherwise the side with more anchors wins, with the positive side breaking ties. Switching a guide off keeps the geometry. SVG export saves the resulting curves. It does not store the editing constraints or guides.

### 5. Move six camera corners as a group

In **Select**, I dragged from the empty area above the camera down and left across the six top corners. The rings and footer count confirmed which points I had. Dragging one selected point raised the roof 25 pixels without moving the lens, the viewfinder or the bottom edge.

![Six selected anchors after raising the top of the camera](svg-editor/group.png)

Ctrl-click (Cmd-click on macOS) or Shift-click toggles individual anchors. Shift-drag extends the selection. Ctrl+A selects all anchors, counting the start of a closed curve once. The X and Y fields refer to the active point and move the group with it. A single Undo restores a group edit.

## Findings for the next pass

| Priority | What happened | What to try next |
| --- | --- | --- |
| High | The Pen closed only when I returned to the first point. Before the click, I had no confirmation that the pointer was close enough. | Highlight the start point within the closing radius and show a close cursor. |
| High | A line can look different in the final icon. The editor leaves open contours unfilled, while the graph icon builder can close an open figure with three or more flattened points. | Add a small preview using the actual graph icon renderer and flag open figures before saving a tool. |
| Medium | I had to estimate the lens center and the equal width and height of its drag. | Add center alignment guides, a square or circle modifier and live dimensions. |
| Medium | Selecting a lens point exposed every handle on the ellipse. | Show the selected anchor's handles first and provide a way to display the rest. |
| Medium | After each contour I had to choose Pen again. In MatterCAD this meant reopening Draw. | Try a repeat option and keep the active tool and finish gesture visible on the canvas. |
| Medium | The gallery accepts SVG through the clipboard. It takes extra steps to exchange a file with MatterCAD. | Offer file actions in the gallery and make it clear that paste replaces the current path. |

## Reproduce the session

From the AGG GUI root, run `cargo run` or `cargo dev` and open **Graphics → SVG Editor**. Cargo Watch is needed for `cargo dev`. For headless replay in PowerShell, run the following commands.

```powershell
cargo test -p agg-path-edit
cargo test -p demo-ui --example svg_project
$steps = @(Get-Content demo-ui/examples/mirror.txt) + @("png target/mirror.png", "path")
$steps | cargo run -q -p demo-ui --example svg_project
cargo test -p demo-ui --lib svg_editor_opens
$steps = @(Get-Content demo-ui/examples/camera.txt) + @("png target/camera.png", "svg")
$steps | cargo run -q -p demo-ui --example svg_project | Set-Content -Encoding utf8 target/camera.svg
$steps = @(Get-Content demo-ui/examples/camera.txt) + @("drag 610 432 140 336", "selection", "drag 170 355 170 380", "png target/group.png")
$steps | cargo run -q -p demo-ui --example svg_project
$steps = @(Get-Content demo-ui/examples/leaf.txt) + @("png target/leaf.png", "path")
$steps | cargo run -q -p demo-ui --example svg_project
```

The [camera](../../demo-ui/examples/camera.txt) and [leaf](../../demo-ui/examples/leaf.txt) scripts are editable. The [runner](../../demo-ui/examples/svg_project.rs) reads one line per action. Use `button Pen`, `click x y`, `drag x1 y1 x2 y2`, `key {ENTER}`, `key {ESC}`, or `paste` followed by one line of path data or SVG. For multi-point edits use `ctrl-click x y`, `shift-click x y`, `shift-drag x1 y1 x2 y2` or `alt-drag x1 y1 x2 y2`. Read back `selection` for the anchor count, `path` or `svg` for geometry, or use `png filename.png`. The origin is the bottom left of a 760 × 520 window. The clipboard is isolated. Another automation client can pipe these commands to the example.

From the MatterCAD root, run the two checks below. The exported fixture is `test-data/Svg/agg-editor-camera.svg`.

```powershell
cargo test -p mattercad-app-test --test design_tools path_editor
cargo test -p mattercad-app-test --test geometry_nodes dragging_an_outline_onto_the_outputs_icon
```

The editor combines geometry into a single even-odd path. Independent paints, text, images and layers are outside this workflow. Raw path data uses the host's Y-up coordinates. SVG documents use SVG coordinates and are converted on import and export. Document import can change the origin and round coordinates to single precision.
