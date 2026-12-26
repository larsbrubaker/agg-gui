# Getting started

This page takes you from an empty project to a window with a button in it, then runs the same app
in a web browser.

## Add the dependencies

You need Rust 1.88 or later. Create a project and add two crates:

```sh
cargo new my-app
cd my-app
cargo add agg-gui --features clipboard
cargo add agg-gui-shell
```

- `agg-gui` has the widgets, layout, text and drawing. The `clipboard` feature lets copy and paste
  reach other apps. Without it they work only inside yours.
- `agg-gui-shell` opens the window, draws into it with the GPU, and passes mouse, keyboard and
  touch input to your widgets.

## Open a window

Replace `src/main.rs` with this:

```rust,no_run,ignore-wasm32
use std::sync::Arc;

use agg_gui::fonts::standard_ui_font;
use agg_gui::{App, Button, FlexColumn, Label};
use agg_gui_shell::{run, NoHost, ShellConfig, ShellError};

fn build_app() -> App {
    let font = Arc::new(standard_ui_font());
    let title = Label::new("Hello from agg-gui", Arc::clone(&font)).with_font_size(24.0);
    let button = Button::new("Say hello", font).on_click(|| println!("Hello!"));

    let root = FlexColumn::new()
        .with_padding(16.0)
        .with_gap(12.0)
        .add(Box::new(title))
        .add(Box::new(button));
    App::new(Box::new(root))
}

fn main() -> Result<(), ShellError> {
    let config = ShellConfig::new("My app").with_logical_size(480.0, 320.0);
    run(config, |_init| Ok((build_app(), NoHost)))
}
```

Run it:

```sh
cargo run
```

A window opens with the title at the top and the button under it. Each click prints `Hello!` in the
terminal. `run` returns when the window closes.

### What the code does

- **A font.** agg-gui never picks a font for you, so each widget that shows text is given one.
  `standard_ui_font` is Noto Sans, which comes with the library. To use your own font file, load it
  with [`Font::from_bytes`](https://docs.rs/agg-gui/latest/agg_gui/text/struct.Font.html).
- **A tree of widgets.** The column holds the label and the button.
  [Layout and widgets](layout-and-widgets.md) explains how it places them.
- **An `App`.** It owns the tree and sends it layout, drawing and input.
- **The shell.** `run` opens the window first and then calls your closure to build the `App`.
  `NoHost` means your app needs nothing more from the shell. When it does, such as to ask about
  unsaved changes before closing, implement
  [`ShellHost`](https://docs.rs/agg-gui-shell/latest/agg_gui_shell/trait.ShellHost.html) instead.

The app has a dark theme unless you choose another. For the light one, call
`agg_gui::set_visuals(agg_gui::Visuals::light())` in `build_app`.

## Run the same app in a browser

In a browser, the widgets and `build_app` stay the same. A different shell, `agg-gui-web-shell`,
draws into an HTML `<canvas>`, and your app is a WebAssembly library that the page loads instead of
a program with a `main`.

You need [wasm-pack](https://wasm-bindgen.github.io/wasm-pack/installer/) to build it.

### Set up the project

Make these the dependencies in `Cargo.toml`, so each platform gets its own shell:

```toml
[lib]
crate-type = ["cdylib", "rlib"]

[dependencies]
agg-gui = "0.10"

[target.'cfg(not(target_arch = "wasm32"))'.dependencies]
agg-gui = { version = "0.10", features = ["clipboard"] }
agg-gui-shell = "0.12"

[target.'cfg(target_arch = "wasm32")'.dependencies]
agg-gui-web-shell = "0.11"
wasm-bindgen = "0.2"
```

The `clipboard` feature is for native apps only. The web shell connects copy and paste to the
browser itself.

### Share the app and start it on the web

Move `build_app` into a new `src/lib.rs`, and add the function the browser starts with:

```rust,no_run
use std::sync::Arc;

use agg_gui::fonts::standard_ui_font;
use agg_gui::{App, Button, FlexColumn, Label};

pub fn build_app() -> App {
    let font = Arc::new(standard_ui_font());
    let title = Label::new("Hello from agg-gui", Arc::clone(&font)).with_font_size(24.0);
    let button = Button::new("Say hello", font).on_click(|| println!("Hello!"));

    let root = FlexColumn::new()
        .with_padding(16.0)
        .with_gap(12.0)
        .add(Box::new(title))
        .add(Box::new(button));
    App::new(Box::new(root))
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start_web() {
    use agg_gui_web_shell::{start, NoHost, WebShellConfig};

    let config = WebShellConfig::new("canvas").with_app_name("My app");
    start(config, |_init| Ok((build_app(), NoHost))).expect("start the web shell");
}
```

In `src/main.rs`, delete `build_app` and the `use` lines it needed, and add
`use my_app::build_app;`. `cargo run` still opens the native window.

`println!` prints nothing in a browser, so there the button only shows that it was clicked.

### Add a page

Save this as `index.html` in the project folder. The `id` of the canvas is the name given to
`WebShellConfig::new`:

```html
<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>My app</title>
  <style>
    body { margin: 0; }
    canvas { display: block; width: 100vw; height: 100vh; }
  </style>
</head>
<body>
  <canvas id="canvas"></canvas>
  <script type="module">
    import init from "./pkg/my_app.js";
    init();
  </script>
</body>
</html>
```

### Build and open it

```sh
wasm-pack build --target web
python3 -m http.server 8000
```

Then open `http://localhost:8000`. Any web server will do, but opening the file directly will not:
browsers load WebAssembly modules only from a server.

### What is different on the web

- **Size.** The canvas takes its size from the page's CSS, not from the shell's configuration.
- **Graphics.** The shell uses WebGPU where the browser has it and WebGL2 elsewhere.
- **Errors.** If the app cannot start, the shell shows a message in place of the canvas and writes
  the reason to the browser's console.
- **Returning.** `start` returns at once and the app keeps running, while the native `run` returns
  only when the window closes.

The [agg-gui-web-shell reference](https://docs.rs/agg-gui-web-shell) covers the rest.

## Next

[Layout and widgets](layout-and-widgets.md) shows how to build a real interface inside the window.
