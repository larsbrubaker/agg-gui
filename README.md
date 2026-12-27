# agg-gui

`agg-gui` is a Rust GUI library with sharp text and precise 2D drawing, for native
apps and the browser. It rasterizes text with
[Anti-Grain Geometry (AGG)](https://github.com/larsbrubaker/agg-rust), with LCD
subpixel anti-aliasing on standard-density displays, and draws through wgpu or
entirely in software. You build a tree of widgets once, and it stays in memory and
handles layout, input and painting.

> Part of the [rust-apps](https://github.com/larsbrubaker/rust-apps) suite — a collection of Rust graphics and geometry libraries by Lars Brubaker.

[![crates.io](https://img.shields.io/crates/v/agg-gui.svg)](https://crates.io/crates/agg-gui)
[![docs.rs](https://docs.rs/agg-gui/badge.svg)](https://docs.rs/agg-gui)
[![CI](https://github.com/larsbrubaker/agg-gui/actions/workflows/ci.yml/badge.svg?branch=main&event=push)](https://github.com/larsbrubaker/agg-gui/actions/workflows/ci.yml)
[![Demo](https://github.com/larsbrubaker/agg-gui/actions/workflows/deploy-demo.yml/badge.svg?branch=main&event=push)](https://larsbrubaker.github.io/agg-gui/)

## Live Demo

> **[Open interactive WASM demo →](https://larsbrubaker.github.io/agg-gui/)**

New to agg-gui? The [Guide](https://larsbrubaker.github.io/agg-gui/guide/) starts with a first
window.

[![agg-gui demo: System and Scrolling windows over the animated bar-grid background](agg-gui/readme_hero.png)](https://larsbrubaker.github.io/agg-gui/)

## Why agg-gui

- **Sharp text on ordinary monitors.** Text gets LCD subpixel anti-aliasing by default
  up to 125% scaling, and an app can turn it on at any scale. Denser displays get
  grayscale, where color fringing would cost more than it gains. Each glyph mask stores
  separate red, green and blue coverage, so text blends correctly over whatever is
  behind it.
- **Text is cached, not redrawn from scratch.** Shaped text and glyph masks are kept
  between frames, and widgets such as labels and text editors can keep their finished
  pixels. The native and browser shells sleep when nothing needs a new frame.
- **A real 2D drawing API.** Every widget paints through `DrawCtx`: paths, strokes,
  Bézier curves, gradients, clipping, compositing layers and SVG. Your own widgets use
  the same API.
- **3D beside your UI.** A widget can run its own wgpu render passes in the middle of the
  2D drawing, which is how a CAD viewport or a game view fits in.
- **Large widgets included.** Beyond buttons and sliders there are a rich text editor, a
  Markdown viewer and editor, a virtualized tree, tables, document tabs, a color picker
  and an on-screen keyboard with word suggestions. A
  [node-graph editor](https://crates.io/crates/agg-gui-node-editor) and a
  [file browser](https://crates.io/crates/agg-gui-file-browser) are separate crates.
- **Renders without a GPU.** The software renderer draws the same widget tree into a
  memory buffer, which suits image tests and servers.
- **No `unsafe`.** `agg-gui`, its wgpu renderer, both shells, `agg-rust` and `tess2-rust`
  contain no `unsafe` code. The few operating-system calls that need it are isolated in
  `agg-os`.
- **MIT licensed**, including for closed-source apps.

Apps built on it include [Notewell](https://larsbrubaker.github.io/Notewell/) (a code and
Markdown notepad), [HDTreeMap](https://larsbrubaker.github.io/HDTreeMap/) (a disk-usage
viewer), [AtomArtist](https://larsbrubaker.github.io/atomartist/) (node-based 3D design)
and [Solitaire](https://larsbrubaker.github.io/solitaire/). All four run in the browser
from those links.

## How it compares

Checked in December 2026 against the versions shown. These projects move quickly, so
check their own docs before you decide.

| | agg-gui 0.9 | [egui](https://github.com/emilk/egui) 0.38 | [Iced](https://github.com/iced-rs/iced) 0.14 | [Slint](https://github.com/slint-ui/slint) 1.19 | [GPUI](https://crates.io/crates/gpui) 0.3 |
|---|---|---|---|---|---|
| How you write UI | Widget tree kept in memory | Immediate mode: rebuilt each frame | Elm style: state, messages, view | `.slint` markup plus Rust | Declarative views over Rust state |
| LCD subpixel text | Yes | No ([proposed](https://github.com/emilk/egui/pull/8751)) | No | Depends on the renderer | Yes, on Windows and Linux |
| Built-in software renderer | Yes | No | Yes | Yes | No |
| Runs in the browser | Yes | Yes | Yes | Yes | Yes |
| Screen reader support, desktop | **Partial**, no rich text or Markdown (text fields, tabs and tables: next release) | Yes | No ([open issue](https://github.com/iced-rs/iced/issues/552)) | Yes | Yes |
| License | MIT | MIT or Apache-2.0 | MIT | GPLv3, royalty-free or commercial | Apache-2.0 |

[Tauri](https://tauri.app/) and [Dioxus](https://dioxuslabs.com/) take a different route:
you write the interface with HTML and CSS, usually shown in a web view.

**Choose agg-gui** for CAD, editors, diagrams, games and other graphics-heavy tools, or
when text quality on standard-density monitors matters.

**Choose something else** if you need:

- **Complete screen reader support.** Labels, buttons, checkboxes, switches, radio buttons, sliders,
  links, progress bars, menus, combo boxes, lists, trees, windows and dialogs work with screen
  readers on the desktop, and from the next release so do text fields, text areas, tabs,
  segmented controls and tables. The rich text and Markdown widgets do not yet, and nothing does in
  the browser. egui, Slint and GPUI cover more. The [`access`](https://docs.rs/agg-gui/latest/agg_gui/access/) module docs
  say how to name your controls and describe your own widgets.
- **Right-to-left text.** Arabic and Hebrew are shaped, but there is no bidirectional
  layout, so mixed-direction lines and the caret in them are not handled properly.
- **A large community.** agg-gui is young and mostly one person's work. egui and Iced have
  far more tutorials, third-party widgets and answered questions.
- **Native-looking controls.** agg-gui draws its own widgets on every platform.
- **A stable API.** See [Status](#status).

One more difference to know about: the origin is at the **bottom left and Y points up**, as
in CAD and mathematics. Most GUI toolkits put it at the top left.

## Quick start

```toml
[dependencies]
agg-gui = { version = "0.10", features = ["clipboard"] }
agg-gui-shell = "0.12"  # native window, input and wgpu rendering
```

```rust,no_run
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use agg_gui::{fonts::standard_ui_font, App, Button, FlexColumn, Label, Rebuilder};
use agg_gui_shell::{run, NoHost, ShellConfig, ShellError};

fn main() -> Result<(), ShellError> {
    let config = ShellConfig::new("Counter").with_logical_size(320.0, 160.0);
    run(config, |_init| {
        let font = Arc::new(standard_ui_font());
        let count = Rc::new(Cell::new(0u64));

        // Rebuilds its child whenever the count changes.
        let label = {
            let (version, count, font) = (count.clone(), count.clone(), font.clone());
            Rebuilder::new(
                move || version.get(),
                move || Box::new(Label::new(format!("Clicked {} times", count.get()), font.clone())),
            )
        };
        let button = Button::new("Click me", font).on_click(move || count.set(count.get() + 1));

        let root = FlexColumn::new()
            .with_gap(8.0)
            .with_padding(16.0)
            .with_panel_bg()
            .add(Box::new(label))
            .add(Box::new(button));
        Ok((App::new(Box::new(root)), NoHost))
    })
}
```

For the browser, [`agg-gui-web-shell`](https://crates.io/crates/agg-gui-web-shell) runs the
same widget tree on a canvas through WebGPU or WebGL2. To use your own window or renderer,
depend on `agg-gui` alone, pass input to `App`, and call `app.layout(size)` and
`app.paint(&mut ctx)`.

## Status

agg-gui is pre-1.0 and changing quickly. Since 0.6, breaking changes ship only in
`0.MINOR.0` releases, and the [changelog](https://github.com/larsbrubaker/agg-gui/blob/main/agg-gui/CHANGELOG.md)
gives migration steps for them. A dependency on `"0.10"` won't pick up a breaking release by itself.

## Library

### Widgets And Layout

| Widget | Description |
|--------|-------------|
| `Label` | Static text, theme-aware color, left/center/right alignment |
| `Button` | Themeable background, focus ring, click callback |
| `CollapsingHeader` | Expand/collapse section with animated disclosure |
| `Checkbox` | Animated check mark, shared state cell for two-way binding |
| `ComboBox` | Popup-backed single-selection control; per-instance closed-box fill/border/hover/radius/height via `with_style(ComboBoxStyle)`, hover/focus outline, open fill and list/item colours via `with_state_style(ComboBoxStateStyle)`, optional empty selection with placeholder via `with_no_selection(..)` |
| `ColorPicker` | Interactive color selection widget |
| `Slider` | Linear value control with focus ring and keyboard nudge; per-instance track/thumb color and track radius via `with_style(SliderStyle)` |
| `DragValue` | Click-drag to increment/decrement numeric values |
| `RadioGroup` | Single-selection group with shared state |
| `SegmentedControl` | macOS-style joined segment strip bound to a shared index cell; Left/Right keyboard selection, per-segment enable gates, compact size |
| `ProgressBar` | Filled track with optional label |
| `Spinner` | Small / regular indeterminate circular activity indicator |
| `ToggleSwitch` | Animated on/off toggle |
| `TextField` | Full text editing: cursor, selection, clipboard, undo/redo |
| `NumberEdit` | Number box over `TextField`: refuses keys it cannot read, Up/Down stepping, range, pluggable text parser, commit falls back to the last good value, `NumberFormat` (decimal and group separators of the user's culture, invariant by default) |
| `TextArea` | Multi-line text editing |
| `RichTextEdit` / `RichTextToolbar` | Styled text editing with a builder-configurable formatting toolbar (bold/italic/lists/colors/history) and programmatic `RichEditHandle` APIs |
| `Hyperlink` | Underlined link text with click callback |
| `ImageView` | Image display widget |
| `ScrollView` | Vertical scroll with drag-thumb and mouse-wheel support |
| `Window` | Floating panel: draggable title bar, close button, resize handles, collapse |
| `ModalSheet` | Panel over a scrim, first shown centred (within `centred_room`: the host less `EDGE_MARGIN` on every side); fixed or opt-in resizable from its edges with the opposite edge held (`with_resizable`, minimum size, size-changed callback) and movable by its top strip (`with_drag_strip`, `panel_position` / `set_panel_position`); Escape to dismiss, Return fires the sheet's default action (`Button::with_default_action`) |
| `FlexColumn` | Vertical flex layout with gap, padding, fixed + growing children |
| `FlexRow` | Horizontal flex layout |
| `Stack` | Z-ordered overlay layout (for floating windows) |
| `SizedBox` | Fixed-size constraint wrapper |
| `Splitter` | Draggable divider between two panes |
| `TabView` | Tabbed panel switcher |
| `TreeView` | Virtualised hierarchical list: expand/collapse (lazy children), selection and scroll API with change events, glyph icons, trailing text and fraction bars, drag-and-drop |
| `Container` | Border + background decorator |
| `MarkdownView` | Markdown renderer: headings, paragraphs, lists, code blocks, images. Remote (`http(s)`) images load only through a host-installed `RemoteImageLoader` (`with_remote_image_loader`, else the painting thread's `set_remote_image_loader_on_this_thread`, else `set_default_remote_image_loader`; `HttpRemoteImageLoader` is agg-gui's own fetcher); with none, no request is made and a placeholder shows. `remote_images_in_flight_on_this_thread` counts the loads that will wake the calling UI thread (`remote_images_in_flight` the whole process's), for a harness waiting for its own App's pictures. An installed loader is also offered `file://` pictures; `with_image_url_resolver` turns an image's source url into the url that loads (agg-sharp `ResolveImageSource`). `with_break_long_words` shows long paths and addresses whole, `with_left_to_right_code` shows code in the order it is written, and `with_html_as_text` shows HTML it does not draw, with `<br>` as a line break |
| `MenuBar` / `PopupMenu` / `Tooltip` | Menu and transient overlay primitives; popup rows can host any widget (`MenuItem::widget_row` + `PopupMenu::set_row_widget` / `push_widget_row`), and a host widget can open a `PopupMenu` at a local anchor (`open_at_local`, `handle_local_event`, `paint_local`); any widget also gets a hover tooltip via `with_tooltip(...)`, placed below-right of the pointer or, with `set_tooltip_placement(TooltipPlacement::Widget)`, centred on the hovered widget as agg-sharp's `ToolTipManager` places it |
| `Conditional` | Show/hide a child from a shared bool — hidden children consume no space, margin, or gap |
| `Opacity` | Paint a child at a shared, animatable opacity through one compositing layer; at 0 it paints nothing and takes no input but keeps its space |
| `Rebuilder` | Regenerates a child subtree from a builder closure when a shared version cell changes — for dynamic content sets (option lists, variable row counts) |
| `ReserveInset` | Marks edge chrome (rails, trays) so anchored overlays automatically avoid it |
| `Separator` | Horizontal or vertical rule |
| `Spacer` / `Padding` | Layout utility widgets |

### Theme System

Dark, light, and system themes switchable at runtime via a three-button toggle in the top bar.
Every widget reads colors from `ctx.visuals()` — no hardcoded colors anywhere in the library.

```rust
// Switch to light mode programmatically
agg_gui::set_visuals(agg_gui::Visuals::light());
```

### Layout System

Flex layout with fixed and growing children, per-child margins, cross-axis anchoring
(left/center/right/stretch for columns; top/center/bottom/stretch for rows), min/max size
constraints, and inner padding.  A standalone `measure_text_metrics` function lets
`layout()` compute text-dependent sizes without requiring a `DrawCtx`.

### Event System

Y-up mouse events routed by hit-test through the widget tree with proper Z-order priority
(last child = topmost = first to receive events).  Capture semantics for drag operations.
Keyboard focus with Tab navigation and focus rings.  Undo/redo buffer for `TextField`.

### Drawing API

`DrawCtx` trait covers paths, fills, strokes, rounded rects, circles, arcs, Bézier curves,
text, transforms, clipping, compositing layers, image blitting, SVG rendering, and inline 3D content.
Two implementations:

- **`GfxCtx`** — software AGG rasterizer writing to a `Framebuffer` (RGBA8, Y-up)
- **`WgpuGfxCtx`** (in `agg-gui-wgpu`) — shapes are tessellated with `tess2` and drawn on the
  GPU. Its `custom_render` hook lets a widget run its own wgpu passes, for example a 3D
  viewport.

### Text Rendering

Text is shaped with `rustybuzz` + `ttf-parser` and rasterized through AGG into
anti-aliased coverage masks (`lcd_coverage`), cached per `(font, string, size)`.
Two mask flavours composite through one per-channel blit: **LCD subpixel** for
standard-density displays, and **grayscale** (equal channels, no colour fringing)
for hi-DPI, scaled, or touch displays where subpixel order is unknown. GPU
backends upload the cached mask as a texture; the software path composites it
directly.

### Mobile & Overlays

Input profiles detect touch devices and apply a recommended UX zoom; an in-canvas
on-screen keyboard opens for focused text fields, with a keyboard-avoidance lift
that keeps the field visible (re-validated against fresh bounds every layout), or,
with `on_screen_keyboard::set_resizes_layout(true)`, a layout in the room above the
keyboard that scrolls the focused field into view.
`overlay_insets` tracks reserved screen edges (keyboard included automatically;
wrap app chrome in `ReserveInset`), and `card::paint_anchored` measures,
word-wraps, flips, and clamps anchored info cards so floating content never
renders under sibling chrome or off-screen.

The on-screen keyboard takes dictation from any provider an app registers
(`on_screen_keyboard::set_voice_input`). The in-repo `agg-gui-whistle` crate is one:
on-device speech-to-text on [whistle-rust](https://github.com/larsbrubaker/whistle-rust),
in a Web Worker in the browser, installed with `agg_gui_whistle::install(Config::default())`.
The web demo uses it, so the TextEdit demo dictates on a phone.

### Platform Adapters

The core crate owns its event, cursor, clipboard, font, device-scale, screenshot,
and platform types. Optional adapters map winit input types into `agg-gui`. On
WASM, `web_adapter::install_keyboard_listeners` gives any shell physical-keyboard
typing plus the copy/cut/paste clipboard bridge (a pasted picture and HTML
included: `clipboard::get_image_rgba` and `clipboard::get_html` read them
natively through `arboard` with the `clipboard` feature, and in the browser
from the paste event). Natively the
`clipboard` feature reaches the system clipboard only after the app calls
`clipboard::use_system_clipboard()`, which `agg_gui_shell::run` does at
startup; until then copy and paste use an in-process clipboard, so test
binaries never overwrite the user's clipboard. The in-repo
`agg-gui-shell` (native) and `agg-gui-web-shell` (browser) are turn-key
platform shells (window / canvas, wgpu surface, frame loop, all input
forwarding) so an app shim reduces to its app-specific glue. Append `?agg_input=mobile` to any `agg-gui-web-shell` URL to
exercise the mobile layout from a desktop browser.

### Inspector

Built-in widget inspector overlay (toggle via `show_inspector` cell): highlights the hovered
widget, shows the widget tree with bounds and properties, and reports hover position.

## Demo Shell

The demo shell is a faithful reimplementation of the [egui demo](https://www.egui.rs/) layout
and feature set using agg-gui's own widgets:

- **37 demo windows**, including Bézier Curve, Code Editor, Code Example, Dancing Strings, Drag and
  Drop, Font Book, Frame, Interactive Container, Misc Demos, Modals,
  Multi Touch, Painting, Panels, Popups, Scene, Screenshot, Scrolling, Sliders, Strip,
  SVG Editor, Table, TextEdit, Text Layout, Tooltips, Undo Redo, Widget Gallery, Window
  Options, and 3D showcases
- **13 test windows** — Clipboard, Cursor, Input Event History, Input, Flex Layout,
  Manual Layout, SVG, and six Window Resize cases
- **About window** — renders this README via `MarkdownView`, including images
- **Backend panel** — run mode (reactive/continuous), FPS graph, font selector, memory reset
- **Organize windows** — arranges all open windows into a tiled grid
- **Dark / Light / System** theme toggle in the top bar

## Workspace

| Crate | Description |
|-------|-------------|
| `agg-gui` | Core library — widgets, layout, drawing, theme, text, undo |
| `agg-gui-wgpu` | Hardware-accelerated wgpu `DrawCtx` backend — pipelines, SSAA, screenshot capture, custom render-pass hook |
| `agg-gui-shell` | Turn-key native shell — winit window + event loop + wgpu present, input forwarding, window-bounds persistence, device-loss recovery |
| `agg-gui-web-shell` | Turn-key browser shell — canvas + WebGPU/WebGL2 surface, rAF loop (reactive/continuous), DOM input, page lifecycle, localStorage settings |
| `agg-path-edit` | Geometry for mirror pairing, cutting and joining editable paths, shared with MatterCAD. No UI dependencies. |
| `agg-gui-files` | The file browser's folder and item model (folders, items, writable folders, search, sort, recorded changes); no drawing code, builds for wasm32 |
| `agg-gui-file-browser` | The file browser's widgets over `agg-gui-files`: its look (style, icons, widget names), fitted names and the folder breadcrumb trail; builds for wasm32 |
| `agg-gui-whistle` | Dictation for the on-screen keyboard on whistle-rust speech-to-text (opt-in; Web Worker in the browser, agg-mic + threads natively) |
| `agg-gui-whistle-worker` | The dictation Web Worker's wasm module (built with simd128 by `demo/build-whistle.sh`) |
| `agg-mic` | The system microphone in pure Rust (AVAudioEngine, WASAPI, the PulseAudio protocol; no `-sys` crates): mono `f32` chunks from the default input device, for `agg-gui-whistle` and other apps; no UI |
| `demo-ui` | Shared demo widget tree (identical for native and WASM) |
| `demo-wgpu` | wgpu demo widgets on top of `agg-gui-wgpu` (its `native_shell` / `web_shell` are deprecated wrappers over `agg-gui-shell` / `agg-gui-web-shell`) |
| `demo-native` | Desktop demo shim on `agg-gui-shell` |
| `demo-wasm` | WASM cdylib deployed to GitHub Pages |
| `guide-site` | Builds the [guide](https://larsbrubaker.github.io/agg-gui/guide/)'s web pages from `docs/guide` and compiles its examples (`agg-gui-guide-site`, not published) |
| `node-editor` | The `agg-gui-node-editor` crate: a reusable, model-agnostic node-graph editor widget (pan, zoom, noodles, property rows, hosted cards) over a graph the host owns through `NodeGraphModel` |
| `demo/` | Frontend — TypeScript + Bun dev server on port 3001 |

## Getting Started

**Prerequisites:** Rust stable, [wasm-pack](https://github.com/drager/wasm-pack), [Bun](https://bun.sh/)

### Native demo

```sh
# Run once to install the watch subcommand
cargo install cargo-watch

# Run the native demo
cargo run

# Run with auto-restart on Rust changes
cargo dev
```

Open **SVG Editor** under **Graphics** to draw a compound path. Click a shape to
select all of its points, or drag a box around some, then drag any of them to
move the selection. With Shift a box adds and a click toggles; with Alt a box
takes points out. Ctrl-click toggles a point, and Ctrl-drag pans.
Adjust the selection with the X and Y fields or change its handles with **Sharp**, **Matched**, **Aligned** or
**Free**. Enable either or both mirror guides to edit reflected points together.
Choose the side to keep by selecting a point before enabling the guide. The
[headless session report](docs/later/svg-editor-session.md) includes example
projects, screenshots and commands for replaying pointer and keyboard input.
Run `cargo test -p demo-ui --example svg_project` to check the editor and
`cargo test -p agg-gui-automation` to test the automation package separately.
The latter is a workspace member outside the default set so its test helper
does not compete with the demo for `cargo run`.

The SVG toolbar uses [MatterCAD artwork and its license](agg-gui/src/svg_editor/icons/LICENSE)
alongside local rectangle and ellipse icons. The shared mirror geometry in
`agg-path-edit` also adapts MatterCAD code under that license.

### WASM dev server

```sh
# Build WASM: the UI module, and the dictation worker (and model, when
# ../whistle-rust has fetched it with scripts/fetch-weights.sh)
demo/build-wasm.sh --dev

# Install JS deps (first time)
cd demo && bun install

# Start dev server on http://localhost:3001
bun run server.ts
```

### Guide

The guide's pages are the Markdown in `docs/guide`. This writes the website into `target/guide`;
open `target/guide/index.html` to read it (**Open in Notewell** works only on the published site):

```sh
cargo run -p agg-gui-guide-site -- docs/guide target/guide
```

### Run tests

```sh
cargo test -p agg-gui

# The guide: its rules, and every Rust example in it compiled
cargo test -p agg-gui-guide-site
```

## Design Principles

- **Y-up coordinates everywhere** — origin at bottom-left, positive Y upward. One conversion at event ingestion; no per-widget flipping.
- **Paint whole frames, cache the expensive parts** — a frame that paints walks the whole
  widget tree, so there are no dirty rectangles to track. Text and opted-in widgets are drawn
  from caches, layout is skipped when nothing feeding it changed, and the shells paint nothing
  while the app is idle.
- **Theme via thread-local** — `set_visuals()` writes to a thread-local read by every `DrawCtx::visuals()` call. Zero plumbing required in widget constructors.
- **Two-way state binding** — `Rc<Cell<T>>` shared between a sidebar checkbox and a floating window's visibility cell keeps UI in sync without callbacks.
- **No unsafe** — the widget tree is owned by `App`; mutable traversal uses index-based child access to satisfy the borrow checker.

## Development

agg-rust and tess2-rust are `{ version, path }` dependencies on sibling checkouts next to this
repo (`../agg-rust`, `../tess2-rust`). Local builds and CI use the sibling sources; `cargo publish`
uses the crates.io versions. agg-gui-whistle depends on a `../whistle-rust` checkout by path only
(it is not published until whistle-rust is):

```toml
agg-rust   = { version = "2.0.0", path = "../../agg-rust" }
tess2-rust = { version = "1.1.8", path = "../../tess2-rust" }
```

## Support the Project

agg-gui is open-source and free to use, maintained in spare time as a labor of love. Friends James Smith and Dan Ruskin help out from time to time too.

If you find it useful, here are a few ways to help keep development going:

- **Star the repo:** Costs nothing and helps others find the project.
- **Report issues:** [Open an issue](https://github.com/larsbrubaker/agg-gui/issues) for bugs or feature ideas.
- **Contribute:** PRs welcome — open an issue first to discuss larger changes.

## License

MIT

Third-party: `agg-gui-whistle` links whistle-rust and downloads the Whistle model weights, both
Apache-2.0 (Cactus Compute, Inc. for the weights). Their notices are in
[`agg-gui-whistle/THIRD_PARTY_NOTICES.md`](agg-gui-whistle/THIRD_PARTY_NOTICES.md), with the
license text in `agg-gui-whistle/LICENSE-APACHE`; the web demo serves both beside the model
(`public/whistle/`). `agg-mic` reaches the microphone through objc2 (macOS), windows (Windows)
and pulseaudio (Linux), all MIT or MIT/Apache-2.0/Zlib; their notices are in
[`agg-mic/THIRD_PARTY_NOTICES.md`](agg-mic/THIRD_PARTY_NOTICES.md), which ships with
`agg-gui-whistle`'s `native-mic` builds.
