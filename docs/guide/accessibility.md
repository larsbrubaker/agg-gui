# Accessibility

This page shows how to make your app usable with a screen reader: which controls to name, and how
to test that you named them all.

Screen reader support came with agg-gui 0.10. **Text fields, text areas, tabs and segmented
controls are not released yet:** they are on agg-gui's `main` branch and come with the next release.

## What your users get

A screen reader tells its user what is in a window and operates it for them. agg-gui draws its own
pixels, so the system sees one blank window unless the app says what is there.

Most of that is done for you. Labels, buttons, checkboxes, menus, lists and most other controls say
what they are, what state they are in and where they are, and they can be operated. A control that
shows text is called by that text. Your part is to name the ones that show none.

In a native app there is nothing to switch on. It is the `accessibility` feature of
`agg-gui-shell`, on by default. If you set `default-features = false` on that crate, add
`features = ["accessibility"]`. Let the shell show the window: if your app calls `set_visible(true)`
on it while `run` is starting, screen readers can't read it.

## Name controls that show no text

A switch, a slider, a progress bar and a button with only an icon have nothing to be called by. Give
each a name with `with_access_name`, from the `AccessExt` trait:

```rust
use std::sync::Arc;

use agg_gui::fonts::standard_ui_font;
use agg_gui::{AccessExt, Button, FlexColumn, Slider, ToggleSwitch};

fn sound_panel() -> FlexColumn {
    let font = Arc::new(standard_ui_font());

    let mute = ToggleSwitch::new(false).with_access_name("Mute");
    let volume = Slider::new(50.0, 0.0, 100.0, Arc::clone(&font)).with_access_name("Volume");
    // The text is a Font Awesome trash can, which has no name of its own.
    let delete = Button::new("\u{f1f8}", font).with_access_name("Delete recording");

    FlexColumn::new()
        .add(Box::new(mute))
        .add(Box::new(volume))
        .add(Box::new(delete))
}

fn main() {
    sound_panel();
}
```

- Name combo boxes, trees and reorderable lists too. The user hears a combo box's current choice,
  but only the name says what the choice is about.
- Name segmented controls and tab views. The user hears each segment or tab, but only the name says
  what they choose between.
- Name text fields, text areas and number boxes. The user hears what is typed in them, but only the
  name says what they are for. A placeholder is read as a hint and is not a name.
- A `Label` beside a switch does not name it. agg-gui does not know that the two belong together,
  so name the switch as well.
- Say what the control is for, not what it is or how it is set. The screen reader adds "switch" and
  "on" itself.
- The name replaces the control's own text. Without either, the text given to `with_tooltip` is
  used.

## Name repeated controls for their row

In a list where every row has a "Delete" button, the user hears "Delete, Delete, Delete". Put the
row in the name:

```rust
use std::sync::Arc;

use agg_gui::text::Font;
use agg_gui::{AccessExt, Button};

fn delete_button(file_name: &str, font: Arc<Font>) -> Button {
    Button::new("Delete", font).with_access_name(format!("Delete {file_name}"))
}

fn main() {
    let font = Arc::new(agg_gui::fonts::standard_ui_font());
    delete_button("report.txt", font);
}
```

The name also protects the user when the list changes. If a row goes away just as they press its
button, the name helps agg-gui see that the button now in its place is for another file, and not
press that one.

## Test that every control has a name

An `AccessTree` holds what a screen reader would be told. It needs no window, so you can check a
screen in an ordinary test. This one lists the controls that have no name:

