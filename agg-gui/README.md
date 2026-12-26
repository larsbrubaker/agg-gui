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

## Live Demo

> **[Open interactive WASM demo →](https://larsbrubaker.github.io/agg-gui/)**

[![agg-gui demo: System and Scrolling windows over the animated bar-grid background](readme_hero.png)](https://larsbrubaker.github.io/agg-gui/)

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

## Cargo features

| Feature | Enables |
|---------|---------|
| `winit-adapter` | `agg_gui::winit_adapter` — maps winit `MouseButton` / `Modifiers` / `Key` / `CursorIcon` to the crate's input types |
| `clipboard` | `arboard`-backed system clipboard, once the app calls `clipboard::use_system_clipboard()` (`agg_gui_shell::run` does); until then copy and paste use an in-process clipboard, so test binaries never touch the user's clipboard |
| `bytemuck` | `bytemuck::Pod` and `Zeroable` on `gl_renderer::AaTexVertex`, so a renderer views a slice of them as bytes with `bytemuck::cast_slice` (agg-gui-wgpu turns it on) |
| `image-extra-formats` | Markdown and SVG pictures in TIFF, OpenEXR, HDR, PNM, TGA, DDS, farbfeld and QOI (PNG, JPEG, GIF, WebP, BMP and ICO always decode) |
| `svg-text` (default) | `<text>` in SVGs drawn with the fonts the parse options hold, through fontdb, harfrust and skrifa (about 1.1 MB of a wasm). `SvgParseOptions::new()` holds no fonts; the default options of `render_svg` and friends load the system's, and a browser has none, so a wasm app passes fonts in with `set_default_svg_parse_options(SvgParseOptions::new().with_fontdb(..))`. Without the feature an SVG's text is skipped and the rest still draws |

## Widgets And Layout

| Widget | Description |
|--------|-------------|
| `Label` | Static text, theme-aware color, left/center/right alignment |
| `Button` | Themeable background, focus ring, disabled state, click callback |
| `CollapsingHeader` | Expand/collapse section with animated disclosure |
| `Checkbox` | Animated check mark, shared state cell for two-way binding |
| `ComboBox` | Popup-backed single-selection control; per-instance closed-box fill/border/hover/radius/height via `with_style(ComboBoxStyle)`; rows in a face of their own, resolved as each first paints (`with_item_font_fn`) and asked again after `refresh_item_fonts` / `ComboBoxFontRefresh` |
| `ColorPicker` | Interactive color selection widget |
| `Slider` | Linear value control with focus ring and keyboard nudge; per-instance track/thumb color and track radius via `with_style(SliderStyle)` |
| `DragValue` | Click-drag to increment/decrement numeric values |
| `RadioGroup` | Single-selection group with shared state |
| `ProgressBar` | Filled track with optional label |
| `ToggleSwitch` | Animated on/off toggle |
| `TextField` | Full text editing: cursor, selection, clipboard, undo/redo |
| `TextArea` | Multi-line text editing |
| `RichTextEdit` / `RichTextToolbar` | Styled text editing with a builder-configurable formatting toolbar (bold/italic/lists/colors/history) and programmatic `RichEditHandle` APIs |
| `Hyperlink` | Underlined link text with click callback |
| `ImageView` | Image display widget |
| `ScrollView` | Vertical scroll with drag-thumb and mouse-wheel support |
| `Window` | Floating panel: draggable title bar, close button, resize handles, collapse |
| `FlexColumn` | Vertical flex layout with gap, padding, fixed + growing children |
| `FlexRow` | Horizontal flex layout |
| `Stack` | Z-ordered overlay layout (for floating windows) |
| `SizedBox` | Fixed-size constraint wrapper |
| `Splitter` | Draggable divider between two panes |
| `TabView` | Tabbed panel switcher with persistable active-tab cell |
| `TreeView` | Hierarchical list with expand/collapse and drag-and-drop |
| `Container` | Border + background decorator |
| `MarkdownView` | Markdown renderer: headings, paragraphs, lists, code blocks, images |
| `MenuBar` / `PopupMenu` / `Tooltip` | Menu and transient overlay primitives; any widget also gets a hover tooltip via `with_tooltip(...)` |
| `Conditional` | Show/hide a child from a shared bool — hidden children consume no space, margin, or gap |
| `Opacity` | Paint a child at a shared, animatable opacity through one compositing layer; at 0 it paints nothing and takes no input but keeps its space |
| `ReserveInset` | Marks edge chrome (rails, trays) so anchored overlays automatically avoid it |
| `Separator` | Horizontal or vertical rule |
| `Spacer` / `Padding` | Layout utility widgets |

## Features

- **Theme system** — dark / light / system themes, runtime-switchable; every widget reads
  colors from `ctx.visuals()` (no hardcoded colors).
- **Flex layout** — fixed + growing children, per-child margins, cross-axis anchoring,
  min/max constraints, inner padding.
- **Event system** — Y-up mouse events routed by hit-test with proper Z-order.
  Capture semantics for drag. Keyboard focus with Tab navigation and focus rings.
- **Multi-touch** — gesture aggregator (`current_multi_touch()`) exposes per-frame
  zoom / rotation / translation / pressure deltas. Works on mobile browsers and
  touchscreen laptops.
- **Mobile-ready input** — input profiles (`input_profile`) detect touch devices and
  apply a recommended UX zoom; an in-canvas on-screen keyboard opens for focused text
  fields, and the keyboard-avoidance lift keeps the focused field visible above it
  (re-validated against fresh bounds every layout).
- **Safe-area overlay placement** — `overlay_insets` tracks reserved screen edges
  (the on-screen keyboard reserves itself; wrap app chrome in `ReserveInset`), and
  `card::paint_anchored` measures, word-wraps, flips, and clamps anchored info cards
  so floating content never renders under sibling chrome or off-screen.
- **Drawing API** — `DrawCtx` covers paths, fills, strokes, rounded rects, circles,
  arcs, Bézier curves, text, transforms, clipping, compositing layers, image blitting,
  SVG rendering, and inline 3D content. Two implementations: the software AGG
  rasterizer here, and the wgpu renderer in
  [`agg-gui-wgpu`](https://crates.io/crates/agg-gui-wgpu).
- **Platform adapters** — crate-owned event, cursor, clipboard, font, device-scale,
  screenshot, and platform types, with optional winit helpers. On WASM,
  `web_adapter::install_keyboard_listeners` gives any shell physical-keyboard typing
  plus the copy/cut/paste clipboard bridge in one call.
- **Inspector** — built-in widget-tree inspector overlay highlighting hovered widgets,
  showing bounds and properties, reporting hover position.

## Design Principles

- **Y-up coordinates everywhere** — origin at bottom-left, positive Y upward. One conversion at event ingestion; no per-widget flipping.
- **Paint whole frames, cache the expensive parts** — a frame that paints walks the whole
  widget tree, so there are no dirty rectangles to track. Text and opted-in widgets are drawn
  from caches, layout is skipped when nothing feeding it changed, and the shells paint nothing
  while the app is idle.
- **Theme via thread-local** — `set_visuals()` writes to a thread-local read by every `DrawCtx::visuals()` call. Zero plumbing required in widget constructors.
- **Two-way state binding** — `Rc<Cell<T>>` shared between widgets keeps UI in sync without callbacks.
- **No unsafe** — the widget tree is owned by `App`; mutable traversal uses index-based child access to satisfy the borrow checker.

## License

MIT
