# agg-gui guide

agg-gui is a Rust library for building graphical user interfaces. You describe a window as a tree
of widgets, and the same tree runs as a native desktop app or in a web browser.

This guide is for people writing their first app with agg-gui. It assumes you know some Rust and
nothing about the library.

## Pages

- [Getting started](getting-started.md): add the dependencies, open a first native window, then
  run the same app in a browser.
- [Layout and widgets](layout-and-widgets.md): arrange widgets in rows and columns, choose from the
  common ones, and connect them to your app's state.
- [Accessibility](accessibility.md): name your controls so that people can use the app with a screen
  reader, and test that none was missed.

## Other places to look

- The [live demo](https://larsbrubaker.github.io/agg-gui/) shows most of the widgets, running in
  your browser.
- The [API reference](https://docs.rs/agg-gui) on docs.rs describes every type and method. This
  guide links to it instead of repeating it.
- The [source code](https://github.com/larsbrubaker/agg-gui) is on GitHub, and so is the place to
  [report a problem](https://github.com/larsbrubaker/agg-gui/issues).