```rust
use std::sync::Arc;

use agg_gui::fonts::standard_ui_font;
use agg_gui::{
    AccessExt, AccessRole, AccessTree, App, Button, FlexColumn, Size, TextField, ToggleSwitch,
    Widget,
};

fn profile_screen() -> Box<dyn Widget> {
    let font = Arc::new(standard_ui_font());
    Box::new(
        FlexColumn::new()
            .add(Box::new(
                TextField::new(Arc::clone(&font)).with_access_name("Display name"),
            ))
            .add(Box::new(
                ToggleSwitch::new(true).with_access_name("Show my status"),
            ))
            .add(Box::new(Button::new("Save", font))),
    )
}

/// The kind of each control on `screen` that has no name.
fn unnamed_controls(screen: Box<dyn Widget>) -> Vec<AccessRole> {
    let mut app = App::new(screen);
    app.layout(Size::new(400.0, 300.0));
    // The first update holds everything on the screen.
    let update = AccessTree::new().update(&app, "My app");
    update
        .nodes
        .iter()
        // These only hold other things, so they may go without a name.
        .filter(|n| !matches!(n.node.role, AccessRole::Group | AccessRole::TabList))
        .filter(|n| n.node.name.is_none())
        .map(|n| n.node.role)
        .collect()
}

fn main() {
    assert_eq!(unnamed_controls(profile_screen()), []);

    // A switch without a name is caught.
    let forgotten = Box::new(ToggleSwitch::new(true));
    assert_eq!(unnamed_controls(forgotten), [AccessRole::Switch]);
}
```

In your app, call `unnamed_controls` from a `#[test]` function for each screen. Only what is showing
is reported, so test a dialog or a hidden panel while it is open.

## Widgets of your own

