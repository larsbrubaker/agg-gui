# Layout and widgets

This page shows how to arrange widgets, which ones to reach for first, and how to connect them to
your app's state. It assumes you have a window open, as in [Getting started](getting-started.md).

## The widget tree

Everything on screen is a widget: a button, a line of text, and also the row or column that holds
them. Containers own their children, so an interface is a tree with one widget at its root, which
you hand to `App::new`.

You build the tree once, when the app starts, and it stays. It is not rebuilt for each frame.
Widgets change by reading state that you share with them, as [Keep state](#keep-state) shows.

Children are added as `Box<dyn Widget>`, which is why the examples wrap each one in `Box::new`.

## Rows and columns

`FlexColumn` stacks its children from top to bottom, and `FlexRow` places them from left to right.
Most interfaces are these two, one inside the other. This builds a small form:

```rust
use std::sync::Arc;

use agg_gui::fonts::standard_ui_font;
use agg_gui::{Button, FlexColumn, FlexRow, HAnchor, Label, TextField, VAnchor, Widget};

fn name_form() -> Box<dyn Widget> {
    let font = Arc::new(standard_ui_font());

    let label = Label::new("Name", Arc::clone(&font)).with_v_anchor(VAnchor::CENTER);
    let field = TextField::new(Arc::clone(&font)).with_placeholder("Ada Lovelace");
    let name_row = FlexRow::new()
        .add(Box::new(label))
        .add_flex(Box::new(field), 1.0);

    let buttons = FlexRow::new()
        .with_fit_width(true)
        .with_h_anchor(HAnchor::RIGHT)
        .add(Box::new(Button::new("Cancel", Arc::clone(&font))))
        .add(Box::new(Button::new("Save", font)));

    Box::new(
        FlexColumn::new()
            .with_padding(16.0)
            .with_gap(12.0)
            .add(Box::new(name_row))
            .add(Box::new(buttons)),
    )
}

fn main() {
    name_form();
}
```

- `add` gives a child the size it asks for along the row or column.
- `add_flex` gives a child a share of the space left over. The number is its share, so a child with
  `2.0` gets twice as much as one with `1.0`. Here the text field takes all the width the label
  leaves.
- `with_gap` sets the space between children. Without it, columns use 4 and rows use 8.
- `with_fit_width` makes a row or column only as wide as its content. Otherwise it is as wide as
  the space it is offered.

When the content can be taller than the window, put it in a
[`ScrollView`](https://docs.rs/agg-gui/latest/agg_gui/widgets/scroll_view/struct.ScrollView.html):
`ScrollView::new(content)`.

## Margins, padding and size

- **Padding** is space inside a container, around its children. Set it on the container:
  `with_padding(16.0)`.
- **Margin** is space outside one widget. Set it on the child:
  `with_margin(Insets::symmetric(8.0, 4.0))` for 8 at the left and right, and 4 above and below.
- Margins add up. If one child has 4 below it and the next has 6 above it, they are 10 apart, plus
  the container's gap.
- `with_min_size` and `with_max_size` limit how small or large a widget is made.
- `SizedBox` gives its child an exact width, height or both:
  `SizedBox::new().with_width(200.0).with_child(child)`.

Sizes are in logical pixels. The shell scales them for high-density screens, so you do not.

## Anchors

An anchor says how a widget sits across the direction its container stacks in: left to right in a
column, up and down in a row.

| In a column | In a row | The widget is |
|---|---|---|
| `HAnchor::FIT` (default) | `VAnchor::FIT` (default) | its own size, at the left or the bottom |
| `HAnchor::CENTER` | `VAnchor::CENTER` | its own size, in the middle |
| `HAnchor::RIGHT` | `VAnchor::TOP` | its own size, at the right or the top |
| `HAnchor::STRETCH` | `VAnchor::STRETCH` | as wide as the column, or as tall as the row's space |

Rows line their children up at the bottom by default. For text beside a taller control, give the
label `VAnchor::CENTER`, as the form above does.

## Coordinates start at the bottom left

In agg-gui, `(0, 0)` is the bottom left corner and `y` grows upward. Many other toolkits, and web
pages, measure down from the top.

Rows and columns hide this from you. It matters when you read a widget's bounds or draw your own
widget. This example lays out two labels without a window and compares their positions:

```rust
use std::sync::Arc;

use agg_gui::fonts::standard_ui_font;
use agg_gui::{App, FlexColumn, Label, Size, Widget};

fn main() {
    let font = Arc::new(standard_ui_font());
    let column = FlexColumn::new()
        .add(Box::new(Label::new("First", Arc::clone(&font))))
        .add(Box::new(Label::new("Second", font)));

    let mut app = App::new(Box::new(column));
    app.layout(Size::new(300.0, 200.0));

    let labels = app.root().children();
    // "First" is above "Second", so its y is larger.
    assert!(labels[0].bounds().y > labels[1].bounds().y);
    // Its top edge is the top of the 200 pixel high window.
    assert_eq!(labels[0].bounds().top(), 200.0);
}
```

A widget's bounds are measured from the bottom left of its parent, and the positions in the events
it receives from its own bottom left.

## Common widgets

| Widget | Use it for |
|---|---|
| [`Label`](https://docs.rs/agg-gui/latest/agg_gui/widgets/label/struct.Label.html) | Text. `with_wrap(true)` breaks long lines at spaces; add `with_break_long_words(true)` to show long paths and commands in full, and `with_left_to_right(true)` to show them in the order they are written whatever they start with. |
| [`Button`](https://docs.rs/agg-gui/latest/agg_gui/widgets/button/struct.Button.html) | An action, given to `on_click`. |
| [`TextField`](https://docs.rs/agg-gui/latest/agg_gui/widgets/text_field/struct.TextField.html) | One line of text. `TextArea` holds several. |
| [`Checkbox`](https://docs.rs/agg-gui/latest/agg_gui/widgets/checkbox/struct.Checkbox.html) | A setting that is on or off. |
| [`RadioGroup`](https://docs.rs/agg-gui/latest/agg_gui/widgets/radio_group/struct.RadioGroup.html) | One choice from a few, all visible. |
| [`ComboBox`](https://docs.rs/agg-gui/latest/agg_gui/widgets/combo_box/struct.ComboBox.html) | One choice from a longer list that opens on a click. |
| [`Slider`](https://docs.rs/agg-gui/latest/agg_gui/widgets/slider/struct.Slider.html) | A number in a range. |
| [`Container`](https://docs.rs/agg-gui/latest/agg_gui/widgets/container/struct.Container.html) | A background or border around other widgets. |
| [`TabView`](https://docs.rs/agg-gui/latest/agg_gui/widgets/tab_view/struct.TabView.html) | Several panels, one shown at a time. |

The [widgets module](https://docs.rs/agg-gui/latest/agg_gui/widgets/) lists them all, and the
[live demo](https://larsbrubaker.github.io/agg-gui/) shows them working.

## Keep state

Your app's state lives in ordinary Rust values that you share with the widgets, usually an
`Rc<Cell<T>>`. A widget bound to a cell shows its value and writes the user's changes back:

| Widget | Method | Cell |
|---|---|---|
| `Checkbox` | `with_state_cell` | `Rc<Cell<bool>>` |
| `Slider` | `with_value_cell` | `Rc<Cell<f64>>` |
| `RadioGroup`, `ComboBox` | `with_selected_cell` | `Rc<Cell<usize>>` |
| `TextField` | `with_text_cell` | `Rc<RefCell<String>>` |

Two containers change the tree itself from state:

- `Conditional` shows its child while a `Rc<Cell<bool>>` is true. A hidden child takes no space.
- `Rebuilder` builds its child again when a number you compute changes. Use it for text or lists
  that depend on state.

This example uses both, with a counter and a checkbox that hides it:

```rust
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use agg_gui::fonts::standard_ui_font;
use agg_gui::{App, Button, Checkbox, Conditional, FlexColumn, Label, Rebuilder};

fn build_app() -> App {
    let font = Arc::new(standard_ui_font());
    let count = Rc::new(Cell::new(0_u64));
    let show_count = Rc::new(Cell::new(true));

    let add_one = Button::new("Add one", Arc::clone(&font)).on_click({
        let count = Rc::clone(&count);
        move || count.set(count.get() + 1)
    });
    let show = Checkbox::new("Show the count", Arc::clone(&font), true)
        .with_state_cell(Rc::clone(&show_count));

    let version = Rc::clone(&count);
    let count_text = Rebuilder::new(
        // The label is built again whenever this number changes.
        move || version.get(),
        move || Box::new(Label::new(format!("Count: {}", count.get()), Arc::clone(&font))),
    );

    let root = FlexColumn::new()
        .with_padding(16.0)
        .add(Box::new(add_one))
        .add(Box::new(show))
        .add(Box::new(Conditional::new(show_count, Box::new(count_text))));
    App::new(Box::new(root))
}

fn main() {
    build_app();
}
```

## Handle events

Most widgets take a closure for what they do: `on_click` on a button, and `on_change` on the ones
that hold a value. The app lays out and draws again after a widget handles an event, so the closure
only has to change your state.

State you change at any other time needs one more step, because the app draws only when something
asks it to:

- On the thread that runs the interface, call `agg_gui::animation::request_draw()` after the
  change. [`DrawCell`](https://docs.rs/agg-gui/latest/agg_gui/draw_cell/struct.DrawCell.html) is a
  cell that does this whenever its value changes.
- From another thread, publish the result and then call
  `agg_gui::animation::signal_async_state_change()`, which also wakes a sleeping window. Widgets
  and `Rc` stay on the interface's thread, so pass the result through a `Mutex` or a channel.

To handle events the built-in widgets do not, write your own by implementing the
[`Widget`](https://docs.rs/agg-gui/latest/agg_gui/widget/trait.Widget.html) trait. Its `on_event`
returns `EventResult::Consumed` when it used the event, or `EventResult::Ignored` to pass it on to
its parent.