If you draw your own control, implement two more methods of the `Widget` trait.
`Widget::access_node` says what the control is now: its kind, its value and what can be done with
it. `Widget::perform_access_action` does what the user asks for, and should run the same code as a
click or a key press. The
[reference](https://github.com/larsbrubaker/agg-gui/blob/main/agg-gui/src/access.rs) has complete
examples, including a widget that draws several controls itself.

A widget that only arranges others needs neither.

If your widget opens a `PopupMenu` of its own, pass the menu on: return
`Some(menu.host_access_node(...))` from `access_node`, and give the actions to
`PopupMenu::perform_access_action`. If your widget has child widgets, return the node while the menu
is closed too, or a screen reader loses its place in them when the menu opens. Menu bars and the
right-click menus of text fields do all this for you.

If your widget wraps one of agg-gui's, such as a `TreeView`, and forwards its calls by hand, forward
these two methods as well.

## Trees and long lists

A `TreeView` reads each row's secondary text and tooltip after its name, for every row the user
moves to. Keep them short.

Moving to a row selects it, and Enter opens it, as with the keyboard. A click from a screen reader
only selects. If you turn on `with_toggle_on_row_click`, it also opens or closes a row that has
others inside.

## Tabs

A `TabView` tells its tabs, which one is selected, its action button and the page on show. The name
you give it stands for the whole view. A `SegmentedControl` is read as a group of radio buttons.

With the keyboard, Tab stops at the bar of a `TabView` before its page: Left, Right, Home and End
switch the page. Tab again reaches the action button, if there is one, and Enter or Space presses it.

`DocumentTabs` tells each tab, followed by a "Close" button for it, and the + button last. A
document's state is part of its tab's name: "notes.txt, unsaved", "file missing" or "preview". The
tooltip is read as extra information. If your app is not in English, give the strip your own words:

```rust
use std::sync::Arc;

use agg_gui::fonts::standard_ui_font;
use agg_gui::{DocumentTab, DocumentTabs};

fn tab_name(tab: &DocumentTab) -> String {
    let mut name = tab.title.clone();
    if tab.dirty {
        name += ", nicht gespeichert";
    }
    if tab.missing {
        name += ", Datei fehlt";
    }
    if tab.preview {
        name += ", Vorschau";
    }
    name
}

fn main() {
    let font = Arc::new(standard_ui_font());
    let documents = || vec![DocumentTab::new(1, "notes.txt").dirty(true)];
    DocumentTabs::new(font, documents, |_event| {})
        .with_new_tab_tooltip("Neuer Tab")
        .with_access_names(tab_name, |tab| format!("{} schließen", tab.title));
}
```

A screen reader can't open the strip's context menu yet, keep a preview tab or move a tab. Offer
those in your app's menu too.

## Text fields and text areas

`TextField`, `TextArea`, `NumberEdit` and `DragValue` need only a name. The user can read their text
by character, word and line, select in it, and pick from a suggestion list.

- **Passwords.** While a field hides its text, a screen reader gets one bullet for each character
  and no suggestions. If your app shows the password, it is read like any other text.
- **Callbacks.** Assistive software can replace the whole text of a field at once. Your filters
  apply, `on_change` is called once, and one undo takes it back. If the field does not have the
  keyboard focus, `on_edit_complete` is called right away.
- **Long texts.** Of a text over 100 KB, only the part around the caret and the view is reported,
  and it can't be replaced as a whole this way.

## Tables

A `Table` paints its cells with your code, so it can't know what they say. Tell it with `cell_text`
and `header_text`:

```rust
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use agg_gui::text::Font;
use agg_gui::{AccessExt, Table, TableColumn, TableRows};

struct File {
    id: u64,
    name: String,
    size: String,
}

fn file_table(files: Rc<RefCell<Vec<File>>>, font: Arc<Font>) -> Table {
    let (rows, text, ids) = (files.clone(), files.clone(), files);
    Table::builder()
        .columns(vec![TableColumn::remainder(), TableColumn::exact(80.0)])
        .rows_provider(Box::new(move || TableRows::Homogeneous {
            count: rows.borrow().len(),
            height: 20.0,
        }))
        // Your painters, selection and click handler go here as usual.
        .header_text(|col| ["Name", "Size"][col].to_owned())
        .cell_text(move |row, col| {
            let file = &text.borrow()[row];
            [&file.name, &file.size][col].clone()
        })
        .row_id(move |row| ids.borrow()[row].id)
        .build(font)
        .with_access_name("Files")
}

fn main() {
    let font = Arc::new(agg_gui::fonts::standard_ui_font());
    file_table(Rc::default(), font);
}
```

- Without `cell_text` the user hears that there is a table, but not what is in it.
- Return an empty string for a cell with nothing to read. For one that only shows a picture or a
  tick, say what it means ("done").
- If your app sorts, filters or adds rows, give each a number of its own with `row_id`. The user then
  stays on the same row wherever it goes. Without it, two rows that read alike can be mixed up.
- If the user can sort the table, say how it is sorted with `header_state`: return "Sorted ascending"
  or "Sorted descending" for the sorted column, and an empty string for the others. It is read with
  the header, not with every cell.
- If the rows can change, use `rows_provider`, as here. A screen reader can ask about the table
  before its next layout, and with `rows` alone your code may be asked for a row that is gone.
- With a `TableKeyboard` the user can also move from row to row through the screen reader, as with
  the arrow keys.

## What is not covered yet

- **Rich text and Markdown.** `RichTextEdit`, the Markdown editor and `MarkdownView` are reported
  with the name you give them, but their text can't be read through the screen reader.
- **Which row of a table is selected, on Windows and macOS.** The library agg-gui uses to reach the
  system does not pass this on there yet.
- **The file browser's files and folders.** Its menus, its buttons and the folder links above the
  list are reported.
- **Some details, depending on the system.** On macOS and Linux the user does not hear whether a
  tree row is open or how deep it is, and on macOS not its place in the list ("5 of 1,000"). The
  library agg-gui uses to reach the system does not pass these on there yet.
- **The browser.** Only the native shell passes the information on.

Most testing so far has been through the macOS accessibility API, the interface that screen readers
use there. VoiceOver itself has had only a short trial, without text fields. Windows and Linux have
not been tried, though the shell has code for both. If your users depend on a screen reader, try
your app with theirs, and please
[report what does not work](https://github.com/larsbrubaker/agg-gui/issues).
